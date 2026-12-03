//! fwd's MCP endpoint: fwd's commands as Model Context Protocol tools, served over Streamable
//! HTTP at `/mcp` on the daemon's own listener (crates/fwd/src/serve.rs), so that a Codex thread
//! works in the intention graph without a shell (task jDv1EY7K), and by a hosted server, so that
//! a signed-in person's chat app works in that person's projects. It is the CLI by another door,
//! not a second fwd API: each tool is a CLI command (`tools`), whose arguments are
//! parsed by the CLI's own parser and run by the CLI's own dispatcher (`crate::run`) over the
//! node the endpoint serves, with the CLI's refusals before it (`crate::refuse_by_identity`) and its
//! bookkeeping after it (`crate::run_as_caller`), its answer captured rather than printed
//! (`crate::Output`).
//!
//! Who calls is never an argument. The transport says it ([`Admission`]): the daemon's endpoint
//! from the metadata Codex attaches to each tool call, asking for no login, under the same local
//! trust as the rest of the daemon; a hosted endpoint from the token it checked, as a signed-in
//! person ([`caller::Person`]) whose call reads only that person's projects
//! ([`person::PersonHosting`]). The operations ([`Operations`]) take both as given. A call fwd
//! cannot attribute is refused. The first call that needs an actor in a project, a write or a read
//! of the caller's own inbox or tasks, makes the agent bound to the thread there, once, however many
//! such calls arrive together ([`Operations::attach`]); a thread that names itself first with
//! `principal_add` is made as it says. A person acts as their own principal, made on their first
//! write in the project; their reads make no one. Calls that discover projects (`project_list`) or say who calls (`whoami`) make
//! no one.

pub mod caller;
pub mod person;
pub mod tools;

use crate::{runs_in, App, Captured, Command, Format, Output, PrincipalCommand};
use ankurah::EntityId;
use anyhow::{anyhow, bail, Context as _, Result};
use caller::{Caller, Thread};
use clap::{CommandFactory, FromArgMatches};
use fwd_core::model::PrincipalView;
use fwd_core::ops;
use fwd_core::project::{NamedProject, Paths};
use fwd_core::project_graph::{ProjectGraph, Whose};
use fwd_core::subject;
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation, InitializeResult,
    ListToolsResult, PaginatedRequestParams, ServerCapabilities, Tool, ToolAnnotations,
};
use rmcp::service::RequestContext;
use rmcp::{ErrorData, RoleServer, ServerHandler};
use serde_json::{json, Map, Value};
use std::future::Future;
use std::sync::Arc;
use uuid::Uuid;

/// What a call needs of whoever serves the endpoint: the folders whose runtime folder holds the
/// node's move lock, and the projects the call may work in, each by its graph over the node. The
/// daemon gives every project it hosts (serve.rs); a hosted server gives, for each call, the
/// signed-in person's ([`person::PersonHosting`]).
pub trait Hosting: Send + Sync {
    fn paths(&self) -> &Paths;
    /// The address of the web page where a person sees the projects' graphs, which `prime` names.
    fn page(&self) -> String;
    /// Every project hosted, by id and name, with why it could not open when it could not.
    fn projects(&self) -> Vec<(Uuid, String, Option<String>)>;
    /// The project with this id, and its graph, when it is open.
    fn open(&self, id: Uuid) -> Option<(NamedProject, ProjectGraph)>;
}

/// What the daemon does for a caller it attributed a call to, beyond the graph: the place where
/// registering a thread for its inbox, and waking it when a notification arrives, will go
/// (another task builds them). Called after every call that acted as a principal, with the thread
/// that made it, so that a registration stays fresh; the default does nothing.
pub trait Seen: Send + Sync + 'static {
    fn seen(&self, _project: Uuid, _principal: EntityId, _caller: &Caller) {}
}

/// The [`Seen`] that does nothing, until inbox registration and wake delivery are built.
pub struct NoWake;
impl Seen for NoWake {}

/// Which endpoint the operations serve, which says who calls them and so how the endpoint's own
/// tools describe the caller.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Endpoint {
    /// The daemon's, on this machine, called by Codex threads ([`caller::Thread`]).
    Daemon,
    /// A hosted server's, called by signed-in people ([`caller::Person`]).
    Hosted,
}

/// The protocol-free half of the endpoint: the tools, and running one for a caller.
pub struct Operations {
    endpoint: Endpoint,
    seen: Arc<dyn Seen>,
    tools: Vec<tools::Spec>,
    /// Held while a caller's principal is looked for and made, so that two first calls of one
    /// caller arriving together make one principal: the second finds the first's.
    attaching: tokio::sync::Mutex<()>,
}

