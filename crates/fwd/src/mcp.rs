//! The daemon's MCP endpoint: fwd's commands as Model Context Protocol tools, served over
//! Streamable HTTP at `/mcp` on the daemon's own listener (crates/fwd/src/serve.rs), so that a
//! Codex thread works in the intention graph without a shell (task jDv1EY7K). It is the CLI by
//! another door, not a second fwd API: each tool is a CLI command (`tools`), whose arguments are
//! parsed by the CLI's own parser and run by the CLI's own dispatcher (`crate::run`) over the
//! daemon's durable node, with the CLI's refusals before it (`crate::refuse_by_identity`) and its
//! bookkeeping after it (`crate::run_as_caller`), its answer captured rather than printed
//! (`crate::Output`).
//!
//! Who calls is never an argument. The transport says it ([`caller::Caller`], from the metadata
//! Codex attaches to each tool call), and the operations ([`Operations`]) take it as given, so that
//! a hosted endpoint can hand them an authenticated caller later without changing them; the local
//! endpoint asks for no login, under the same local trust as the rest of the daemon. A call fwd
//! cannot attribute is refused. The first call that needs an actor in a project, a write or a read
//! of the caller's own inbox or tasks, makes the agent bound to the thread there, once, however many
//! such calls arrive together ([`Operations::attach`]); a thread that names itself first with
//! `principal_add` is made as it says. Calls that discover projects (`project_list`) or say who calls
//! (`whoami`) make no one.

pub mod caller;
mod catalog;
mod tools;
mod transport;

use crate::{runs_in, App, Captured, Command, Format, Output, PrincipalCommand};
use ankurah::EntityId;
use anyhow::{anyhow, bail, Context as _, Result};
use caller::Caller;
use catalog::{catalog, HELP, PROJECT_LIST, WHOAMI};
use clap::{CommandFactory, FromArgMatches};
use fwd_core::ops;
use fwd_core::project::{NamedProject, Paths};
use fwd_core::project_graph::{ProjectGraph, Whose};
use fwd_core::subject;
use rmcp::model::Tool;
use serde_json::{json, Map, Value};
use std::sync::Arc;
pub use transport::{Admission, Server};
use uuid::Uuid;

/// What one call works in, which its [`Admission`] gives it: the folders whose runtime folder holds
/// the node's move lock (`task_move::MoveLock`), and the projects it may work in, each by its graph
/// over the node. The daemon gives every project it hosts (serve.rs).
pub trait Hosting: Send + Sync {
    fn paths(&self) -> &Paths;
    /// The address of the web page where a person sees these projects, which `context` names.
    fn page(&self) -> String;
    /// Every project the call may work in, by id and name, with why it could not open when it could
    /// not.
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

/// The protocol-free half of the endpoint: the tools, and running one for a caller in the projects
/// its call was given. Every call of the endpoint shares it, so it holds only what may be shared:
/// the tools, what is told of who called, and the lock under which first principals are made. It
/// keeps no caller, no graph and no record; those come with each call and end with it.
pub struct Operations {
    seen: Arc<dyn Seen>,
    tools: Vec<tools::Spec>,
    /// Held while a caller's principal is looked for and made, so that two first calls of one
    /// thread arriving together make one principal: the second finds the first's.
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

impl Operations {
    pub fn new(seen: Arc<dyn Seen>) -> Operations {
        Operations { seen, tools: tools::specs(), attaching: tokio::sync::Mutex::new(()) }
    }

