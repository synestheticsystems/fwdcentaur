//! What a Codex thread alone can do about the principals bound to it, or to none, for the sentences that
//! refuse a command over them (docs/design/agents-and-inbox.md, "A Codex thread's shell"): name itself
//! where nobody is bound to it, bring its own principal back where that one has retired, retire one itself
//! where two are bound to it, and have a person bind it another where its own has retired.
//!
//! A command given neither `--as` nor FWD_AS is the thread's, and fwd cannot tell a person who types one in
//! the thread's shell from the thread. So [`A_PERSON_HERE`], the person's way, ends each refusal of one that
//! tells the thread what to do about its own principal:
//! - to name itself ([`unnamed`]) or to bring its own back ([`way_back`]), and what keeps it from either
//!   while its id is bound under another session ([`why_split_here`]);
//! - that its `principal add` asks for a second name, or for a person's ([`refuse_add`]);
//! - that its `principal add` asks for the name of an agent that nobody is bound to, which it may take over
//!   (`carried_agent::with_its_bind_here`).
//!
//! So does a `fwd context` that shows the thread nothing ([`none_at_work`](super::none_at_work)). It does
//! not stand on the refusal of a `principal bind`, which binds the thread whatever it is given, so that `--as`
//! is no person's way there; of any command while two at work are bound to the thread, which gives `--as`
//! itself ([`RETIRES_ONE_BY_ITSELF`]); nor on what the core refuses any agent, such as a second lead.

use crate::codex::why_split;
use crate::retired::{come_back_command, unless_its_role_is_held, WayBack};
use crate::{App, Command, PrincipalCommand};
use anyhow::{bail, Result};
use fwd_core::model::{AgentRole, PrincipalKind, PrincipalView};
use fwd_core::project_graph::ProjectGraph;
use fwd_core::subject::{self, Agent};
use fwd_core::{naming, ops};

/// What ends the refusal of a command given neither `--as` nor FWD_AS, for whoever is not the thread, where
/// the head of this file says.
pub(crate) const A_PERSON_HERE: &str = "; a person typing in this shell gives `--as <their name>`";

/// That `own`, the principal of a thread, is retired, and the command that brings it back.
fn comes_back(own: &PrincipalView, project_flag: &str) -> Result<String> {
    let (command, unless) = (come_back_command(own, project_flag)?, unless_its_role_is_held(own));
    Ok(format!("is retired, and {command} brings it back{unless}"))
}

/// The command by which a thread nobody is bound to names itself, and what name it takes.
pub(super) fn naming_command(project_flag: &str) -> String {
    format!(
        "`fwd {project_flag}principal add <name> --role {}`, with a name no other principal of this project has",
        ops::ROLE_WORDS
    )
}

/// What keeps `thread` from a principal of `principals`, those of a project, while another at work there is
/// bound to its id under another session ([`why_split`]), and `own`, the one bound to the thread, is none or
/// retired, with what the thread does in its shell then: none where there is no such other. Once a person has
/// retired that one, the thread names itself, or brings its own back.
pub(super) fn why_split_here(
    thread: &Agent,
    principals: &[PrincipalView],
    own: Option<&PrincipalView>,
    project_flag: &str,
) -> Result<Option<String>> {
    let then = match own {
        None => format!("names itself, {}", naming_command(project_flag)),
        Some(own) => {
            let unless = unless_its_role_is_held(own);
            format!("brings its own, @{}, back with {}{unless}", own.handle()?, come_back_command(own, project_flag)?)
        }
    };
    why_split(principals, thread, project_flag, &then)
}

/// Refuses a command that `thread` runs as itself with [`why_split_here`], where that keeps it from a
/// principal.
fn refuse_split_here(
    thread: &Agent,
    principals: &[PrincipalView],
    own: Option<&PrincipalView>,
    project_flag: &str,
) -> Result<()> {
    match why_split_here(thread, principals, own, project_flag)? {
        Some(why) => bail!("{why}{A_PERSON_HERE}"),
        None => Ok(()),
    }
}