/// What a tool call answered: what the command printed, and what it said beside it, or why it was
/// refused. A command that failed after it had made something (its stamp, or the notice after it,
/// failed) keeps what it printed in `made`, as the CLI prints the record before its error, so that
/// a caller told not to run it again still learns the id of what it made.
#[derive(Debug)]
pub struct Outcome {
    pub result: std::result::Result<Value, String>,
    pub notes: Vec<String>,
    pub made: Option<Value>,
}

impl Outcome {
    pub fn refused(why: impl Into<String>) -> Outcome {
        Outcome { result: Err(why.into()), notes: Vec::new(), made: None }
    }
}

/// What a captured command printed, as one value: none, the one, or a list of several.
fn printed(mut values: Vec<Value>) -> Value {
    match values.len() {
        0 => Value::Null,
        1 => values.remove(0),
        _ => Value::Array(values),
    }
}

/// The discovery tool: which projects the daemon hosts, to choose one before anything is made.
const PROJECT_LIST: &str = "project_list";
/// Who the caller is, and in a project the principal it acts as.
const WHOAMI: &str = "whoami";
/// The CLI's full help for a tool's command, which the catalog's descriptions abridge.
const HELP: &str = "help";

impl Operations {
    pub fn new(endpoint: Endpoint, seen: Arc<dyn Seen>) -> Operations {
        Operations { endpoint, seen, tools: tools::specs(), attaching: tokio::sync::Mutex::new(()) }
    }

    /// Every tool, as `tools/list` gives it.
    pub fn tools(&self) -> Vec<Tool> {
        catalog(&self.tools, self.endpoint)
    }

    /// Whether a tool of this name exists.
    pub fn has(&self, name: &str) -> bool {
        name == PROJECT_LIST || name == WHOAMI || name == HELP || self.tools.iter().any(|t| t.name == name)
    }

    /// Runs the tool `name` for `caller` with `args`, in the projects `hosting` gives the call.
    pub async fn call(&self, hosting: &dyn Hosting, caller: &Caller, name: &str, args: &Map<String, Value>) -> Outcome {
        let mut captured = Captured::default();
        let ran = match name {
            PROJECT_LIST => project_list(hosting, args),
            WHOAMI => self.whoami(hosting, caller, args).await,
            HELP => help(args),
            _ => match self.tools.iter().find(|t| t.name == name) {
                Some(spec) => self
                    .command(hosting, caller, spec, args, &mut captured)
                    .await
                    .map(|()| printed(std::mem::take(&mut captured.values))),
                None => Err(anyhow!("no tool is named `{name}`")),
            },
        };
        let Captured { values, notes } = captured;
        match ran {
            Ok(value) => Outcome { result: Ok(value), notes, made: None },
            // A refusal in the CLI's own words, as `fwd` prints it after `Error: `.
            Err(e) => {
                Outcome { result: Err(format!("{e:#}")), notes, made: (!values.is_empty()).then(|| printed(values)) }
            }
        }
    }

    async fn whoami(&self, hosting: &dyn Hosting, caller: &Caller, args: &Map<String, Value>) -> Result<Value> {
        let mut v = match caller {
            Caller::Thread(thread) => json!({
                "subject": thread.subject,
                "thread": thread.thread,
                "session": thread.session,
                "parent_thread": thread.parent,
                "main_thread": thread.main_thread(),
                "principal": null,
            }),
            Caller::Person(person) => json!({
                "person": person.id,
                "email": person.email,
                "name": person.name,
                "principal": null,
            }),
        };
        if let Some(key) = args.keys().find(|k| *k != tools::PROJECT) {
            bail!("`{WHOAMI}` takes no argument `{key}`; it takes project");
        }
        let Some(project) = args.get(tools::PROJECT) else { return Ok(v) };
        let (project, graph) = project_named(hosting, project)?;
        v["project"] = json!({"id": project.id.to_string(), "name": project.name});
        match (principal_of(&graph, caller).await?, caller) {
            (Some(p), _) => v["principal"] = crate::principal_json(&graph, &p).await?,
            (None, Caller::Thread(thread)) => {
                v["first_write_makes"] =
                    json!({"handle": free_handle(&graph, thread).await?, "role": thread.default_role().to_string()});
                v["bind_instead"] = json!(format!(
                    "a lead from before automatic attachment, which worked by --as, is carried over to this thread by a person in a terminal: fwd admin bind <its name> --subject {} --project '{}'. Bind it before this thread's first call that writes or reads its own inbox or tasks, even one that is refused, which makes the thread a principal of its own; if that happened, retire that one first (fwd principal retire <its id>)",
                    thread.subject, project.name
                ));
            }
            (None, Caller::Person(person)) => {
                v["first_write_makes"] = json!({"handle": person.handle(), "display_name": person.display_name()});
            }
        }
        Ok(v)
    }

