//! `fwd context`: what an agent holds, in one command that the agent runs, or that a hook or a
//! skill runs for it as its context starts over (a new session, a compaction) with no round trip of
//! the agent's own. Its active intentions come first, read from the intentions assigned to its
//! principals (`fwd_core::intentions::assigned_to`); then the working set, read by
//! `fwd_core::working_set`, of its tasks the active ones listed and those in its backlog and on
//! hold counted; then the memories attached to it ([`memories`]). All are printed as the text an
//! agent reads or as the JSON a panel draws, within a budget of characters that guards against a
//! text too long to be taken whole: past it records are left out, the active tasks last and never an
//! intention, and the last line says so ([`cut`]). The command still answers to the name it had
//! before ([`old_name`]).

mod cut;
mod memories;
pub(crate) mod none_at_work;
pub(crate) mod old_name;
mod own_thread;
#[cfg(test)]
mod store_too_large;

use crate::nudges::Nudge;
use crate::{
    active_hours, autostart, bound_here, claude_code, codex, daemon_page, format_of, lead_guidance, project_here,
    runs_in, scope_for_checkout, subject_of, thread_hook_stand_in, unbound_notice, App, Cli, Command, Format, Output,
};
use ankurah::EntityId;
use ankurah_commons::records::{ClosedView, TitleView};
use anyhow::{Context as _, Result};
use clap::Parser;
use cut::{whole_command, Budget, Shown};
use fwd_core::daemon;
use fwd_core::intentions::{self, Assigned, IntentionParts};
use fwd_core::model::*;
use fwd_core::ops;
use fwd_core::project::{self, NamedProject, Paths};
use fwd_core::project_graph::{Followed, InProjectView, ProjectGraph, Whose};
use fwd_core::route::page_path;
use fwd_core::rules::{short_id, ListedAs, ScopeHere};
use fwd_core::session_key::{NotVouched, Origin};
use fwd_core::session_view::COMES_TO_BE_BOUND;
use fwd_core::subject::{self, Agent, SessionName};
use fwd_core::working_set::{self, Addressee, Asking, Extent, Holder, Holding, Known, Record, RecordKind, SectionKind};
use memories::{Memories, MemoriesNotRead};
use none_at_work::{HeldBack, InProject, NothingToShow};
use own_thread::{NamedOwnThread, OwnThread};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::future::Future;
use std::io::Write;
use std::sync::{Mutex, PoisonError, TryLockError};
use std::time::Duration;
use uuid::Uuid;

/// How many ready tasks `fwd context` lists, so that what it puts into an agent's context stays
/// short; a list held to it says so in the last line ([`Contents::last_line`]).
const LISTED_READY: usize = 10;
/// How many unread notifications `fwd context` lists, for the same reason.
const LISTED_UNREAD: usize = 20;

/// The two ways an agent no principal is bound to comes to hold something, the second told only to
/// an agent whose session fwd may not know ([`ItsOwnWayIn`]): each as it stands after `fwd`, and after the
/// flag of a project where it needs one.
const NAME_YOURSELF: &str = "principal add <name> --role <role>";
const SUCCEED: &str = "principal add <name> --succeeds <old name>";

/// How a session's own thread comes back where every principal bound to it has retired, said to
/// whoever names the session and may be none of its agents. To name itself anew, or to be bound to
/// another principal, is refused it in a retired one's project, whose subject that one still holds;
/// its own name, given by the agent itself, brings the retired one back (`fwd_core::ops::add_principal`).
const COMES_BACK: &str =
    "Its agent comes back with `fwd principal add <its own name>`, run in the project it retired in.";

/// Whose working set `fwd context` reads where no principal is named: a Claude Code agent's, by the
/// ids its command carries, the stamp's or the hook's; a Codex thread's, whose shell the command is typed
/// in; or the own thread's of the session `--session` names, found as the person's view of the session
/// finds it (`subject::SessionName::find`).
pub(crate) enum ContextOf {
    Agent(claude_code::AgentIds),
    Thread(Agent),
    Session(SessionName),
}

/// Whom `fwd context` reads for, as its line for an agent no principal is bound to names it, with
/// what that line goes by to say how it comes to hold work ([`WayIn`]).
#[derive(Debug, Clone)]
enum ReadFor {
    /// The agent that runs the command, by its subject, and where its session's key comes from: none
    /// for a Codex thread, whose session has no key.
    Itself { subject: String, origin: Option<Origin> },
    /// The own thread of the session `--session` names.
    OwnThreadOf(NamedOwnThread),
}

impl ReadFor {
    /// The session the command names, as the command that prints the rest names it.
    fn session_named(&self) -> Option<String> {
        match self {
            ReadFor::Itself { .. } => None,
            ReadFor::OwnThreadOf(named) => Some(named.session.to_string()),
        }
    }
}

/// How an agent that runs `fwd context` and is no principal comes to hold work, by what fwd knows of its
/// session.
#[derive(Debug, PartialEq, Eq)]
enum ItsOwnWayIn {
    /// It names itself. Its session is keyed by the desktop app's id, so a rewind or a `/clear` kept
    /// the session's principals and an agent bound to none is new to fwd; or it carries an app id
    /// whose record lists other conversations, as an engine started from inside a session does.
    /// Never succession, which the design ends where fwd knows the session (docs/DECISIONS.md,
    /// D277 and D278).
    NameItself,
    /// It names itself, or succeeds the agent whose work it carries on: keyed by its conversation, as
    /// in a terminal, it may be one relaunched, and fwd cannot tell.
    NameOrSucceed,
    /// It names nothing yet: it runs inside a desktop session fwd knows, whose record in the app does
    /// not list its conversation, as in the moments after a rewind or a `/clear` before the app writes
    /// the new conversation down, or as for an engine started from inside the session, which is an
    /// agent of its own; with what it is told then (`session_key::Origin::awaiting_the_app`), which a
    /// refused write tells it too.
    AwaitTheApp(String),
}

/// How an agent no principal is bound to comes to hold work.
#[derive(Debug, PartialEq, Eq)]
enum WayIn {
    /// It is the agent that runs the command, and takes its own way.
    Itself(ItsOwnWayIn),
    /// It is the own thread of a session the command names, which no principal was ever bound to.
    /// Whoever runs the command may be none of that session's agents, so that nobody is told to name
    /// themselves: the line says of the session what the person's view of it says
    /// (`fwd_core::session_view::COMES_TO_BE_BOUND`).
    AsItsViewSays,
    /// It is the own thread of a session the command names, and every principal bound to it has
    /// retired: it comes back as one of those ([`COMES_BACK`]).
    ComeBack,
    /// It is told what was worded for it ([`Held::nothing_to_show`]).
    AsTold(NothingToShow),
}

