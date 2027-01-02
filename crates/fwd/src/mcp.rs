//! fwd's MCP endpoint: fwd's commands as Model Context Protocol tools, served over Streamable HTTP
//! at `/mcp`: by the daemon on its own listener (crates/fwd/src/serve.rs), so that a Codex thread
//! works in the intention graph without a shell, and by a hosted server, so that a signed-in
//! person's chat app works in that person's projects. It is the CLI by another door, not a second
//! fwd API: each tool is a CLI command (`tools`), whose arguments are parsed by the CLI's own parser
//! and run by the CLI's own dispatcher (`crate::run`) over the node the endpoint serves, with the
//! CLI's refusals before it (`crate::refuse_by_identity`) and its bookkeeping after it
//! (`crate::run_as_caller`), its answer captured rather than printed (`crate::Output`).
//!
//! Who calls is never an argument, and neither is what the call may work in. The endpoint's
//! [`Admission`] says both for each call, the caller ([`caller::Caller`]) and the projects
//! ([`Hosting`]), and the operations ([`Operations`]) take them as given. The daemon's asks for no
//! login, under the same local trust as the rest of the daemon; a hosted server's checks the token
//! each request carries. A call fwd cannot attribute is refused.
//!
//! A caller acts as one principal in each project. A thread's first call that needs an actor there, a
//! write or a read of its own inbox or tasks, makes the agent bound to it, once, however many such
//! calls arrive together ([`Operations::attach`]); a thread that names itself first with
//! `principal_add` is made as it says. A person has their own principal from the first in a project made
//! for them; in one that has none for them, as an older one may, their first write makes it. Their reads
//! make no one. Calls that discover projects (`project_list`) or say who calls (`whoami`) make no one
//! either.

pub mod caller;
mod catalog;
pub mod person;
mod tools;
mod transport;

use crate::carried_agent::with_its_own_way_out;
use crate::{codex, runs_in, App, Captured, Command, Format, Output, PrincipalCommand};
use ankurah::EntityId;
use anyhow::{anyhow, bail, Context as _, Result};
use caller::{Caller, Thread};
use catalog::{catalog, left_out_for_people, HELP, PROJECT_LIST, WHOAMI};
use clap::{CommandFactory, FromArgMatches};
use fwd_core::model::PrincipalView;
use fwd_core::ops;
use fwd_core::project::{NamedProject, Paths};
use fwd_core::project_graph::{ProjectGraph, Whose};
use fwd_core::search_contract::health::search_health::SearchHealth;
use fwd_core::signed_in;
use fwd_core::subject;
use rmcp::model::Tool;
use serde_json::{json, Map, Value};
use std::sync::Arc;
pub use transport::{Admission, Server};
use uuid::Uuid;

/// What one call works in, which its [`Admission`] gives it: the folders whose runtime folder holds
/// the node's move lock (`task_move::MoveLock`), and the projects it may work in, each by its graph
/// over the node. The daemon gives every project it hosts (serve.rs); a hosted server gives the
/// signed-in person's ([`person::PersonHosting`]).
pub trait Hosting: Send + Sync {
    fn paths(&self) -> &Paths;
    /// The address of the web page where a person sees these projects, which `context` names.
    fn page(&self) -> String;
    /// Every project the call may work in, by id and name, with why it could not open when it could
    /// not.
    fn projects(&self) -> Vec<(Uuid, String, Option<String>)>;
    /// The project with this id, and its graph, when it is open.
    fn open(&self, id: Uuid) -> Option<(NamedProject, ProjectGraph)>;
    /// The search index that this host keeps of its projects, and none where it keeps none: a search is refused there.
    fn search_index(&self) -> Option<KeptSearchIndex>;
}