    /// Runs the CLI command `spec` stands for, for `caller`, as the CLI runs it after connecting
    /// (`crate::run_cli`): the command parsed by the CLI's parser, run in the project the call's
    /// `project` names, or in the project of the record the command acts on, or without one of the
    /// call's `scope`, when that is a record of another, as the CLI places it (`crate::runs_in`,
    /// docs/DECISIONS.md, D181); the principal the caller acts as there found (and made when the
    /// command needs one), the CLI's refusals, the command, and its bookkeeping; its answer
    /// captured.
    /// What the command printed and said goes in `out`, whether it ran or failed.
    async fn command(
        &self,
        hosting: &dyn Hosting,
        caller: &Caller,
        spec: &tools::Spec,
        args: &Map<String, Value>,
        out: &mut Captured,
    ) -> Result<()> {
        let (started_in, start) = project_named(hosting, args.get(tools::PROJECT).unwrap_or(&Value::Null))?;
        if let Some(argument) = left_out_for_people(spec.words).filter(|_| self.endpoint == Endpoint::Hosted) {
            if args.contains_key(argument) {
                bail!("`{}` takes no `{argument}` here, where it only reads; claim a task with task_start", spec.name);
            }
        }
        let argv = spec.argv(args).map_err(|e| anyhow!(e))?;
        // The CLI's grammar with no argument read from the environment: the daemon's FWD_AS,
        // FWD_PROJECT or FWD_SCOPE, inherited from whichever command started it, mean nothing to a
        // call, whose project and scope come from its arguments and whose caller from the transport.
        let matches = crate::Cli::command()
            .mut_args(|a| a.env(None::<&str>))
            .try_get_matches_from(&argv)
            .map_err(|e| anyhow!("{}", e.render().to_string().trim()))?;
        // Only an offered command runs: the one the tool stands for, checked on what was parsed.
        let words = crate::command_words(&matches).0;
        if words != spec.words {
            bail!("`{}` runs `fwd {}`, not `fwd {words}`", spec.name, spec.words);
        }
        let command = crate::Cli::from_arg_matches(&matches)?.command;
        crate::refuse_before_running(&command)?;
        let scoped =
            match args.get(tools::SCOPE).filter(|v| !v.is_null()) {
                Some(s) => Some(s.as_str().context(
                    "`scope` is a scope's id, or its first six characters or more, as the CLI's --scope takes",
                )?),
                None => None,
            };
        // Placed before the caller's principal is found, which is found, or made, where the call
        // runs, as the CLI places a command (`crate::run_cli`). The call's `project` is where it
        // starts, which every call names, as the directory is for the CLI, so a `scope` of another
        // project places a call that acts on no one record.
        let mut waited = false;
        let mut placed = runs_in::runs_in(&start, &command, false, scoped, hosting.paths(), || waited = true).await?;
        // A failure once the call is placed says where it ran, as the CLI's does
        // (`runs_in::RanIn::failure`).
        let ran_in = placed.ran_in();
        let ran = async {
            let (project, graph) = match &placed.project {
                Whose::Other(there) => {
                    hosting.open(there.uuid).with_context(|| format!("the project {} is not open here", there.name))?
                }
                Whose::This => (started_in, start),
            };
            let joining = crate::joins(&matches);
            let writes = joining || crate::WRITES_TOO.contains(&spec.words);
            let stamping = crate::stamps(joining, spec.words);
            // As the CLI reads `--scope` (`crate::caller`): an id, or its first characters.
            let scope = match scoped {
                Some(s) => Some(runs_in::scope_named(&graph, &placed.typed, s).await?),
                None => None,
            };
            if let Caller::Thread(thread) = caller {
                refuse_split(&graph, thread).await?;
            }
            // An agent that names itself, or names itself as another's successor, is made by its own
            // command with the name and role it gives, as the CLI makes it, and no principal is made
            // for it first; `principal succeed` from a thread with none is refused as the CLI refuses
            // it. Any other command that writes, or reads the caller's own inbox or tasks, acts as the
            // caller's principal, made on the first such call: the thread's agent, or the person's
            // own principal, which is never an agent naming itself.
            let names_itself = matches!(caller, Caller::Thread(_))
                && matches!(
                    command,
                    Command::Principal { command: PrincipalCommand::Add { .. } | PrincipalCommand::Succeed { .. } }
                );
            let needs_actor = match caller {
                Caller::Thread(_) => (writes && !names_itself) || crate::reads_about_caller(&command),
                // A person's principal is made by their first write in the project. Until then
                // nothing is assigned to them or waits for them there, so a read of their own tasks
                // or inbox acts as no one and finds nothing, and every read stays a read.
                Caller::Person(_) => writes,
            };
            let bound = principal_of(&graph, caller).await?.map(|p| p.id());
            // Two first `principal_add`s of one thread arriving together make one principal: the
            // second runs once the first has bound it, and is refused as a second name.
            let _naming = match (&bound, names_itself) {
                (None, true) => Some(self.attaching.lock().await),
                _ => None,
            };
            let acting = match bound {
                Some(p) => Some(p),
                None if needs_actor => Some(self.attach(&graph, caller).await?),
                None => principal_of(&graph, caller).await?.map(|p| p.id()),
            };
            let me_handle = match acting {
                Some(p) => ops::handle_of(&graph, p).await?,
                None => String::new(),
            };
            let mut app = App {
                paths: hosting.paths().clone(),
                root: hosting.paths().storage_dir(&project),
                project: project.clone(),
                checkout: None,
                graph: graph.clone(),
                client: None,
                daemon_port: None,
                page: hosting.page(),
                out: Output::Captured(Default::default()),
                // A call that acts as no principal (a read about the graph alone, by a caller with no
                // principal here yet, or a person's read of their own tasks or inbox before their
                // first write) has no one to attribute anything to; the CLI would put the person
                // here, but the endpoint makes no principal for a read, so it puts an id no
                // principal has: a read about it finds nothing, and a command that would attribute
                // to it fails loudly. The CLI's refusals keep every
                // command that would from running ([`crate::refuse_by_identity`]).
                me: acting.unwrap_or_else(EntityId::random),
                me_handle,
                acting,
                subject: match caller {
                    Caller::Thread(thread) => Some(thread.subject.clone()),
                    Caller::Person(_) => None,
                },
                typed_as: None,
                scope,
                scope_typed: scope.is_some(),
                several: None,
                format: Format::Json,
                placed_in: None,
                typed: placed.typed,
                moving: placed.moving.take(),
            };
            if waited {
                app.note(crate::MOVE_WAITS);
            }
            if let Whose::Other(there) = &placed.project {
                app.place_in(&placed.because, &there.name);
            }
            crate::refuse_by_identity(&app, &command, writes).await?;
            let stamped = crate::run_as_caller(&app, command, joining, stamping).await;
            *out = match app.out {
                Output::Captured(captured) => captured.into_inner().unwrap_or_else(|e| e.into_inner()),
                Output::Stdout => unreachable!("captured above"),
            };
            // The principal the command acted as, or the one it named.
            if let Some(principal) = match acting {
                Some(p) => Some(p),
                None => principal_of(&graph, caller).await.ok().flatten().map(|p| p.id()),
            } {
                self.seen.seen(project.id, principal, caller);
            }
            stamped?.context(crate::STAMP_FAILED)
        }
        .await;
        ran.map_err(|error| ran_in.failure(error))
    }