/// What `thread`, which no principal of the project is bound to, is told where a command of its own writes,
/// or reads its own inbox or tasks.
pub(crate) async fn unnamed(app: &App, thread: &Agent) -> Result<String> {
    let (principals, flag) = (ops::principals(app.graph()).await?, &app.project_flag_if_needed);
    if let Some(why) = why_split_here(thread, &principals, None, flag)? {
        return Ok(format!("{why}{A_PERSON_HERE}"));
    }
    let way = format!("name yourself and select your role, {}{A_PERSON_HERE}", naming_command(flag));
    Ok(subject::unnamed(&thread.to_string(), Some(way)))
}

/// Whether `command`, typed in a thread's shell, is the thread's own: one given no name to act as, but for
/// `principal bind`, which carries the thread with a name or without.
fn is_the_threads_own(app: &App, command: &Command) -> bool {
    app.subject.is_some() && !matches!(command, Command::Principal { command: PrincipalCommand::Bind { .. } })
}

/// Refuses `command`, a write by `own`, the retired principal of `thread`, while another at work is bound to
/// the thread's id under another session, where the command is the thread's own: `own` does not come back by
/// the command such a one is given ([`way_back`]) until a person has retired that other.
pub(crate) async fn refuse_own_while_split(
    app: &App,
    thread: &Agent,
    own: &PrincipalView,
    command: &Command,
) -> Result<()> {
    if !is_the_threads_own(app, command) {
        return Ok(());
    }
    refuse_split_here(thread, &ops::principals(app.graph()).await?, Some(own), &app.project_flag_if_needed)
}

/// What the refusal of a write by `own`, a retired principal, says of its way back where `command`, typed
/// in the shell of `thread`, is refused. One given a name to act as is given a command that names `own` by
/// `--as`, since a name in the thread's FWD_AS would make it another's, and so is `principal bind`. Any
/// other is the thread's own, and is given its own.
pub(crate) async fn way_back<'a>(
    app: &'a App,
    thread: &Agent,
    own: &PrincipalView,
    command: &Command,
) -> Result<WayBack<'a>> {
    let project_flag = &app.project_flag_if_needed;
    if !is_the_threads_own(app, command) {
        let harness_adds = held_still(app, thread, command).await?;
        return Ok(WayBack { named: true, project_flag, harness_adds });
    }
    let unless = match unless_its_role_is_held(own) {
        "" => String::new(),
        unless => format!("; it comes back{unless}"),
    };
    Ok(WayBack { named: false, project_flag, harness_adds: format!("{unless}{A_PERSON_HERE}") })
}

/// What a `principal add` that a thread runs as itself asks for, as far as its refusal turns on it.
pub(super) struct Adds<'a> {
    pub name: &'a str,
    pub role: Option<AgentRole>,
    /// The principal whose job the one it adds carries on.
    pub succeeds: Option<&'a str>,
}

/// Refuses `adds`, which `thread` runs as itself where `own` is the principal bound to it, if one is, where
/// it would not name the thread or add `own` again: while another at work is bound to the thread's id under
/// another session, unless `own` is at work beside it; for a person's name; and for a new name while `own`
/// is the thread's, at work or retired, since a subject binds one principal. What is refused of any
/// agent's `add` beside, such as another agent's name, is left to `ops::add_principal`.
pub(super) async fn refuse_add(
    thread: &Agent,
    graph: &ProjectGraph,
    principals: &[PrincipalView],
    own: Option<&PrincipalView>,
    adds: Adds<'_>,
    project_flag: &str,
) -> Result<()> {
    let at_work = own.map(|own| own.active()).transpose()?.unwrap_or(false);
    if !at_work {
        refuse_split_here(thread, principals, own, project_flag)?;
    }
    let name = naming::bare(adds.name);
    let named = naming::principal_named(graph, name, None).await?;
    let person = match &named {
        Some(named) if named.kind()? == PrincipalKind::Human => Some(named),
        _ => None,
    };
    if let Some(person) = person {
        let way = match own {
            None => format!(", and a thread names itself, {}", naming_command(project_flag)),
            Some(own) if !at_work => {
                format!("; @{}, bound to this thread, {}", own.handle()?, comes_back(own, project_flag)?)
            }
            Some(_) => String::new(),
        };
        bail!("the name `{}` is taken: a person of this project has it{way}{A_PERSON_HERE}", person.handle()?);
    }
    let Some(own) = own.filter(|_| named.is_none()) else { return Ok(()) };
    let (handle, mut ways) = (own.handle()?, Vec::new());
    if !at_work {
        ways.push(format!("@{handle} {}", comes_back(own, project_flag)?));
    }
    match adds.succeeds {
        None => ways.push(for_another_agent(adds.role, None)),
        Some(old) => match ops::predecessor(graph, old, Some(own.id()), |_| BY_NAMING_THAT_ONE.to_string()).await {
            Ok(old) => {
                ways.push(for_another_agent(adds.role, ops::role_of(&old)));
                if at_work {
                    ways.push(carries_it_on_itself(own, &old, project_flag)?);
                }
            }
            Err(why) => ways.push(format!("{why:#}")),
        },
    }
    bail!(
        "this command runs as {}, which is @{handle} already, and a subject binds one principal: {}{A_PERSON_HERE}",
        subject::words(&thread.to_string()),
        ways.join("; ")
    )
}