/// `fwd context` for the agent `context_of` names. It runs from any directory, joining the daemon
/// through the directory's project, else through any project the daemon hosts, since every project
/// is in its one node, and it reads the ready tasks of the project the command runs in alone. While
/// no principal of that project is bound to the agent, the hook of a session's own thread
/// (`thread_hook`) reads for the principal `--as` or FWD_AS names, as every hook of that thread
/// acts.
pub(crate) async fn for_agent(
    cli: &Cli,
    paths: Paths,
    format: Format,
    context_of: ContextOf,
    thread_hook: bool,
    typed_as: Option<&str>,
) -> Result<()> {
    let Command::Context { max_chars, include, timeout, .. } = &cli.command else {
        unreachable!("run for fwd context alone")
    };
    let resolved = project_here(cli, &paths)?;
    let directory = directory_project(&paths);
    let client = match &resolved {
        Some(resolved) => daemon::ensure_daemon(&paths, &resolved.project, autostart(cli)?).await?,
        None => {
            let running = daemon::ensure_running(&paths, &autostart(cli)?).await?;
            let hosted =
                running.projects.into_iter().find(|p| p.error.is_none()).context("the daemon hosts no project")?;
            daemon::ensure_daemon(&paths, &NamedProject { id: hosted.id, name: hosted.name }, autostart(cli)?).await?
        }
    };
    // Whom it reads for, and for an agent its session's key. An agent's own command first moves to its
    // subject a principal of the project it runs in left under a conversation of its session
    // (`bound_here`); a Codex thread has no session key, and no principal is moved to one
    // (`carried_agent`); and one that names a session only reads.
    let (read_for, key) = match &context_of {
        ContextOf::Agent(ids) => {
            let (subject, key) = subject_of(&client, ids).await?;
            if resolved.is_some() {
                bound_here(&client, &subject, true).await?;
            }
            (ReadFor::Itself { subject, origin: Some(key.origin.clone()) }, Some(key))
        }
        ContextOf::Thread(thread) => (ReadFor::Itself { subject: thread.to_string(), origin: None }, None),
        ContextOf::Session(name) => {
            (ReadFor::OwnThreadOf(client.while_connected(NamedOwnThread::find(&client.graph, name)).await?), None)
        }
    };
    // A hook says nothing of an agent that holds nothing, as every hook of one that has not named itself
    // prints nothing.
    let silent_where_unbound = format == Format::Hook && timeout.is_none();
    let read = async {
        let graph = &client.graph;
        let here = resolved.as_ref().map(|_| graph.record());
        let held = match &read_for {
            ReadFor::OwnThreadOf(named) => Held::of_named(graph, named, include, here).await?,
            ReadFor::Itself { subject, origin } => {
                // An agent at work opens the hour for its session, in the project this joined the daemon
                // through where it runs in none; a command that names a session is none of that session's.
                if let Some(not_opened) = active_hours::open(graph, subject).await {
                    say(&not_opened);
                }
                let known = Known::read(graph).await?;
                let mut held = Held::of_agent(graph, &known, subject, include, here).await?;
                if held.holdings.is_empty() && here.is_some() {
                    let stand_in = thread_hook_stand_in(cli, graph, subject, key.as_ref(), thread_hook).await?;
                    if let Some(Some(stand_in)) = stand_in {
                        // A retired principal acts for no one, as every hook of it does.
                        if graph.get::<PrincipalView>(stand_in).await?.active()? {
                            held = Held::read(graph, Holder::Principal(stand_in), include, here).await?;
                        }
                    }
                }
                if held.holdings.is_empty() && !silent_where_unbound {
                    let origin = origin.as_ref();
                    held.nothing_to_show =
                        word_nothing_to_show(graph, known, &context_of, subject, here, directory, origin).await?;
                }
                held
            }
        };
        let silent = silent_where_unbound && held.holdings.is_empty();
        // Read even for a hook that prints nothing, so that a scope that does not exist fails the hook of
        // any agent.
        let scope = match (&cli.scope, &resolved) {
            (Some(named), _) => Some(runs_in::scope_named(graph, &[], named).await?),
            (None, Some(resolved)) => match scope_for_checkout(&client, resolved).await? {
                ScopeHere::One(scope) => Some(scope),
                ScopeHere::None | ScopeHere::Several { .. } => None,
            },
            (None, None) => None,
        };
        // What the agent is told beside it is its principal's in the project the command runs in.
        let notices = match held.holdings.iter().find(|h| Some(h.project.record) == here) {
            Some(h) => Notices::to(graph, h.principal, scope).await?,
            None => Notices::default(),
        };
        let project = resolved.as_ref().map(|r| (r.project.id, r.project.name.as_str()));
        let whole = whole_command(project, directory, typed_as, read_for.session_named().as_deref());
        let contents =
            Contents::new(graph, format, held, Some(&read_for), directory, scope, daemon_page(client.port), whole)
                .await?;
        anyhow::Ok((!silent).then_some((contents, notices)))
    };
    let Some((contents, notices)) = client.while_connected(read).await? else { return Ok(()) };
    match contents.answer(*max_chars, &notices.lines()) {
        Answer::Text(text) => write_answer(&text)?,
        Answer::Json(value, cut) => {
            write_answer(&pretty(&value))?;
            cut.iter().for_each(|cut| say(cut));
        }
    }
    if format != Format::Hook {
        notices.lines().iter().for_each(|line| say(&format!("fwd: {line}")));
    }
    Ok(())
}

/// What the agent `subject`, which `context_of` names and no principal at work is bound to, is told where
/// that turns on the principals of each project, which `known` holds: what Codex's recognizer words for a
/// thread, and for an agent of Claude Code's that its own have retired, and how it names itself elsewhere, by
/// the `origin` of its session's key. None where the rest of what fwd knows of the agent says what it is told
/// ([`ItsOwnWayIn`]).
async fn word_nothing_to_show(
    graph: &ProjectGraph,
    known: Known,
    context_of: &ContextOf,
    subject: &str,
    here: Option<EntityId>,
    directory: Option<Uuid>,
    origin: Option<&Origin>,
) -> Result<Option<NothingToShow>> {
    Ok(match context_of {
        ContextOf::Session(_) => None,
        ContextOf::Thread(thread) => {
            let projects = InProject::each(graph, known, subject, here, directory).await?;
            Some(codex::shell::none_at_work::told(thread, &projects)?)
        }
        ContextOf::Agent(_) => {
            let projects = InProject::each(graph, known, subject, here, directory).await?;
            let mut held = Vec::new();
            for project in &projects {
                held.extend(project.comes_back()?.map(|words| HeldBack {
                    here: project.here,
                    words,
                    names_the_agent: false,
                }));
            }
            (!held.is_empty()).then(|| {
                let itself = ItsOwnWayIn::of(origin).in_a_project_with_none(&projects);
                NothingToShow::where_held_back(subject, &projects, &held, itself)
            })
        }
    })
}

/// `fwd context` run as the principal `app` acts as: the person, the principal `--as` names, or the
/// Codex thread an MCP call comes from, which is an agent and is read as one. For a caller that acts as
/// no one ([`App::about`]) it says that nothing is held, and where the page is. With `session`, which only
/// an MCP call brings here, it reads for the own thread of the session of that name, whoever calls, as
/// [`for_agent`] does for the command line, but tells the caller nothing that is for that agent to do
/// ([`Notices`]): a session runs the command for itself, while a call that names one comes from another
/// caller, who would take it as said to them.
pub(crate) async fn for_app(
    app: &App,
    session: Option<&str>,
    max_chars: Option<usize>,
    include: &[Section],
) -> Result<()> {
    let graph = app.graph();
    let here = graph.record();
    let (read_for, held, notices) = match session {
        Some(name) => {
            let named = NamedOwnThread::find(graph, &SessionName::parse(name)?).await?;
            let held = Held::of_named(graph, &named, include, Some(here)).await?;
            (Some(ReadFor::OwnThreadOf(named)), held, Notices::default())
        }
        None => {
            let Some(caller) = app.about(None).await? else {
                return app.print(json!({"state": "empty", "page": app.page}));
            };
            let held = Held::read(graph, app.holder(), include, Some(here)).await?;
            (None, held, Notices::to(graph, caller, app.scope).await?)
        }
    };
    // An MCP call runs in the daemon, whose directory is no caller's.
    let directory = match app.out {
        Output::Captured(_) => None,
        Output::Stdout => directory_project(&app.paths),
    };
    let named = read_for.as_ref().and_then(ReadFor::session_named);
    let project = Some((app.project.id, app.project.name.as_str()));
    let whole = whole_command(project, directory, app.typed_as.as_deref(), named.as_deref());
    let contents =
        Contents::new(graph, app.format, held, read_for.as_ref(), directory, app.scope, app.page.clone(), whole)
            .await?;
    match (contents.answer(max_chars, &notices.lines()), &app.out) {
        (Answer::Text(text), _) => write_answer(&text)?,
        (Answer::Json(value, cut), Output::Captured(_)) => {
            app.print(value)?;
            cut.into_iter().for_each(|cut| app.note(cut));
        }
        (Answer::Json(value, cut), Output::Stdout) => {
            write_answer(&pretty(&value))?;
            cut.iter().for_each(|cut| say(cut));
        }
    }
    // The notice of a triage agent that serves nothing is said after every command
    // (`say_unbound`); the lead's guidance only here.
    if let (Some(guidance), false) = (notices.guidance, app.format == Format::Hook) {
        app.note(format!("fwd: {guidance}"));
    }
    Ok(())
}

/// What `fwd context` reads of whomever it is run for: their working set, one holding for each
/// principal, and their memories, where those are included, or that these could not be read.
#[derive(Default)]
struct Held {
    holdings: Vec<Holding>,
    memories: Option<Result<Memories, MemoriesNotRead>>,
    /// What the agent that runs the command is told where no principal at work is bound to it in any
    /// project, where that was worded from the principals of each ([`word_nothing_to_show`]).
    nothing_to_show: Option<NothingToShow>,
}

impl Held {
    /// What `holder` holds, as `include` selects it (everything when it names no section), with the
    /// ready tasks of `here`, the project the command runs in, by its record. A read of the memories that
    /// fails costs the reader nothing else it holds.
    async fn read(
        graph: &ProjectGraph,
        holder: Holder<'_>,
        include: &[Section],
        here: Option<EntityId>,
    ) -> Result<Held> {
        let holdings = working_set::read(graph, holder, &extent(include, here)).await?;
        Held::with_memories(graph, holder, holdings, include).await
    }

    /// What the agent whose subject is `agent` holds, as [`Held::read`] gives it, in the projects `known`
    /// holds.
    async fn of_agent(
        graph: &ProjectGraph,
        known: &Known,
        agent: &str,
        include: &[Section],
        here: Option<EntityId>,
    ) -> Result<Held> {
        let holdings = working_set::read_agent(graph, known, agent, &extent(include, here)).await?;
        Held::with_memories(graph, Holder::Agent(agent), holdings, include).await
    }