    /// The principal of the project that acts for `caller`, made now when there is none: for a
    /// thread, an agent with the first of the thread's names no principal has
    /// ([`Thread::handles`]) and its default role ([`Thread::default_role`]), as `fwd principal add`
    /// makes one (`ops::add_principal`), bound to the thread's subject; for a person, their own
    /// person principal ([`person::ensure_person`]). Made under [`Operations::attaching`], so that
    /// one caller's first calls arriving together make one principal.
    async fn attach(&self, graph: &ProjectGraph, caller: &Caller) -> Result<EntityId> {
        let _attaching = self.attaching.lock().await;
        if let Some(p) = principal_of(graph, caller).await? {
            return Ok(p.id());
        }
        match caller {
            Caller::Thread(thread) => {
                let handle = free_handle(graph, thread).await?;
                let role = Some(thread.default_role());
                let id = ops::add_principal(graph, &handle, role, None, None, None, Some(&thread.subject)).await?;
                tracing::info!("attached {} as @{handle}", thread.subject);
                Ok(id)
            }
            Caller::Person(person) => {
                person::ensure_person(graph, &person.id, &person.handle(), &person.display_name()).await
            }
        }
    }
}

/// The principal of the project that acts for `caller`, when there is one: the one bound to a
/// thread's subject, or a person's own.
async fn principal_of(graph: &ProjectGraph, caller: &Caller) -> Result<Option<PrincipalView>> {
    match caller {
        Caller::Thread(thread) => subject::principal_of(graph, &thread.subject).await,
        Caller::Person(person) => person::person_principal(graph, &person.id).await,
    }
}