/// The search index of a host, as a search that the host runs itself goes by it. The search reads the file that the
/// host keeps in its data folder ([`Hosting::paths`]), as a command of the CLI does.
#[derive(Clone)]
pub struct KeptSearchIndex {
    /// The id of the daemon that keeps it, which stands in the file.
    pub instance_id: String,
    /// The port that the daemon listens on.
    pub port: u16,
    /// Says how the daemon's search stands whenever it is called. A search that waited for the file asks anew.
    pub stands: Arc<dyn Fn() -> SearchHealth + Send + Sync>,
}

/// What the daemon does for a caller it attributed a call to, beyond the graph: the place where
/// registering a thread for its inbox, and waking it when a notification arrives, will go
/// (another task builds them). Called after every call that acted as a principal, with the caller
/// that made it, so that a registration stays fresh; the default does nothing.
pub trait Seen: Send + Sync + 'static {
    fn seen(&self, _project: Uuid, _principal: EntityId, _caller: &Caller) {}
}

/// The [`Seen`] that does nothing, until inbox registration and wake delivery are built.
pub struct NoWake;
impl Seen for NoWake {}

/// Whose endpoint the operations serve, which says who its callers are, and so how the catalog
/// describes the caller and which tools only read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Endpoint {
    /// The daemon's, on this machine, called by Codex threads ([`caller::Thread`]).
    Daemon,
    /// A hosted server's, called by signed-in people ([`caller::Person`]).
    Hosted,
}

/// The protocol-free half of the endpoint: the tools, and running one for a caller in the projects
/// its call was given. Every call of the endpoint shares it, so it holds only what may be shared:
/// whose endpoint it is, the tools, what is told of who called, and the lock under which first
/// principals are made. It keeps no caller, no graph and no record; those come with each call and end
/// with it.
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