    /// `holdings`, which are `holder`'s, with its memories where `include` selects them.
    async fn with_memories(
        graph: &ProjectGraph,
        holder: Holder<'_>,
        holdings: Vec<Holding>,
        include: &[Section],
    ) -> Result<Held> {
        let included = include.is_empty() || include.contains(&Section::Memories);
        // An agent no principal is bound to is given one line alone, so no memory is read for it.
        let memories = match included && !holdings.is_empty() {
            true => Some(Memories::read(graph, holder).await.map_err(|why| MemoriesNotRead::new(&why))),
            false => None,
        };
        Ok(Held { holdings, memories, nothing_to_show: None })
    }

    /// What the own thread of a session that a command names holds, read as [`Held::read`] reads it:
    /// nothing where no principal at work is bound to it.
    async fn of_named(
        graph: &ProjectGraph,
        named: &NamedOwnThread,
        include: &[Section],
        here: Option<EntityId>,
    ) -> Result<Held> {
        match &named.own_thread {
            OwnThread::AtWork(subject) => Held::read(graph, Holder::Agent(subject), include, here).await,
            OwnThread::AllRetired | OwnThread::NeverBound => Ok(Held::default()),
        }
    }
}

/// What a working set is read for `include` (every section when it names none), with the ready
/// tasks of `here`, the project the command runs in, by its record.
fn extent(include: &[Section], here: Option<EntityId>) -> Extent {
    let selected = |kind: &SectionKind| {
        include.contains(&match kind {
            SectionKind::AskedOfYou | SectionKind::YouAsked => Section::Questions,
            SectionKind::Assigned => Section::Assigned,
            SectionKind::Unread => Section::Unread,
            SectionKind::Ready => Section::Ready,
        })
    };
    Extent {
        sections: SectionKind::ALL.into_iter().filter(|kind| include.is_empty() || selected(kind)).collect(),
        ready_in: here,
        ready: LISTED_READY,
        unread: LISTED_UNREAD,
        // The tasks on hold are counted ([`SetAside`]), so no reason is read, nor one that does not
        // read met.
        hold_reasons: false,
    }
}

/// The project the directory the command runs in finds, without `--project`: where the commands
/// the text names run unless they name another. It only decides whether a command the text names
/// needs `--project`, so a directory that finds none, or not one alone, is none, and every command
/// is named with its project; it never fails the read.
fn directory_project(paths: &Paths) -> Option<Uuid> {
    let here = std::env::current_dir().ok()?;
    project::resolve(paths, &here, None).ok().map(|resolved| resolved.project.id)
}

/// A part of what `fwd context` prints, which `--include` selects: a caller that keeps the text
/// where any change costs it, such as a system prompt, takes the parts that change only when what
/// the agent holds does, and leaves out those that change with each notification and each task
/// filed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub(crate) enum Section {
    Questions,
    Assigned,
    Unread,
    Ready,
    Memories,
}

/// What `fwd context` tells the principal of the project it runs in beside what it holds, as its
/// other commands tell it: a lead's guidance on making a triage agent (`lead_guidance`), and the
/// notice of a triage agent that serves nothing (`unbound_notice`).
#[derive(Default)]
struct Notices {
    guidance: Option<String>,
    unbound: Option<String>,
}

impl Notices {
    async fn to(graph: &ProjectGraph, principal: EntityId, scope: Option<EntityId>) -> Result<Notices> {
        Ok(Notices {
            guidance: lead_guidance(graph, principal, scope).await?,
            unbound: unbound_notice(graph, principal).await?,
        })
    }

    fn lines(&self) -> Vec<String> {
        self.guidance.iter().chain(&self.unbound).cloned().collect()
    }
}

/// What `fwd context` prints, before it is fitted to its budget.
struct Contents {
    /// The format it was read for, which its intentions are printed in.
    format: Format,
    /// The intentions assigned to the holdings' principals, each once: the first holding's first,
    /// each holding's in the order they were assigned.
    intentions: Vec<PrintedIntention>,
    /// The ids of the intentions assigned to them that could not be read, or of the assignments
    /// that could not be ([`intentions::assigned_to`]).
    unreadable_intentions: Vec<EntityId>,
    /// What each principal holds, of the tasks assigned to it the active ones alone
    /// ([`SetAside::take_from`]).
    holdings: Vec<Holding>,
    /// How many of the tasks assigned to each principal are in its backlog and on hold, in
    /// `holdings`' order: said as counts, and not listed.
    aside: Vec<SetAside>,
    /// The memories attached to whomever it was read for, or that they could not be read; none where
    /// they are not included.
    memories: Option<Result<Memories, MemoriesNotRead>>,
    /// The agent read for, which the line for an agent no principal is bound to names.
    agent: Option<ReadFor>,
    /// What that agent is told where it holds nothing, as it was read ([`Held::nothing_to_show`]).
    nothing_to_show: Option<NothingToShow>,
    /// The project the directory the command runs in finds ([`directory_project`]): a command the
    /// text names for another project's records carries `--project`.
    directory: Option<Uuid>,
    /// The scope the command works in: the record of its project, and its title.
    scope: Option<(EntityId, String)>,
    /// The page's address, for a panel that links to what it draws: the daemon's
    /// ([`daemon_page`]), or the one the MCP endpoint that runs the command gives.
    page: String,
    /// The command that prints the questions, the assigned tasks and the memories whole
    /// ([`whole_command`]).
    whole_command: String,
}

/// What `fwd context` prints: text, or JSON with the line saying what was left out, which is said
/// beside it.
enum Answer {
    Text(String),
    Json(Value, Option<String>),
}

impl Contents {
    /// What `fwd context` prints in `format` of `held`, read through `graph`.
    #[allow(clippy::too_many_arguments)]
    async fn new(
        graph: &ProjectGraph,
        format: Format,
        Held { mut holdings, memories, nothing_to_show }: Held,
        agent: Option<&ReadFor>,
        directory: Option<Uuid>,
        scope: Option<EntityId>,
        page: String,
        whole_command: String,
    ) -> Result<Contents> {
        let scope = match scope {
            Some(scope) => match graph.follow::<(ScopeView, TitleView)>(scope).await? {
                Followed::Held { found: (scope, title), .. } => Some((scope.project_id()?, title.title()?)),
                Followed::NotHeld => None,
            },
            None => None,
        };
        let (intentions, unreadable_intentions) = assigned_intentions(graph, format, &holdings, directory).await?;
        let aside = holdings.iter_mut().map(SetAside::take_from).collect();
        Ok(Contents {
            format,
            intentions,
            unreadable_intentions,
            holdings,
            aside,
            memories,
            agent: agent.cloned(),
            nothing_to_show,
            directory,
            scope,
            page,
            whole_command,
        })
    }

    /// What to print, fitted to `max_chars`, or with `--format hook` to [`Budget::Start`]; a hook's
    /// text ends with `notices` before its last lines, as other commands say them beside their
    /// answer. Which intentions keep their words and which records are given is chosen together
    /// ([`Contents::fit_with_words`]). Where leaving out every record and all words still leaves it
    /// longer than the budget, its last line says so, with both numbers.
    fn answer(&self, max_chars: Option<usize>, notices: &[String]) -> Answer {
        let budget = max_chars.map(Budget::MaxChars).or((self.format == Format::Hook).then_some(Budget::Start));
        let room = budget.map(Budget::room);
        // Compared with `room` alone, so nothing where there is no budget.
        let size = |out: &str| budget.map_or(0, |budget| budget.size(out));
        match self.format {
            Format::Pane => unreachable!("run_cli refuses --format pane for every command but reply"),
            Format::Json => {
                // The JSON holds the words of an intention since ended too.
                let most = self.intentions.len();
                let (shown, words) =
                    self.fit_with_words(room, most, |shown, words| size(&pretty(&self.json(shown, words))));
                let json = self.json(&shown, words);
                let length = size(&pretty(&json));
                let too_long = room.filter(|room| length > *room).map(|_| length);
                Answer::Json(json, self.last_line(&shown, words, budget, too_long))
            }
            Format::Text | Format::Hook => {
                let notices = if self.format == Format::Hook { notices } else { &[] };
                let most = self.active();
                let text = |shown: &Shown, words, too_long| self.text(shown, words, notices, budget, too_long);
                let (shown, words) = self.fit_with_words(room, most, |shown, words| size(&text(shown, words, None)));
                let mut fitted = text(&shown, words, None);
                if room.is_some_and(|room| size(&fitted) > room) {
                    // The line states the length of the text that holds it, so its count is found
                    // by writing it until it states its own length.
                    let mut stated = 0;
                    while size(&fitted) != stated {
                        stated = size(&fitted);
                        fitted = text(&shown, words, Some(stated));
                    }
                }
                Answer::Text(fitted)
            }
        }
    }