    /// Every tool, as `tools/list` gives it.
    pub fn tools(&self) -> Vec<Tool> {
        catalog(&self.tools)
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
        let mut v = json!({
            "subject": caller.subject,
            "thread": caller.thread,
            "session": caller.session,
            "parent_thread": caller.parent,
            "main_thread": caller.main_thread(),
            "principal": null,
        });
        if let Some(key) = args.keys().find(|k| *k != tools::PROJECT) {
            bail!("`{WHOAMI}` takes no argument `{key}`; it takes project");
        }
        let Some(project) = args.get(tools::PROJECT) else { return Ok(v) };
        let (project, graph) = project_named(hosting, project)?;
        v["project"] = json!({"id": project.id.to_string(), "name": project.name});
        match subject::principal_of(&graph, &caller.subject).await? {
            Some(p) => v["principal"] = crate::principal_json(&graph, &p).await?,
            None => {
                v["first_write_makes"] = json!({"handle": self.free_handle(&graph, caller).await?, "role": caller.default_role().to_string()});
                v["bind_instead"] = json!(format!(
                    "a lead from before automatic attachment, which worked by --as, is carried over to this thread by a person in a terminal: fwd admin bind <its name> --subject {} --project '{}'. Bind it before this thread's first call that writes or reads its own inbox or tasks, even one that is refused, which makes the thread a principal of its own; if that happened, retire that one first (fwd principal retire <its id>)",
                    caller.subject, project.name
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
            refuse_split(&graph, caller).await?;
            // An agent that names itself, or names itself as another's successor, is made by its own
            // command with the name and role it gives, as the CLI makes it, and no principal is made
            // for it first; `principal succeed` from a thread with none is refused as the CLI refuses
            // it. Any other command that writes, or reads the caller's own inbox or tasks, acts as the
            // thread's principal, made on the first such call.
            let names_itself = matches!(
                command,
                Command::Principal { command: PrincipalCommand::Add { .. } | PrincipalCommand::Succeed { .. } }
            );
            let needs_actor = (writes && !names_itself) || crate::reads_about_caller(&command);
            let bound = subject::principal_of(&graph, &caller.subject).await?;
            // Two first `principal_add`s of one thread arriving together make one principal: the
            // second runs once the first has bound it, and is refused as a second name.
            let _naming = match (&bound, names_itself) {
                (None, true) => Some(self.attaching.lock().await),
                _ => None,
            };
            let acting = match bound {
                Some(p) => Some(p.id()),
                None if needs_actor => Some(self.attach(&graph, caller).await?),
                None => subject::principal_of(&graph, &caller.subject).await?.map(|p| p.id()),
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
                // A call that acts as no principal (a read about the graph alone, by a thread that has
                // not written yet) has no one to attribute anything to; the CLI would put the person
                // here, and the endpoint never acts as the person, so it puts an id no principal has,
                // which fails loudly wherever a command would read it. The CLI's refusals keep every
                // command that would from running ([`crate::refuse_by_identity`]).
                me: acting.unwrap_or_else(EntityId::random),
                me_handle,
                acting,
                subject: Some(caller.subject.clone()),
                session_key: None,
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
                None => subject::principal_of(&graph, &caller.subject).await.ok().flatten().map(|p| p.id()),
            } {
                self.seen.seen(project.id, principal, caller);
            }
            stamped?.context(crate::STAMP_FAILED)
        }
        .await;
        ran.map_err(|error| ran_in.failure(error))
    }

    /// The principal of the project bound to `caller`, made now when there is none: an agent with
    /// the first of the caller's names no principal has ([`Caller::handles`]) and its default role
    /// ([`Caller::default_role`]), as `fwd principal add` makes one (`ops::add_principal`), bound
    /// to the caller's subject. Made under [`Operations::attaching`], so that one thread's first
    /// calls arriving together make one principal.
    async fn attach(&self, graph: &ProjectGraph, caller: &Caller) -> Result<EntityId> {
        let _attaching = self.attaching.lock().await;
        if let Some(p) = subject::principal_of(graph, &caller.subject).await? {
            return Ok(p.id());
        }
        let handle = self.free_handle(graph, caller).await?;
        let id =
            ops::add_principal(graph, &handle, Some(caller.default_role()), None, None, None, Some(&caller.subject))
                .await?;
        tracing::info!("attached {} as @{handle}", caller.subject);
        Ok(id)
    }

    /// The first of `caller`'s names no principal of the project has, or is named by.
    async fn free_handle(&self, graph: &ProjectGraph, caller: &Caller) -> Result<String> {
        for handle in caller.handles() {
            if fwd_core::naming::principal_named(graph, &handle, None).await.ok().flatten().is_none() {
                return Ok(handle);
            }
        }
        bail!("every name fwd gives {} is taken in this project", subject::words(&caller.subject))
    }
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

/// Refuses a call from a thread that a principal is bound to under another session than the one
/// this call carries: Codex keeps a thread's session across resumes in the build tested, and should
/// another build or path report another, the thread would otherwise get a second principal, its
/// inbox and its work split between two. A retired principal counts for nothing here, so a person
/// who retires the old one lets the thread be made anew; no command moves a principal to another
/// session.
async fn refuse_split(graph: &ProjectGraph, caller: &Caller) -> Result<()> {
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
}