/// The first of `thread`'s names no principal of the project has, or is named by.
async fn free_handle(graph: &ProjectGraph, thread: &Thread) -> Result<String> {
    for handle in thread.handles() {
        if fwd_core::naming::principal_named(graph, &handle, None).await.ok().flatten().is_none() {
            return Ok(handle);
        }
    }
    bail!("every name fwd gives {} is taken in this project", subject::words(&thread.subject))
}

/// The discovery tool: the projects the call may work in, by id and name.
fn project_list(hosting: &dyn Hosting, args: &Map<String, Value>) -> Result<Value> {
    if let Some(key) = args.keys().next() {
        bail!("`{PROJECT_LIST}` takes no argument `{key}`");
    }
    let list: Vec<Value> = hosting
        .projects()
        .into_iter()
        .map(|(id, name, error)| json!({"id": id.to_string(), "name": name, "error": error}))
        .collect();
    Ok(Value::Array(list))
}

/// The project a call names, by id or name, of those `hosting` gives it, and its graph.
fn project_named(hosting: &dyn Hosting, named: &Value) -> Result<(NamedProject, ProjectGraph)> {
    let named = named
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .context("`project` is a project's name or id, as project_list gives them")?;
    let hosted = hosting.projects();
    let by_id = named.parse::<Uuid>().ok().and_then(|id| hosted.iter().find(|(h, _, _)| *h == id));
    let found: Vec<&(Uuid, String, Option<String>)> = match by_id {
        Some(one) => vec![one],
        None => hosted.iter().filter(|(_, name, _)| name == named).collect(),
    };
    let (id, name, error) = match found.as_slice() {
        [one] => *one,
        [] => {
            let names: Vec<&str> = hosted.iter().map(|(_, n, _)| n.as_str()).collect();
            bail!(
                "no project here is named `{named}`; there are {}",
                if names.is_empty() { "none".into() } else { names.join(", ") }
            )
        }
        several => bail!(
            "{} projects are named `{named}`: name one by its id ({})",
            several.len(),
            several.iter().map(|(id, _, _)| id.to_string()).collect::<Vec<_>>().join(", ")
        ),
    };
    if let Some(error) = error {
        bail!("the project {name} could not be opened: {error}");
    }
    hosting.open(*id).with_context(|| format!("the project {name} is not open here"))
}

/// The `help` tool: the CLI's `--help` for the command a tool stands for (`tools::long_help`).
fn help(args: &Map<String, Value>) -> Result<Value> {
    if let Some(key) = args.keys().find(|k| *k != "command") {
        bail!("`{HELP}` takes no argument `{key}`; it takes command");
    }
    let named = args.get("command").and_then(Value::as_str).context("`command` is a tool's name or its CLI words")?;
    Ok(json!({"help": tools::long_help(named).map_err(|e| anyhow!(e))?}))
}

/// The commands that read the caller's own inbox or tasks (`crate::reads_about_caller`), and so
/// make the caller's principal on a thread's first call: `task list` with `mine`, the rest always.
const CALLER_READS: &[&str] = &["inbox", "inbox pop", "prime", "task next", "task list"];

/// The commands that write only when given an argument, which the hosted endpoint leaves out, so
/// that there they only read and are annotated so: a tool is annotated one way, and a person
/// claims a task with `task_start` instead of `task_next`'s `claim`.
const READS_ONLY_FOR_PEOPLE: &[(&str, &str)] = &[("task next", "claim")];

/// The argument the hosted endpoint leaves out of the command `words`, when it leaves one out.
fn left_out_for_people(words: &str) -> Option<&'static str> {
    READS_ONLY_FOR_PEOPLE.iter().find(|(command, _)| *command == words).map(|(_, argument)| *argument)
}

/// Refuses a call from a thread that a principal is bound to under another session than the one
/// this call carries: Codex keeps a thread's session across resumes in the build tested, and should
/// another build or path report another, the thread would otherwise get a second principal, its
/// inbox and its work split between two. A retired principal counts for nothing here, so a person
/// who retires the old one lets the thread be made anew; no command moves a principal to another
/// session.
async fn refuse_split(graph: &ProjectGraph, caller: &Thread) -> Result<()> {
    let thread = |s: &str| s.strip_prefix("codex:").and_then(|rest| rest.rsplit_once('/')).map(|(_, t)| t.to_string());
    for p in ops::principals(graph).await? {
        // A retired principal does not split the thread: the person retired it.
        if !p.active().unwrap_or(false) {
            continue;
        }
        let Some(bound) = p.subject().ok().flatten() else { continue };
        if bound != caller.subject && thread(&bound).as_deref() == Some(caller.thread.as_str()) {
            bail!(
                "this thread, {}, is bound to @{} as {bound}, under another session than this call's ({}): fwd refuses rather than make the thread a second principal. No command moves a principal to another session; a person can retire @{} in a terminal (`fwd principal retire {}`), and the thread's next call that needs one then makes it anew under this session, its earlier work staying with @{}",
                caller.thread,
                p.handle()?,
                caller.session,
                p.handle()?,
                p.id().to_base64(),
                p.handle()?
            );
        }
    }
    Ok(())
}