    /// How many of the intentions are active: assigned and not ended.
    fn active(&self) -> usize {
        self.intentions.iter().filter(|i| i.active).count()
    }

    /// Each intention, in the order they print, with whether it keeps its words when `words` of
    /// them do: the active ones keep theirs first, in that order, then those since ended, whose
    /// words only the JSON holds, so that a budget leaves out an ended intention's words before an
    /// active one's.
    fn keeping(&self, words: usize) -> impl Iterator<Item = (&PrintedIntention, bool)> {
        let active = self.active();
        let (mut actives, mut ended) = (0, 0);
        self.intentions.iter().map(move |i| {
            let place = if i.active {
                actives += 1;
                actives - 1
            } else {
                ended += 1;
                active + ended - 1
            };
            (i, place < words)
        })
    }

    /// The text: the active intentions, the first `words` of them with their words
    /// ([`Contents::keeping`]); then for each holding, who the agent is there, then each section
    /// with records shown, one line each, a record of another project than its principal's naming
    /// that project, after its active tasks how many tasks it has in its backlog and how many on
    /// hold, when it has any, and what of each section could not be read; then the agent's memories
    /// ([`Memories::lines`]), or the line that says they could not be read ([`MemoriesNotRead::line`]),
    /// which no budget leaves out; then what asks it to go through what its session holds, where that is many
    /// ([`Contents::nudges`]), which no budget leaves out; then what it is told of keeping these lists true
    /// ([`Contents::upkeep`]), `notices`, how to go on, the two in one line where a budget shortened them
    /// ([`Contents::short_directions`]), and the last line ([`Contents::last_line`]):
    /// that `budget` left something out, or that a list was held to its limit, and, given `too_long`
    /// (the text's length), that it is longer than the budget.
    fn text(
        &self,
        shown: &Shown,
        words: usize,
        notices: &[String],
        budget: Option<Budget>,
        too_long: Option<usize>,
    ) -> String {
        if self.holdings.is_empty() {
            return [Some(self.unbound_line()), self.last_line(shown, words, budget, too_long)]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join("\n");
        }
        let mut lines = self.intention_lines(words);
        for ((h, counts), aside) in self.holdings.iter().zip(&shown.sections).zip(&self.aside) {
            let scope = match &self.scope {
                Some((project, title)) if *project == h.project.record => format!(", in the scope {title}"),
                _ => String::new(),
            };
            lines.push(format!(
                "fwdcentaur context for {} ({}) in {}{scope}.",
                h.handle,
                h.role_word(),
                h.project.name
            ));
            for (section, &n) in h.sections.iter().zip(counts) {
                if n > 0 {
                    lines.push(format!("{} ({}):", header(section.kind), section.total));
                    lines.extend(section.records[..n].iter().map(|r| record_line(h, section.kind, r)));
                }
                let assigned = section.kind == SectionKind::Assigned;
                if assigned {
                    lines.extend(aside.lines());
                }
                if let Some(first) = section.unreadable.iter().min() {
                    // A task that could not be read is not known to be active.
                    let what = if assigned { "tasks assigned to you" } else { noun(section.kind) };
                    lines.push(format!(
                        "{} {what} could not be read, the first {}",
                        section.unreadable.len(),
                        short_id(first)
                    ));
                }
            }
        }
        match &self.memories {
            Some(Ok(memories)) => lines.extend(memories.lines(shown.memories)),
            Some(Err(not_read)) => lines.push(not_read.line()),
            None => {}
        }
        lines.extend(self.nudges().map(|nudge| nudge.says));
        let whole = self.gives_directions_whole(shown, words, budget);
        lines.push(if whole { self.upkeep() } else { self.short_directions() });
        lines.extend(notices.iter().cloned());
        lines.extend(self.next().filter(|_| whole));
        lines.extend(self.last_line(shown, words, budget, too_long));
        lines.join("\n")
    }

    /// The active intentions as the text gives them, before everything else: a heading that counts
    /// those not ended, then each intention, the first `words` of the active ones with their words,
    /// one since ended in one line; then what could not be read. Nothing when none is assigned.
    fn intention_lines(&self, words: usize) -> Vec<String> {
        let mut lines = Vec::new();
        if !self.intentions.is_empty() {
            lines.push(format!("Active Intentions ({}):", self.active()));
            for (i, keeps) in self.keeping(words) {
                let Printed::Text { lines: before, words: said } = &i.printed else {
                    unreachable!("intentions read for text are rendered as text")
                };
                lines.push(if keeps { format!("{before}{said}") } else { before.clone() });
            }
        }
        if let Some(first) = self.unreadable_intentions.iter().min() {
            let n = self.unreadable_intentions.len();
            lines.push(format!("{n} intentions assigned to you could not be read, the first {}", short_id(first)));
        }
        lines
    }

    /// The active intentions as the JSON gives them: each one, never left out, the first `words` of
    /// them with their words ([`Contents::keeping`]) and the others' words null.
    fn intentions_json(&self, words: usize) -> Value {
        let records: Vec<Value> = self
            .keeping(words)
            .map(|(i, keeps)| {
                let Printed::Json(record) = &i.printed else {
                    unreachable!("intentions read for JSON are rendered as JSON")
                };
                let mut record = record.clone();
                if !keeps {
                    record["words"] = Value::Null;
                }
                record
            })
            .collect();
        json!({
            "section": "active_intentions",
            "shown": records.len(),
            "of": records.len(),
            "rest": (words < self.active()).then(|| self.whole_command.clone()),
            "unreadable": unreadable_json(&self.unreadable_intentions),
            "records": records,
        })
    }