/// What a thread whose principal under another session has retired does here to have one under its present
/// session: nothing but call, since the first call that needs one makes it ([`Operations::attach`]).
const GETS_ONE_ANEW: &str = "gets one anew under this session";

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

    /// Runs the tool `name` for `caller` with `args`, in the projects `hosting` gives this call. That
    /// the two belong together is their [`Admission`]'s promise; nothing here can check it.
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
                "main_thread": thread.is_own_thread(),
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
            (None, Caller::Person(person)) => {
                v["first_write_makes"] = json!({"handle": person.handle(), "display_name": person.display_name()});
            }
            (None, Caller::Thread(thread)) => {
                v["first_write_makes"] =
                    json!({"handle": free_handle(&graph, thread).await?, "role": thread.default_role().to_string()});
                v["bind_instead"] = json!(format!(
                    "a principal this thread worked as by --as, which no agent is bound to, is carried over to it by the thread itself, from its shell, in a Codex not started inside a Claude Code session: fwd --as <its name> {project} principal bind <its name>; or, where it is a lead, by a person in a terminal: fwd admin bind <its name> --subject {} {project}. Bind it before this thread's first call that writes or reads its own inbox or tasks, even one that is refused, which makes the thread a principal of its own; if that happened, retire that one first (fwd principal retire <its id>), and only the person's command then binds",
                    thread.subject,
                    project = runs_in::project_flag(&project.name)
                ));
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
        if let Some(left_out) = left_out_for_people(self.endpoint, spec.words) {
            if args.contains_key(left_out.argument) {
                bail!("`{}` takes no `{}` here, where {}", spec.name, left_out.argument, left_out.instead);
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
                let calling = codex::ISSUER.agent(&thread.session, &thread.thread)?;
                codex::refuse_split(&ops::principals(&graph).await?, &calling, "", GETS_ONE_ANEW)?;
            }
            // An agent that names itself, or names itself as another's successor, is made by its own
            // command with the name and role it gives, as the CLI makes it, and no principal is made
            // for it first; `principal succeed` from a thread with none is refused as the CLI refuses
            // it. A person is no agent, and names none but others.
            let names_itself = matches!(caller, Caller::Thread(_))
                && matches!(
                    command,
                    Command::Principal { command: PrincipalCommand::Add { .. } | PrincipalCommand::Succeed { .. } }
                );
            // Any other command that writes acts as the caller's principal, made on the first such
            // call where there is none. A thread's is made for a read of its own inbox or tasks too, so
            // that what is sent to it from then on finds it; a person's is not, so that every read of
            // theirs only reads: a project made for them has theirs from the first, and in one that has
            // none for them nothing is assigned to them or waits for them until they write.
            let needs_actor = match caller {
                Caller::Thread(_) => (writes && !names_itself) || crate::reads_about_caller(&command),
                Caller::Person(_) => writes,
            };
            let bound = principal_of(&graph, caller).await?;
            // Two first `principal_add`s of one thread arriving together make one principal: the
            // second runs once the first has bound it, and is refused as a second name.
            let _naming = match (&bound, names_itself) {
                (None, true) => Some(self.attaching.lock().await),
                _ => None,
            };
            let acting = match bound {
                Some(p) => Some(p.id()),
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
                kept_search_index: hosting.search_index(),
                daemon_port: None,
                page: hosting.page(),
                out: Output::Captured(Default::default()),
                // A call that acts as no principal has no one to attribute anything to. The CLI would
                // put the person here; the endpoint acts as no one but its caller, so it puts an id no
                // principal has: nothing is assigned to it, and a command that would read its record
                // fails loudly. None does: the CLI's refusals keep every write from running, and a
                // thread's reads about itself ([`crate::refuse_by_identity`]), and a person's ask
                // whom they are about ([`App::about`]).
                me: acting.unwrap_or_else(EntityId::random),
                me_handle,
                acting,
                person_stands_in: false,
                subject: match caller {
                    Caller::Thread(thread) => Some(thread.subject.clone()),
                    Caller::Person(_) => None,
                },
                codex_thread: None,
                session_key: None,
                typed_as: None,
                scope,
                scope_typed: scope.is_some(),
                several: None,
                format: Format::Json,
                project_flag_if_needed: String::new(),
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

    /// The principal of the project that acts for `caller`, made now when there is none: for a thread,
    /// an agent with the first of the thread's names no principal has ([`Thread::handles`]) and its
    /// default role ([`Thread::default_role`]), as `fwd principal add` makes one
    /// (`ops::add_principal`), bound to the thread's subject; for a person, their own
    /// (`signed_in::ensure_principal`). Made under [`Operations::attaching`], so that one caller's
    /// first calls arriving together make one principal.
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
                Ok(signed_in::ensure_principal(graph, &person.id, &person.handle(), &person.display_name()).await?.id())
            }
        }
    }
}

/// The principal of the project that acts for `caller`, when there is one: the one bound to a
/// thread's subject, or a person's own.
async fn principal_of(graph: &ProjectGraph, caller: &Caller) -> Result<Option<PrincipalView>> {
    match caller {
        Caller::Thread(thread) => subject::principal_of(graph, &thread.subject).await.map_err(with_its_own_way_out),
        Caller::Person(person) => signed_in::principal(graph, &person.id).await,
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

#[cfg(test)]
mod tests {
    use super::*;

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

    /// An answer names commands and a caller has tools, so the catalog of each endpoint says how one is the
    /// other, by the rule the tools are named by, and that not every command is one.
    #[test]
    fn the_help_tool_says_that_a_commands_words_are_its_tools_name() {
        assert_eq!(tools::tool_name("a b"), "a_b");
        for endpoint in [Endpoint::Daemon, Endpoint::Hosted] {
            let tools = Operations::new(endpoint, Arc::new(NoWake)).tools();
            let help = tools.iter().find(|tool| tool.name == HELP).expect("offered");
            let said = help.description.as_deref().unwrap_or_default();
            assert!(
                said.contains(". A command `fwd a b` that an answer names is the tool `a_b`, if offered. "),
                "{said}"
            );
        }
    }
}