/// Whether the command `words` writes, as the CLI counts writes.
fn writes(words: &str) -> bool {
    crate::JOINING.iter().any(|(line, w)| *line == words && *w != crate::Writes::No)
        || crate::WRITES_TOO.contains(&words)
}

/// Every tool, as `tools/list` gives it: the three of the endpoint's own, which describe its
/// caller as `endpoint` serves them, and one per offered command (`tools::specs`).
pub fn catalog(specs: &[tools::Spec], endpoint: Endpoint) -> Vec<Tool> {
    let object = |v: Value| Arc::new(v.as_object().cloned().unwrap_or_default());
    let (projects, whoami) = match endpoint {
        Endpoint::Daemon => (
            "The projects the daemon hosts, by name and id (`fwd project list`). Every other tool but whoami and help takes one as `project`, and an optional `scope` (a scope's id or its first six characters or more: the CLI's --scope; none without it). Makes no principal.",
            "Who this thread is to fwd (`fwd whoami`): its subject and ids, and given a project the principal it acts as there, or the one its first call that writes or reads its own inbox or tasks would make, an implementer named after its thread unless principal_add names it first. Every call acts as the calling thread, from the ids the host attaches; no tool takes an actor. Makes no principal.",
        ),
        Endpoint::Hosted => (
            "Your projects in fwd, by name and id. Every other tool but whoami and help takes one as `project`, and an optional `scope` (a scope's id or its first six characters or more; none without it). Makes no principal.",
            "Who you are to fwd: the signed-in person, and given a project your principal there, or the one your first write there would make. Every call acts as you, from the sign-in; no tool takes an actor. Makes no principal.",
        ),
    };
    let mut out = vec![
        Tool::new(
            PROJECT_LIST,
            projects,
            object(json!({"type": "object", "properties": {}, "additionalProperties": false})),
        )
        .with_annotations(ToolAnnotations::new().read_only(true)),
        Tool::new(
            WHOAMI,
            whoami,
            object(json!({
                "type": "object",
                "properties": {tools::PROJECT: {"type": "string", "description": "A project's name or id, as project_list gives them."}},
                "additionalProperties": false,
            })),
        )
        .with_annotations(ToolAnnotations::new().read_only(true)),
        Tool::new(
            HELP,
            "The CLI's full help for a tool's command (`fwd <command> --help`): what each tool's short description leaves out. Each argument there is the tool's property of the same name; --as, --format and file arguments are not taken.",
            object(json!({
                "type": "object",
                "properties": {"command": {"type": "string", "description": "A tool's name (task_create) or its CLI words (task create)"}},
                "required": ["command"],
            })),
        )
        .with_annotations(ToolAnnotations::new().read_only(true)),
    ];
    for spec in specs {
        // On the daemon's endpoint a read of the caller's own inbox or tasks makes the caller's
        // principal on its first call, so it is not read-only either; on the hosted endpoint it
        // makes no one, and a command that writes only when given an argument is offered without
        // it. Only a read-only tool is annotated, which is all the annotation says: a write keeps
        // MCP's defaults (not read-only, possibly destructive), claiming nothing it cannot keep.
        let mut schema = spec.schema.clone();
        let writes = match (endpoint, left_out_for_people(spec.words)) {
            (Endpoint::Daemon, _) => writes(spec.words) || CALLER_READS.contains(&spec.words),
            (Endpoint::Hosted, Some(argument)) => {
                if let Some(Value::Object(properties)) = schema.get_mut("properties") {
                    properties.remove(argument);
                }
                false
            }
            (Endpoint::Hosted, None) => writes(spec.words),
        };
        let tool = Tool::new(spec.name.clone(), spec.description.clone(), object(Value::Object(schema)));
        out.push(if writes { tool } else { tool.with_annotations(ToolAnnotations::new().read_only(true)) });
    }
    out
}

/// How an endpoint learns who makes a call and which projects the call may work in: the
/// transport's attestation, which the operations take as given.
pub trait Admission: Send + Sync + 'static {
    /// The projects a call is given.
    type Hosting: Hosting;

    /// The caller of the call `context` carries, whose `_meta` is `meta`, and the projects it may
    /// work in for this call alone; or why fwd runs nothing for it, which the caller reads as the
    /// tool's refusal.
    fn admit(
        &self,
        context: &RequestContext<RoleServer>,
        meta: &Map<String, Value>,
    ) -> impl Future<Output = std::result::Result<(Caller, Self::Hosting), String>> + Send;
}