    /// What asks the agent to go through what its session holds, of each kind it holds many of.
    fn nudges(&self) -> impl Iterator<Item = Nudge> + '_ {
        self.memories_read().and_then(Memories::nudge).into_iter()
    }

    /// The memories, where they are included and could be read.
    fn memories_read(&self) -> Option<&Memories> {
        self.memories.as_ref()?.as_ref().ok()
    }

    /// Whether the section `kind` is among those read for any holding.
    fn includes(&self, kind: SectionKind) -> bool {
        self.holdings.iter().any(|h| h.sections.iter().any(|s| s.kind == kind))
    }

    /// Whether the answer is a person's, who writes, touches and detaches no memory of their own.
    fn read_for_a_person(&self) -> bool {
        self.holdings.iter().all(|h| h.kind == PrincipalKind::Human)
    }

    /// What the agent is told of keeping true what it has just read, in one line after its lists.
    /// The person reads the same lists beside the chat as what is current, so a task the agent
    /// stopped working on, a question since answered or an intention it no longer works by
    /// misleads them from the moment it is so until the agent says it, and an agent that says it
    /// only at the end says it late. So the line names, for the tasks, the questions and the memories
    /// when they are included and for the intentions always, the commands that say it; those of the
    /// memories to an agent alone, since each, as it is given there, refuses a person.
    fn upkeep(&self) -> String {
        let mut ways = Vec::new();
        if self.includes(SectionKind::Assigned) {
            ways.push("`fwd task hold <id> --reason <why>` when you stop working on a task, `fwd task start <id>` when you go on, `fwd task submit <id> --evidence <what shows it>` once it is merged or finished");
        }
        if self.includes(SectionKind::AskedOfYou) || self.includes(SectionKind::YouAsked) {
            ways.push("`fwd message resolve <id>` when a question you asked is answered, `fwd ask` for a new one");
        }
        ways.push("`fwd intention unassign <id>` when an intention no longer guides the work");
        if self.memories.is_some() && !self.read_for_a_person() {
            ways.push("`fwd memory create '<one sentence>' --why <why>` for what the next reader would otherwise have to learn again, `fwd memory touch --for <what it bore on> <id>` for one that shaped what you did, and only for that, `fwd memory detach --reason <why> <id>` when one no longer bears on the work");
        }
        format!(
            "Keep these lists true as you work, not at the end: {}. The person reads them beside your chat as what is current.",
            ways.join("; ")
        )
    }

    /// How to go on from the sections included: taking work from the ready tasks, and reading the
    /// unread notifications; none when neither is included.
    fn next(&self) -> Option<String> {
        let ways: Vec<&str> = [
            (SectionKind::Ready, "`fwd task next --claim` to take work"),
            (SectionKind::Unread, "`fwd inbox pop` to read notifications"),
        ]
        .into_iter()
        .filter(|(kind, _)| self.includes(*kind))
        .map(|(_, way)| way)
        .collect();
        (!ways.is_empty()).then(|| format!("Use {}.", ways.join(", ")))
    }

    /// The JSON a panel draws: the page's address; the section of the active intentions, the first
    /// `words` of them with their words, and that of the memories, where they are included
    /// ([`Memories::json`]), or that they could not be read ([`MemoriesNotRead::json`]); what asks the agent
    /// to go through what its session holds ([`Contents::nudges`]); and for each principal its project, its name, its role and its
    /// sections, each with how many records it shows of how many, the command that prints
    /// the rest when some are left out, how many could not be read and the first of them, and its
    /// records shown, in the text's order, each with its path on the page and, when it is another
    /// than the principal's, its project; the section of its active tasks also with how many tasks
    /// it has in its backlog (`backlog`) and on hold (`on_hold`).
    fn json(&self, shown: &Shown, words: usize) -> Value {
        if self.holdings.is_empty() {
            let fix = match self.way_in() {
                WayIn::Itself(ItsOwnWayIn::NameItself) => format!("fwd {NAME_YOURSELF}"),
                WayIn::Itself(ItsOwnWayIn::NameOrSucceed) => {
                    format!("fwd {NAME_YOURSELF}, or fwd {SUCCEED} when this session carries on another's work")
                }
                WayIn::Itself(ItsOwnWayIn::AwaitTheApp(words)) => words,
                WayIn::AsItsViewSays => COMES_TO_BE_BOUND.to_string(),
                WayIn::ComeBack => COMES_BACK.to_string(),
                WayIn::AsTold(told) => told.fix,
            };
            return json!({"state": "unbound", "page": self.page, "fix": fix});
        }
        let principals: Vec<Value> = self
            .holdings
            .iter()
            .zip(&shown.sections)
            .zip(&self.aside)
            .map(|((h, counts), aside)| {
                let sections: Vec<Value> = h
                    .sections
                    .iter()
                    .zip(counts)
                    .map(|(s, &n)| {
                        let records: Vec<Value> = s.records[..n].iter().map(|r| record_json(h, s.kind, r)).collect();
                        let mut section = json!({
                            "section": s.kind.to_string(),
                            "shown": n,
                            "of": s.total,
                            "rest": (n < s.total).then(|| self.rest(h, s.kind, s.total + s.listed_elsewhere)),
                            "unreadable": unreadable_json(&s.unreadable),
                            "records": records,
                        });
                        if s.kind == SectionKind::Assigned {
                            section["backlog"] = json!(aside.backlog);
                            section["on_hold"] = json!(aside.on_hold);
                        }
                        section
                    })
                    .collect();
                json!({
                    "project": {"id": h.project.uuid.to_string(), "name": h.project.name},
                    "name": h.handle,
                    "role": h.role_word(),
                    "sections": sections,
                })
            })
            .collect();
        let mut sections = vec![self.intentions_json(words)];
        sections.extend(self.memories.as_ref().map(|read| match read {
            Ok(memories) => memories.json(shown.memories, &self.whole_command),
            Err(not_read) => not_read.json(),
        }));
        let nudges: Vec<Value> = self.nudges().map(|nudge| nudge.json()).collect();
        json!({"state": "bound", "page": self.page, "sections": sections, "nudges": nudges, "principals": principals})
    }

    /// The one line for an agent no principal is bound to, which says how it comes to hold work.
    fn unbound_line(&self) -> String {
        let unbound = || {
            let whom = match &self.agent {
                Some(ReadFor::Itself { subject, .. }) => subject::words(subject),
                Some(ReadFor::OwnThreadOf(named)) => format!("the own thread of the session {}", named.session),
                None => "this agent".to_string(),
            };
            format!("fwd: nothing to show: no principal is bound to {whom} in any project")
        };
        match self.way_in() {
            WayIn::Itself(way) => format!("{}; {}", unbound(), way.words("")),
            WayIn::AsItsViewSays => format!("{}. {COMES_TO_BE_BOUND}", unbound()),
            WayIn::ComeBack => format!("{}, except retired ones. {COMES_BACK}", unbound()),
            WayIn::AsTold(told) => format!("fwd: nothing to show: {}", told.line),
        }
    }

    /// How an agent no principal is bound to comes to hold work ([`WayIn`]): one that runs the command as
    /// it is told ([`Held::nothing_to_show`]), or else by where its session's key comes from
    /// ([`ItsOwnWayIn::of`]); for a session the command names, wherever its key comes from, by whether its
    /// own thread ever had a principal.
    fn way_in(&self) -> WayIn {
        if let Some(told) = &self.nothing_to_show {
            return WayIn::AsTold(told.clone());
        }
        match &self.agent {
            Some(ReadFor::OwnThreadOf(NamedOwnThread { own_thread: OwnThread::NeverBound, .. })) => {
                WayIn::AsItsViewSays
            }
            Some(ReadFor::OwnThreadOf(_)) => WayIn::ComeBack,
            Some(ReadFor::Itself { origin, .. }) => WayIn::Itself(ItsOwnWayIn::of(origin.as_ref())),
            None => WayIn::Itself(ItsOwnWayIn::of(None)),
        }
    }
}

impl ItsOwnWayIn {
    /// The way of an agent whose session's key comes from `origin`: never by succession where the command
    /// carries an app id whose record lists anything, and never by naming itself inside a desktop session
    /// fwd knows.
    fn of(origin: Option<&Origin>) -> ItsOwnWayIn {
        if let Some(words) = origin.and_then(Origin::awaiting_the_app) {
            return ItsOwnWayIn::AwaitTheApp(words);
        }
        match origin {
            Some(Origin::App) => ItsOwnWayIn::NameItself,
            Some(Origin::NotVouched { why: NotVouched::NotListed, known: false, .. }) => ItsOwnWayIn::NameItself,
            Some(Origin::NotVouched { .. } | Origin::Conversation) | None => ItsOwnWayIn::NameOrSucceed,
        }
    }

    /// The way as a sentence says it, where a command that names the agent needs `project_flag`.
    fn words(&self, project_flag: &str) -> String {
        let names = format!("name yourself with `fwd {project_flag}{NAME_YOURSELF}`");
        match self {
            ItsOwnWayIn::NameItself => names,
            ItsOwnWayIn::NameOrSucceed => {
                format!("{names}, or `fwd {project_flag}{SUCCEED}` when this session carries on another's work")
            }
            ItsOwnWayIn::AwaitTheApp(words) => words.clone(),
        }
    }

    /// The way in a project where the agent has no principal: the one of `projects` its command runs in, or
    /// where it runs in none, one the command that names it leaves to the agent.
    fn in_a_project_with_none(&self, projects: &[InProject]) -> String {
        match (self, projects.iter().find(|project| project.here)) {
            (_, Some(here)) => self.words(&here.project_flag),
            (ItsOwnWayIn::AwaitTheApp(words), None) => words.clone(),
            (_, None) => format!("in a project where you have none, {}", self.words("--project <project> ")),
        }
    }
}

/// An intention assigned to one of the agent's principals, as `fwd context` prints it in the format
/// it was read for, rendered once from its views.
struct PrintedIntention {
    /// Whether it is active, neither fulfilled nor withdrawn, as its status read when it was
    /// rendered, so that the heading's count and what it prints agree.
    active: bool,
    printed: Printed,
}

/// What an intention prints, in the format it was read for.
enum Printed {
    /// Its lines, then its words, which a budget leaves out last of all; for one since ended, the
    /// one line saying so, and no words.
    Text { lines: String, words: String },
    /// Its record, as `fwd intention show` gives it with a record's path and project, its words
    /// among its fields.
    Json(Value),
}

impl PrintedIntention {
    /// The intention `record` assigned to `h`'s principal, read in `there`, its principal's
    /// project's graph, as one of `project`, as it prints in `format`. In the text, its short id
    /// and title, its project when that is not the principal's, then whose words its description
    /// holds and the day they were written down, when a quotation names its speaker, then the
    /// description; for one since ended, that it is still assigned and the command that takes it
    /// off, run from `directory`'s project. In the JSON, its record.
    async fn of(
        there: &ProjectGraph,
        format: Format,
        h: &Holding,
        directory: Option<Uuid>,
        project: &Whose,
        record: &(PlacementView, IntentionParts),
    ) -> Result<PrintedIntention> {
        let (placement, (_, title, description, _)) = record;
        let ended = intentions::outcome(there.component_of::<ClosedView>(placement).await?.as_ref())?;
        let active = ended.is_none();
        if format == Format::Json {
            let mut json = crate::intentions::intention_json(there, record).await?;
            json["path"] = Value::Null;
            json["project"] = match project {
                Whose::Other(p) => json!({"id": p.uuid.to_string(), "name": p.name}),
                Whose::This => Value::Null,
            };
            return Ok(PrintedIntention { active, printed: Printed::Json(json) });
        }
        let short = short_id(&placement.id());
        let title = title.title()?.split_whitespace().collect::<Vec<_>>().join(" ");
        let elsewhere = match project {
            Whose::Other(p) => format!(" in {}", p.name),
            Whose::This => String::new(),
        };
        let printed = if active {
            let spoken = match crate::intentions::spoken(there, record).await? {
                Some((speaker, day, _)) => format!("\n  @{speaker}, {day}"),
                None => String::new(),
            };
            let lines = format!("{short} {title}{elsewhere}{spoken}");
            let words = ops::text(description.description())?;
            Printed::Text { lines, words: crate::intentions::words_after(&words) }
        } else {
            let flag = if directory == Some(h.project.uuid) {
                String::new()
            } else {
                format!(" {}", runs_in::project_flag(&h.project.name))
            };
            let status = intentions::status(ended);
            let lines = format!(
                "{short} {title}{elsewhere} [{status}]: still assigned to you; `fwd{flag} intention unassign {short}` takes it off"
            );
            Printed::Text { lines, words: String::new() }
        };
        Ok(PrintedIntention { active, printed })
    }
}