/// How a refused `principal add --succeeds` asks for the one that carries on the job by now, where the one it
/// named was succeeded already.
const BY_NAMING_THAT_ONE: &str = "by this same command with that one's name after `--succeeds`";

/// How a principal for another agent is made where a thread's `principal add`, which asks for `role` if for
/// any, is refused: with a role where neither that command nor the one it is to succeed, whose role is `held`,
/// gives it, and with `held` where the command asks for another.
fn for_another_agent(role: Option<AgentRole>, held: Option<AgentRole>) -> String {
    let role = match (role, held) {
        (None, None) => format!(", and a role, `--role {}`", ops::ROLE_WORDS),
        (Some(role), Some(held)) if role != held => {
            format!(", and the role of the one it succeeds, `--role {held}`")
        }
        _ => String::new(),
    };
    format!(
        "a principal for another agent is made by this same command given its name to act as, `--as <name>` after `fwd`{role}"
    )
}

/// How `own`, a thread's principal at work, carries on the job of `old` itself, by its id, which a shell
/// takes as it is whatever the name holds; that it holds the role of `old` then, where it has another; and
/// what may keep it from that.
fn carries_it_on_itself(own: &PrincipalView, old: &PrincipalView, project_flag: &str) -> Result<String> {
    let takes = match (ops::role_of(old), ops::role_of(own)) {
        (Some(role), Some(its_own)) if role != its_own => format!(", as {role} and no longer as {its_own},"),
        _ => String::new(),
    };
    Ok(format!(
        "this thread itself carries on @{}'s job{takes} with `fwd {project_flag}principal succeed {}`{}",
        old.handle()?,
        old.id().to_base64(),
        unless_its_role_is_held(old)
    ))
}

/// How a Codex thread that two principals which are not retired are bound to retires the one it is not
/// itself: each of its commands that names nobody is refused, and one with `--as` runs in its shell.
pub const RETIRES_ONE_BY_ITSELF: &str = ", or the thread itself does from its shell, where a command given `--as` is not refused, naming the one it is (`fwd --as <its id> principal retire <the other's id>`)";

/// What `thread`, whose own principal has retired, is told beside how that one comes back where `command`
/// asks to bind it to another: the retired one holds the thread still, so neither leaving it retired nor
/// bringing it back lets the thread bind the other; and the person's command that does, where there is
/// one (`ops::admin_bind_refusal`). Empty for any other command, and where the principal asked for is
/// nobody's or is the thread's already.
async fn held_still(app: &App, thread: &Agent, command: &Command) -> Result<String> {
    let Command::Principal { command: PrincipalCommand::Bind { handle } } = command else {
        return Ok(String::new());
    };
    let (graph, name, subject) = (app.graph(), naming::bare(handle), thread.to_string());
    let Some(asked) = naming::principal_named(graph, name, None).await? else { return Ok(String::new()) };
    if asked.subject().ok().flatten().as_deref() == Some(&subject) {
        return Ok(String::new());
    }
    let (principals, asked_for) = (ops::principals(graph).await?, asked.handle()?);
    Ok(match ops::admin_bind_refusal(graph, &principals, &asked, thread).await? {
        None => format!(
            "; it still holds this thread, to which only a person binds @{asked_for}: `fwd {}admin bind {name} --subject {subject}`",
            app.project_flag_if_needed
        ),
        Some(_) => format!(
            "; it still holds this thread, and no command binds @{asked_for} to it: the person's `fwd admin bind` takes only a lead at work that no agent is bound to, in a session with no other lead"
        ),
    })
}