/// The endpoint as an MCP server: the transport half, which learns who calls from each request
/// ([`Admission`]) and hands the call to the [`Operations`].
pub struct Server<A> {
    ops: Arc<Operations>,
    admission: Arc<A>,
}

impl<A> Clone for Server<A> {
    fn clone(&self) -> Self {
        Server { ops: Arc::clone(&self.ops), admission: Arc::clone(&self.admission) }
    }
}

impl<A: Admission> Server<A> {
    pub fn new(ops: Arc<Operations>, admission: Arc<A>) -> Server<A> {
        Server { ops, admission }
    }
}

impl<A: Admission> ServerHandler for Server<A> {
    /// The endpoint's name and build, and no `instructions`. Codex 0.159.2 shows the model the tools
    /// of every plugin's MCP servers, in name order, only within one budget of about 60,000 bytes
    /// that all installed plugins share, and charges each tool its definition plus its server's
    /// whole `instructions`: fwd's 648 characters, charged 74 times, hid all but 48 of its tools
    /// (/private/tmp/fwd-connections-active/catalog-limit-report.md). What they said is in the
    /// tools themselves: `project_list` says what `project` and `scope` are, `whoami` how a thread
    /// is attributed and named, and the plugin's skills the rest.
    fn get_info(&self) -> InitializeResult {
        InitializeResult::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("fwd", crate::BUILD).with_title("fwdcentaur"))
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> std::result::Result<ListToolsResult, ErrorData> {
        Ok(ListToolsResult::with_all_items(self.ops.tools()))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> std::result::Result<CallToolResponse, ErrorData> {
        if !self.ops.has(&request.name) {
            return Err(ErrorData::invalid_params(format!("no tool is named `{}`", request.name), None));
        }
        // The request's `_meta`, which rmcp hands the handler in the context; the request's own copy
        // where the context has none.
        let meta: Map<String, Value> = if context.meta.0 .0.is_empty() {
            request.meta.as_ref().map(|m| m.0 .0.clone()).unwrap_or_default()
        } else {
            context.meta.0 .0.clone()
        };
        let outcome = match self.admission.admit(&context, &meta).await {
            Ok((caller, hosting)) => {
                self.ops.call(&hosting, &caller, &request.name, &request.arguments.unwrap_or_default()).await
            }
            Err(why) => Outcome::refused(why),
        };
        Ok(result_of(outcome).into())
    }
}

/// A call's outcome as MCP gives a tool's result: the command's JSON under `result`, or the
/// refusal under `error`, with what it said beside it under `notes`, as structured content and as
/// text for a client that reads only text. A refusal is a tool error the model reads, not a
/// protocol error.
pub fn result_of(outcome: Outcome) -> CallToolResult {
    let Outcome { result, notes, made } = outcome;
    let mut content = Vec::new();
    let (structured, failed) = match result {
        Ok(value) => {
            content.push(ContentBlock::text(serde_json::to_string_pretty(&value).unwrap_or_default()));
            (json!({"result": value, "notes": notes}), false)
        }
        Err(error) => {
            content.push(ContentBlock::text(error.clone()));
            let mut refused = json!({"error": error, "notes": notes});
            if let Some(made) = made {
                content.push(ContentBlock::text(serde_json::to_string_pretty(&made).unwrap_or_default()));
                refused["result"] = made;
            }
            (refused, true)
        }
    };
    for note in &notes {
        content.push(ContentBlock::text(note.clone()));
    }
    let mut result = if failed { CallToolResult::error(content) } else { CallToolResult::success(content) };
    result.structured_content = Some(structured);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The most bytes the catalog (`tools/list`, each tool's compact JSON summed) may take. Codex
    /// 0.159.2 shows the model plugin tools only within one budget of about 60,000 bytes shared by
    /// every installed plugin (catalog-limit-report.md; `Server::get_info`), so a compact catalog
    /// leaves room for the person's other plugins: at 73 KB fwd's alone overflowed it. Each
    /// description is the CLI's short help, abridged (`tools::short`), and the full help is one
    /// `help` call away. The installed-plugin harness's visible count is the acceptance check.
    const CATALOG_BUDGET: usize = 36_000;

    /// The catalog's size as a client receives it: each tool's compact JSON, summed.
    pub(crate) fn served_bytes(tools: &[Tool]) -> usize {
        tools.iter().map(|t| serde_json::to_string(t).expect("a tool serializes").len()).sum()
    }

    #[test]
    fn the_catalog_fits_the_hosts_budget_with_every_tool_in_it() {
        let tools = catalog(&tools::specs(), Endpoint::Daemon);
        let bytes = served_bytes(&tools);
        let mut sizes: Vec<(usize, String)> =
            tools.iter().map(|t| (serde_json::to_string(t).unwrap().len(), t.name.to_string())).collect();
        sizes.sort();
        assert!(
            bytes <= CATALOG_BUDGET,
            "the catalog is {bytes} bytes, over {CATALOG_BUDGET}; the largest: {:?}",
            &sizes[sizes.len() - 8..]
        );
        assert_eq!(tools.len(), tools::OFFERED.len() + 3, "every offered command, project_list, whoami and help");
        for name in ["task_create", "task_start", "task_submit", "reply", "whoami", "scope_list", "step_add", "unlink"]
        {
            assert!(tools.iter().any(|t| t.name == name), "{name} is in the catalog");
        }
    }

    /// What Codex 0.159.2 charges a plugin's tools against the budget all installed plugins share,
    /// about 60,000: each tool's definition plus its server's whole `initialize` instructions
    /// (catalog-limit-report.md). fwd sends no instructions, and its charge stays at most
    /// `CATALOG_BUDGET`, leaving the rest to the person's other plugins.
    #[test]
    fn what_codex_charges_the_plugins_tools_leaves_room_in_its_shared_budget() {
        let server = Server::new(Arc::new(Operations::new(Endpoint::Daemon, Arc::new(NoWake))), Arc::new(NoHosting));
        let instructions = server.get_info().instructions.unwrap_or_default();
        assert!(instructions.is_empty(), "Codex charges the instructions once per tool: {instructions}");
        let tools = catalog(&tools::specs(), Endpoint::Daemon);
        let charged: usize = served_bytes(&tools) + tools.len() * instructions.len();
        assert!(charged <= CATALOG_BUDGET && CATALOG_BUDGET < 60_000, "{charged}");
    }

    /// An endpoint that admits no call and hosts no project, for the tests that read its catalog
    /// and its description alone.
    struct NoHosting;
    impl Admission for NoHosting {
        type Hosting = NoHosting;
        async fn admit(
            &self,
            _: &RequestContext<RoleServer>,
            _: &Map<String, Value>,
        ) -> std::result::Result<(Caller, NoHosting), String> {
            Err("the test admits no call".into())
        }
    }
    impl Hosting for NoHosting {
        fn paths(&self) -> &Paths {
            unimplemented!("the test reads no path")
        }
        fn page(&self) -> String {
            unimplemented!("the test reads no page")
        }
        fn projects(&self) -> Vec<(Uuid, String, Option<String>)> {
            Vec::new()
        }
        fn open(&self, _: Uuid) -> Option<(NamedProject, ProjectGraph)> {
            None
        }
    }

    #[test]
    fn the_hosted_endpoint_annotates_a_persons_reads_of_their_own_work_read_only_and_the_daemons_does_not() {
        let annotated = |endpoint: Endpoint, name: &str| {
            let tool = catalog(&tools::specs(), endpoint).into_iter().find(|t| t.name == name).expect("offered");
            let read_only = tool.annotations.as_ref().and_then(|a| a.read_only_hint) == Some(true);
            (read_only, tool.input_schema["properties"].as_object().unwrap().contains_key("claim"))
        };
        for name in ["task_list", "task_next", "inbox", "prime"] {
            assert!(annotated(Endpoint::Hosted, name).0, "{name} only reads for a person");
            assert!(!annotated(Endpoint::Daemon, name).0, "{name} makes a thread's principal");
        }
        assert_eq!(annotated(Endpoint::Hosted, "task_next"), (true, false), "offered without its claim");
        assert_eq!(annotated(Endpoint::Daemon, "task_next"), (false, true));
        for name in ["inbox_pop", "task_create", "task_start", "read"] {
            assert!(!annotated(Endpoint::Hosted, name).0, "{name} writes");
        }
    }

    #[test]
    fn the_help_tool_gives_the_clis_own_help_for_an_offered_command() {
        let help = |command: &str| super::help(&json!({"command": command}).as_object().cloned().unwrap());
        let by_name = help("reply").unwrap()["help"].as_str().unwrap().to_string();
        assert!(by_name.contains("Given a notification's id") && by_name.contains("settled"), "{by_name}");
        assert_eq!(help("task_create").unwrap(), help("task create").unwrap());
        assert!(help("task_create").unwrap()["help"].as_str().unwrap().contains("--done-when"));
        assert!(help("watch").is_err(), "no tool is the watch");
        assert!(help("daemon stop").is_err());
    }
}