/// How many of the tasks assigned to a principal `fwd context` does not list: those in its backlog,
/// and those on hold.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct SetAside {
    backlog: usize,
    on_hold: usize,
}

impl SetAside {
    /// Takes out of the tasks `h` is assigned those that are not active, and gives how many they
    /// were, so that what an agent reads as its context starts over holds what is current: its
    /// active intentions, its open questions and the tasks it works on now. `fwd context` lists the
    /// active tasks, as the session view lists them for the person (`TaskStatus::listed_as`), and
    /// says of those that are next up and of the parked ones only how many they are (D287, "Active
    /// Tasks lists only what is being worked on now; what is next up for the session is its
    /// backlog, shown as a count"; D281, "A task on hold has the status on hold: it is in progress
    /// nowhere").
    fn take_from(h: &mut Holding) -> SetAside {
        let mut aside = SetAside::default();
        let Some(assigned) = h.sections.iter_mut().find(|s| s.kind == SectionKind::Assigned) else { return aside };
        assigned.records.retain(|r| {
            let RecordKind::Task { status: Some(status), .. } = r.kind else { return true };
            match status.listed_as() {
                Some(ListedAs::Backlog) => aside.backlog += 1,
                Some(ListedAs::OnHold) => aside.on_hold += 1,
                // No finished task is among those assigned.
                Some(ListedAs::Active) | None => return true,
            }
            false
        });
        assigned.total -= aside.backlog + aside.on_hold;
        aside
    }

    /// The lines that give the counts after the active tasks, the backlog's first, each left out
    /// at zero.
    fn lines(self) -> impl Iterator<Item = String> {
        [("Backlog", self.backlog), ("On hold", self.on_hold)]
            .into_iter()
            .filter(|(_, tasks)| *tasks > 0)
            .map(|(what, tasks)| format!("{what}: {tasks}"))
    }
}

/// The intentions assigned to the principals of `holdings`, each once, as `fwd context` prints them
/// in `format`: the first holding's first and each holding's in the order they were assigned, each
/// named with its project when that is not its principal's; and the ids of those that could not be
/// read, which, as every record `fwd context` cannot read, are not listed but counted.
async fn assigned_intentions(
    graph: &ProjectGraph,
    format: Format,
    holdings: &[Holding],
    directory: Option<Uuid>,
) -> Result<(Vec<PrintedIntention>, Vec<EntityId>)> {
    let mut listed = HashSet::new();
    let (mut printed, mut unreadable) = (Vec::new(), Vec::new());
    for h in holdings {
        let there = graph.graph_of_project(&h.project);
        for Assigned { id, intention, .. } in intentions::assigned_to(&there, h.principal).await? {
            if !listed.insert(id) {
                continue;
            }
            match intention {
                Followed::Held { project, found, .. } => {
                    match PrintedIntention::of(&there, format, h, directory, &project, &found).await {
                        Ok(intention) => printed.push(intention),
                        Err(_) => unreadable.push(id),
                    }
                }
                Followed::NotHeld => unreadable.push(id),
            }
        }
    }
    Ok((printed, unreadable))
}

/// A record of `h`'s section `kind` as one line: its short id, the form the page shows and every
/// command takes, its title ([`listed_title`]), and the project it is in when that is not `h`'s.
fn record_line(h: &Holding, kind: SectionKind, r: &Record) -> String {
    let elsewhere =
        if r.project.record == h.project.record { String::new() } else { format!(" in {}", r.project.name) };
    format!("{} {}{elsewhere}", short_id(&r.id), listed_title(kind, r))
}

/// A record of `h`'s section `kind` as the JSON gives it: its whole id, its kind, its title as its
/// line has it ([`listed_title`]), its path on the page (null where the page has no route of its own
/// for it), and the project it is in when that is not `h`'s (null otherwise).
fn record_json(h: &Holding, kind: SectionKind, r: &Record) -> Value {
    let project = (r.project.record != h.project.record)
        .then(|| json!({"id": r.project.uuid.to_string(), "name": r.project.name}));
    json!({
        "id": r.id.to_base64(),
        "kind": r.kind.to_string(),
        "title": listed_title(kind, r),
        "path": r.route.as_ref().map(|route| page_path(r.project.uuid, route)),
        "project": project,
    })
}

/// What the JSON says of the records of a section that could not be read, by their ids `unreadable`: how
/// many they are and the least of them; null where each could.
fn unreadable_json(unreadable: &[EntityId]) -> Value {
    let first = unreadable.iter().min();
    json!(first.map(|first| json!({"count": unreadable.len(), "first": first.to_base64()})))
}

/// What a record's line says of it after its id, in the section `kind`: a question asked of the
/// agent by whom it is from, one it asked by whom it asks, each before its first words; a task
/// assigned to it with its status in brackets, and a ready task by its title alone; a
/// notification by its sentence. Its whitespace is collapsed once it is composed, so that a name
/// or a text that holds newlines, or no text at all, makes one line with no space left at its
/// end.
fn listed_title(kind: SectionKind, r: &Record) -> String {
    let line = match &r.kind {
        RecordKind::Ask(Asking::Of { from }) => format!("from @{}: {}", from.handle, r.title),
        RecordKind::Ask(Asking::By { to: Addressee::Principal(to) }) => format!("to @{}: {}", to.handle, r.title),
        RecordKind::Ask(Asking::By { to: Addressee::Name(name) }) => format!("to @{name}: {}", r.title),
        RecordKind::Ask(Asking::By { to: Addressee::NoOne }) => format!("to no one in particular: {}", r.title),
        RecordKind::Task { status: Some(status), .. } if kind == SectionKind::Assigned => {
            format!("{} [{status}]", r.title)
        }
        RecordKind::Task { .. } | RecordKind::Notification => r.title.clone(),
    };
    line.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `value` as `--format json` prints it.
fn pretty(value: &Value) -> String {
    serde_json::to_string_pretty(value).expect("a JSON value always serializes: its keys are strings")
}

fn header(kind: SectionKind) -> &'static str {
    match kind {
        SectionKind::AskedOfYou => "Questions asked of you",
        SectionKind::YouAsked => "Questions you asked",
        SectionKind::Assigned => "Active tasks",
        SectionKind::Unread => "Unread notifications",
        SectionKind::Ready => "Ready to start",
    }
}

fn noun(kind: SectionKind) -> &'static str {
    match kind {
        SectionKind::AskedOfYou => "questions asked of you",
        SectionKind::YouAsked => "questions you asked",
        SectionKind::Assigned => "active tasks",
        SectionKind::Unread => "unread notifications",
        SectionKind::Ready => "ready tasks",
    }
}

/// Whether `fwd context`'s answer has been written, held while it is written, so that the line a
/// deadline prints comes neither inside an answer nor after one.
static ANSWERED: Mutex<bool> = Mutex::new(false);

/// Writes `text`, `fwd context`'s answer, on standard output.
fn write_answer(text: &str) -> Result<()> {
    let mut answered = ANSWERED.lock().unwrap_or_else(PoisonError::into_inner);
    *answered = true;
    let mut out = std::io::stdout().lock();
    writeln!(out, "{text}").and_then(|()| out.flush()).context("writing the answer on standard output")
}

/// Says `line` on standard error; a line that cannot be written has no reader left, and costs the
/// command nothing.
fn say(line: &str) {
    let _ = writeln!(std::io::stderr(), "{line}");
}

/// The deadline `fwd context --timeout` gives, and whether its one line is JSON: read from the
/// command line before the command runs, so that it bounds all of it.
pub(crate) struct Deadline {
    within: Duration,
    json: bool,
}

pub(crate) fn deadline() -> Option<Deadline> {
    let cli = Cli::try_parse().ok()?;
    let Command::Context { timeout: Some(seconds), .. } = cli.command else { return None };
    Some(Deadline { within: Duration::from_secs(seconds), json: format_of(&cli) == Format::Json })
}

/// Runs `ran`, a `fwd context` given `--timeout`, and ends the process with exit 0 whatever becomes
/// of it, so that a hook or a skill that runs it neither fails nor waits past the deadline. A
/// thread of its own ends the process at the deadline, whatever the command is doing then, reading
/// its standard input or a checkout's git files included, which no future's timeout could
/// interrupt, and writing its answer too: an answer being written then is not waited for. An error,
/// and the deadline passing first, are said in one line, as JSON with `--format json`, unless the
/// answer was written. The process ends at once, without shutting the runtime down, which can wait
/// for good on a thread left inside Ankurah (`watch::end` says how).
pub(crate) async fn within(deadline: Deadline, ran: impl Future<Output = Result<()>>) -> ! {
    let Deadline { within, json } = deadline;
    std::thread::spawn(move || {
        std::thread::sleep(within);
        let answered = match ANSWERED.try_lock() {
            Ok(answered) => Some(answered),
            Err(TryLockError::Poisoned(answered)) => Some(answered.into_inner()),
            Err(TryLockError::WouldBlock) => None,
        };
        if let Some(mut answered) = answered {
            nothing_to_show(&mut answered, json, &format!("it did not finish within {}s", within.as_secs()));
        }
        std::process::exit(0)
    });
    if let Err(error) = ran.await {
        let mut answered = ANSWERED.lock().unwrap_or_else(PoisonError::into_inner);
        nothing_to_show(&mut answered, json, &format!("{error:#}"));
    }
    std::process::exit(0)
}

/// Says in one line why there is nothing to show, unless the answer was written (`answered`); a
/// line that cannot be written has no reader left.
fn nothing_to_show(answered: &mut bool, json: bool, why: &str) {
    if *answered {
        return;
    }
    *answered = true;
    let why = why.split_whitespace().collect::<Vec<_>>().join(" ");
    let line = if json {
        json!({"state": "unavailable", "reason": why}).to_string()
    } else {
        format!("fwd: nothing to show: {why}")
    };
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{line}").and_then(|()| out.flush());
}

#[cfg(test)]
mod tests {
    use super::memories::tests::memories as some_memories;
    use super::*;
    use fwd_core::model::TaskStatus;
    use fwd_core::project_graph::ProjectRecord;
    use fwd_core::route::Route;
    use fwd_core::working_set::{Party, Section};

    pub(super) fn project(n: u8) -> ProjectRecord {
        let name = ["alpha", "beta"][usize::from(n)].to_string();
        ProjectRecord { record: EntityId::from_bytes([100 + n; 32]), uuid: Uuid::from_bytes([n + 1; 16]), name }
    }

    /// A holding in `project` with a section of each `kinds`, each holding the first of its pair of
    /// records of the second: every task in progress, every question to or from one person and wanted
    /// next.
    pub(super) fn holding(project_n: u8, sections: &[(SectionKind, usize, usize)]) -> Holding {
        let ines = || Party { id: EntityId::from_bytes([201; 32]), handle: "ines".into() };
        let record_kind = |kind: SectionKind| match kind {
            AskedOfYou => RecordKind::Ask(Asking::Of { from: ines() }),
            YouAsked => RecordKind::Ask(Asking::By { to: Addressee::Principal(ines()) }),
            Assigned | Ready => RecordKind::Task { status: Some(TaskStatus::InProgress), hold_reason: None },
            Unread => RecordKind::Notification,
        };
        let sections = sections
            .iter()
            .map(|&(kind, records, total)| Section {
                kind,
                total,
                listed_elsewhere: 0,
                unreadable: Vec::new(),
                records: (0..records)
                    .map(|i| Record {
                        id: EntityId::from_bytes([i as u8; 32]),
                        kind: record_kind(kind),
                        title: format!("{kind} {i}"),
                        text: None,
                        created: None,
                        changed: None,
                        edited_by: None,
                        about: None,
                        priority: matches!(kind, AskedOfYou | YouAsked).then_some(MessagePriority::Next),
                        project: project(project_n),
                        route: Some(Route::task(EntityId::from_bytes([i as u8; 32]))),
                    })
                    .collect(),
            })
            .collect();
        Holding {
            project: project(project_n),
            principal: EntityId::from_bytes([200; 32]),
            handle: "impl-a".into(),
            kind: PrincipalKind::Agent,
            role: Some(AgentRole::Implementer),
            subject: None,
            sections,
            hold_reasons_read_of: Vec::new(),
        }
    }

    /// The contents of `holdings`, read for the text, run in the first one's project's directory,
    /// the tasks that are not active among them set aside as they are once read.
    pub(super) fn contents(mut holdings: Vec<Holding>) -> Contents {
        let directory = holdings.first().map(|h| h.project.uuid);
        let aside = holdings.iter_mut().map(SetAside::take_from).collect();
        Contents {
            format: Format::Text,
            intentions: Vec::new(),
            unreadable_intentions: Vec::new(),
            holdings,
            aside,
            memories: None,
            agent: None,
            nothing_to_show: None,
            directory,
            scope: None,
            page: "http://127.0.0.1:1/".into(),
            whole_command: "fwd context --format text".into(),
        }
    }

    /// The first of each section's records, as many as `sections` gives for each holding, no memory, and
    /// the standing directions whole.
    pub(super) fn of_sections<const HOLDINGS: usize>(sections: [Vec<usize>; HOLDINGS]) -> Shown {
        Shown { sections: sections.into(), memories: 0, directions_whole: true }
    }

    use SectionKind::*;

    /// An agent no principal is bound to is told how it comes to hold work by what fwd knows of its
    /// session: one keyed by its conversation, as in a terminal, to name itself or succeed another;
    /// one whose session the desktop app keys, or whose app id's record lists other conversations,
    /// to name itself, never to succeed (docs/DECISIONS.md, D277 and D278); and one inside a
    /// desktop session fwd knows, whose record does not list its conversation yet, to run the
    /// command again shortly, and to name itself only as an engine started from inside the session.
    #[test]
    fn an_unbound_agent_is_told_how_it_comes_to_hold_work_by_what_fwd_knows_of_its_session() {
        let unbound = |subject: &str, origin: Origin, format: Format| {
            let agent = Some(ReadFor::Itself { subject: subject.into(), origin: Some(origin) });
            Contents { holdings: Vec::new(), agent, format, ..contents(Vec::new()) }
        };
        let text = |read: Contents| match read.answer(None, &[]) {
            Answer::Text(text) => text,
            Answer::Json(..) => panic!("text"),
        };
        let fix = |read: Contents| match read.answer(None, &[]) {
            Answer::Json(json, _) => json["fix"].as_str().expect("a fix").to_string(),
            Answer::Text(_) => panic!("JSON"),
        };
        let unbound_to = |key: &str| {
            format!("fwd: nothing to show: no principal is bound to the agent claude-code:{key}/main in any project")
        };
        let name_or_succeed = "name yourself with `fwd principal add <name> --role <role>`, or `fwd principal add <name> --succeeds <old name>` when this session carries on another's work";
        let in_a_terminal = || unbound("claude-code:c1/main", Origin::Conversation, Format::Text);
        assert_eq!(text(in_a_terminal()), format!("{}; {name_or_succeed}", unbound_to("c1")));
        let json = unbound("claude-code:c1/main", Origin::Conversation, Format::Json);
        assert_eq!(
            fix(json),
            "fwd principal add <name> --role <role>, or fwd principal add <name> --succeeds <old name> when this session carries on another's work"
        );
        let kept = unbound("claude-code:local_x/main", Origin::App, Format::Text);
        assert_eq!(
            text(kept),
            format!("{}; name yourself with `fwd principal add <name> --role <role>`", unbound_to("local_x"))
        );
        assert_eq!(
            fix(unbound("claude-code:local_x/main", Origin::App, Format::Json)),
            "fwd principal add <name> --role <role>"
        );
        let nested = |known| Origin::NotVouched { app_session: "local_x".into(), why: NotVouched::NotListed, known };
        let new_to_fwd = unbound("claude-code:c9/main", nested(false), Format::Text);
        assert!(!text(new_to_fwd).contains("--succeeds"), "the app's record lists the session's conversations");
        let unread = Origin::NotVouched { app_session: "local_x".into(), why: NotVouched::Unread, known: false };
        assert!(text(unbound("claude-code:c9/main", unread, Format::Text)).contains("--succeeds"));
        let awaiting = text(unbound("claude-code:c9/main", nested(true), Format::Text));
        let words = "this conversation runs inside the desktop session local_x, whose agents fwd knows, but the desktop app's record of that session does not list this conversation, so fwd acts as none of them here: after going back to an earlier message or a /clear, the session's own agents run the command again shortly, once the app has written the conversation down, and name nothing; an engine started from inside the session is an agent of its own, and names itself with `fwd principal add <name> --role <role>`";
        assert_eq!(awaiting, format!("{}; {words}", unbound_to("c9")));
        assert_eq!(fix(unbound("claude-code:c9/main", nested(true), Format::Json)), words);
    }

    /// `fwd context` lists the tasks an agent works on now and counts the others: a task in
    /// progress or in review is listed, with its status, and the heading counts those; a task that
    /// is open or proposed is in the backlog and one on hold is on hold, each in no list, and a
    /// line each after the active tasks says how many they are, the backlog's first, which a budget
    /// that leaves out every active task leaves in; the JSON gives the list and both counts. An
    /// agent with nothing in its backlog or on hold gets no such line.
    #[test]
    fn the_backlog_and_the_tasks_on_hold_are_counted_after_the_active_tasks_and_not_listed() {
        let mut mixed = holding(0, &[(Assigned, 6, 6)]);
        let statuses = [
            TaskStatus::InProgress,
            TaskStatus::OnHold,
            TaskStatus::InReview,
            TaskStatus::Open,
            TaskStatus::Proposed,
            TaskStatus::OnHold,
        ];
        for (record, status) in mixed.sections[0].records.iter_mut().zip(statuses) {
            let hold_reason = (status == TaskStatus::OnHold).then(|| "waits for the merge".to_string());
            record.kind = RecordKind::Task { status: Some(status), hold_reason };
        }
        let mut parked = holding(1, &[(Assigned, 2, 2)]);
        parked.sections[0].records[1].kind =
            RecordKind::Task { status: Some(TaskStatus::OnHold), hold_reason: Some("waits for the merge".into()) };
        let p = contents(vec![mixed, parked, holding(0, &[(Assigned, 1, 1)])]);
        let id = |n: u8| short_id(&EntityId::from_bytes([n; 32]));
        let shown = p.fit(None, |_| 0);
        let text = p.text(&shown, 0, &[], None, None);
        assert_eq!(
            text.lines().take(12).collect::<Vec<_>>(),
            [
                "fwdcentaur context for impl-a (implementer) in alpha.".to_string(),
                "Active tasks (2):".into(),
                format!("{} assigned 0 [in_progress]", id(0)),
                format!("{} assigned 2 [in_review]", id(2)),
                "Backlog: 2".into(),
                "On hold: 2".into(),
                "fwdcentaur context for impl-a (implementer) in beta.".into(),
                "Active tasks (1):".into(),
                format!("{} assigned 0 [in_progress]", id(0)),
                "On hold: 1".into(),
                "fwdcentaur context for impl-a (implementer) in alpha.".into(),
                "Active tasks (1):".into(),
            ],
            "{text}"
        );
        assert_eq!((text.matches("Backlog:").count(), text.matches("On hold:").count()), (1, 2), "{text}");

        let cut = p.text(&of_sections([vec![0], vec![1], vec![1]]), 0, &[], Some(Budget::Start), None);
        assert_eq!(cut.lines().skip(1).take(2).collect::<Vec<_>>(), ["Backlog: 2", "On hold: 2"], "{cut}");
        assert!(
            cut.lines()
                .last()
                .is_some_and(|line| line.ends_with(": `fwd context --format text` prints every active task")),
            "{cut}"
        );

        let json = p.json(&shown, 0);
        let section = |principal: usize| &json["principals"][principal]["sections"][0];
        let counted = |principal: usize| {
            let section = section(principal);
            (section["of"].clone(), section["backlog"].clone(), section["on_hold"].clone())
        };
        assert_eq!(section(0)["section"], "assigned");
        assert_eq!(counted(0), (json!(2), json!(2), json!(2)));
        let titles: Vec<&Value> = section(0)["records"].as_array().into_iter().flatten().map(|r| &r["title"]).collect();
        assert_eq!(titles, [&json!("assigned 0 [in_progress]"), &json!("assigned 2 [in_review]")]);
        assert_eq!(counted(1), (json!(1), json!(0), json!(1)));
        assert_eq!(counted(2), (json!(1), json!(0), json!(0)));
    }

    /// After its lists the agent is told to keep them true as it works, with the commands that
    /// say so for the lists included: those of its tasks and of its questions when those are
    /// read, and that of an intention always. An agent no principal is bound to holds no list,
    /// and is told nothing of it.
    #[test]
    fn the_agent_is_told_to_keep_its_lists_true_with_the_commands_for_the_lists_included() {
        let tasks = "`fwd task hold <id> --reason <why>` when you stop working on a task, `fwd task start <id>` when you go on, `fwd task submit <id> --evidence <what shows it>` once it is merged or finished";
        let questions = "`fwd message resolve <id>` when a question you asked is answered, `fwd ask` for a new one";
        let intentions = "`fwd intention unassign <id>` when an intention no longer guides the work";
        let told = |ways: &[&str]| {
            format!(
                "Keep these lists true as you work, not at the end: {}. The person reads them beside your chat as what is current.",
                ways.join("; ")
            )
        };
        let whole = contents(vec![holding(0, &[(YouAsked, 1, 1), (Assigned, 1, 1), (Ready, 1, 1)])]);
        let text = whole.text(&whole.fit(None, |_| 0), 0, &["a notice".into()], None, None);
        assert_eq!(
            text.lines().skip(7).collect::<Vec<_>>(),
            [told(&[tasks, questions, intentions]).as_str(), "a notice", "Use `fwd task next --claim` to take work."],
            "{text}"
        );
        assert_eq!(contents(vec![holding(0, &[(AskedOfYou, 0, 0)])]).upkeep(), told(&[questions, intentions]));
        assert_eq!(
            contents(vec![holding(0, &[(Assigned, 0, 0), (Unread, 0, 0)])]).upkeep(),
            told(&[tasks, intentions])
        );
        assert_eq!(contents(vec![holding(0, &[(Unread, 0, 0)])]).upkeep(), told(&[intentions]));

        let unbound = contents(Vec::new());
        let text = unbound.text(&unbound.fit(None, |_| 0), 0, &[], None, None);
        assert!(!text.contains("Keep these lists true"), "{text}");
    }

    /// Where the memories are included, and there alone, the agent is told with the rest how to write one
    /// down, when to touch one and when to let one go, whether it has any or not; and a person, whom those
    /// commands refuse, is not.
    #[test]
    fn the_line_on_keeping_the_lists_true_names_the_memory_commands_where_memories_are_included() {
        let read = |held: Option<Memories>| Contents {
            memories: held.map(Ok),
            ..contents(vec![holding(0, &[(Unread, 0, 0)])])
        };
        let told = |ways: &str| {
            format!("Keep these lists true as you work, not at the end: `fwd intention unassign <id>` when an intention no longer guides the work{ways}. The person reads them beside your chat as what is current.")
        };
        let of_memories = "; `fwd memory create '<one sentence>' --why <why>` for what the next reader would otherwise have to learn again, `fwd memory touch --for <what it bore on> <id>` for one that shaped what you did, and only for that, `fwd memory detach --reason <why> <id>` when one no longer bears on the work";
        assert_eq!(read(None).upkeep(), told(""));
        assert_eq!(read(Some(some_memories(0))).upkeep(), told(of_memories));
        assert_eq!(read(Some(some_memories(2))).upkeep(), told(of_memories));
        let mut for_a_person = read(Some(some_memories(0)));
        for_a_person.holdings[0].kind = PrincipalKind::Human;
        assert_eq!(for_a_person.upkeep(), told(""));
    }

    /// A record of another project than its principal's names that project on its line and in the
    /// JSON, which gives its path in that project; what could not be read is said by count and by
    /// the least of its ids, so that the same set always names the same one.
    #[test]
    fn a_record_of_another_project_names_it_and_what_could_not_be_read_is_said() {
        let mut p = contents(vec![holding(0, &[(Assigned, 1, 1)])]);
        let moved = &mut p.holdings[0].sections[0];
        moved.records[0].project = project(1);
        moved.unreadable = vec![EntityId::from_bytes([9; 32]), EntityId::from_bytes([8; 32])];
        let shown = p.fit(None, |_| 0);
        let text = p.text(&shown, 0, &[], None, None);
        let id = EntityId::from_bytes([0; 32]);
        assert!(text.contains(&format!("{} assigned 0 [in_progress] in beta\n", short_id(&id))), "{text}");
        assert!(
            text.contains(&format!(
                "2 tasks assigned to you could not be read, the first {}",
                short_id(&EntityId::from_bytes([8; 32]))
            )),
            "{text}"
        );
        let json = p.json(&shown, 0);
        let section = &json["principals"][0]["sections"][0];
        assert_eq!(section["records"][0]["project"]["name"], "beta");
        assert_eq!(section["records"][0]["path"], format!("?p={}#/tasks/{}", project(1).uuid, id.to_base64()));
        assert_eq!(section["unreadable"], json!({"count": 2, "first": EntityId::from_bytes([8; 32]).to_base64()}));
    }
}
