//! Whom a command that carries a subject acts as, and the refusals that say why it acts as no one:
//! the principal of the project bound to the subject, which of several, what a typed `--as` may
//! name beside it, and what an agent no principal is bound to is told (docs/design/agents-and-inbox.md,
//! "An agent's identity"; docs/DECISIONS.md, D112 and D118).

use super::{bound_to, parts, words};
use crate::model::PrincipalView;
use crate::project_graph::ProjectGraph;
use crate::{naming, ops};
use ankurah::EntityId;
use anyhow::{bail, Result};
use std::cmp::Reverse;

/// The principal of the project bound to `subject`, as whom a command that carries the subject
/// acts: none while the agent has not named itself, else the one bound to it, retired or not.
/// Several can be bound to one subject: two `fwd principal add`s of one agent at once bind two, and
/// the move to a session's key binds a principal beside a retired one (`crate::session_key`). Of
/// several, the command acts as:
///
/// - the one that is not retired, where exactly one is;
/// - the one that wrote last, where every one is retired (`wrote_last_first` says why);
/// - none of them, where two or more are not retired: fwd does not guess which the agent is, and
///   refuses the command, listing the ones that are not retired by id. Every command that carries
///   the subject is refused so before it runs, `fwd principal retire` among them, so it takes one
///   that does not carry it to retire all but one of them (`fwd principal retire <id>`), and the
///   refusal says whose: the person's, another agent's, or one a Claude Code agent runs itself
///   that the plugin did not stamp, with `--as` naming the one it is.
pub async fn principal_of(graph: &ProjectGraph, subject: &str) -> Result<Option<PrincipalView>> {
    principal_among(&ops::principals(graph).await?, subject)
}

/// The principal of `principals`, those of one project, bound to `subject`, as [`principal_of`]
/// reads it, for a reader that holds them already: the one bound to it; of several, the one that is
/// not retired, or the one that wrote last where every one is retired; and refused where two or
/// more are not retired.
pub fn principal_among(principals: &[PrincipalView], subject: &str) -> Result<Option<PrincipalView>> {
    let bound = bound_to(principals, subject);
    let active: Vec<&PrincipalView> = bound.iter().copied().filter(|p| p.active().unwrap_or(false)).collect();
    let one = match (bound.as_slice(), active.as_slice()) {
        // The one principal bound to the subject, retired or not, and of several the one that is
        // not retired. Neither answer turns on when a principal last wrote, so that is not read.
        ([one], _) | (_, [one]) => Some(*one),
        // No principal that is not retired is bound to the subject, and not one retired principal
        // alone. Where none at all is bound, the agent has not named itself. Where several retired
        // principals are bound, the agent still has to be named, and to be able to come back, so
        // the command acts as one of them: refusing it, as two that are not retired are refused,
        // would refuse the agent every command, `fwd principal add` among them, with no principal
        // left to retire. It acts as the first of them in the order of [`wrote_last_first`], the
        // one that wrote last. A retired principal writes nothing, so the choice attributes
        // nothing: it decides whose name `fwd whoami` gives the agent, whose inbox and tasks the
        // agent's reads show, and which principal `fwd principal add <its name>`, run as it, brings
        // back. The others stay bound and count for nothing, as a retired principal left under an
        // earlier conversation of the session does (`crate::session_key`).
        (retired, []) => wrote_last_first(retired.iter().copied())?.first().copied(),
        (_, not_retired) => bail!(refusal_of_several_not_retired(subject, not_retired)),
    };
    Ok(one.cloned())
}

/// The refusal of a command that carries `subject` while `not_retired`, two or more principals of
/// the project that are not retired, are bound to it, so that fwd would have to guess which of them
/// the agent is. It lists them, and says who retires all but one, since no command that carries
/// the subject can: each is refused so before it runs, `fwd principal retire` among them. The
/// person can, and another agent; a Claude Code agent can itself, in a command the plugin does not
/// stamp, with `--as` naming the one it is, since a typed `--as` writes in a session whose agents
/// are bound (docs/DECISIONS.md, D120). The command the sentence gives the agent starts with
/// `env`, which the plugin's hook leaves alone (crates/fwd/src/claude_code.rs, `stampable`): the
/// same command without it is stamped, carries the subject, and is refused in its turn.
fn refusal_of_several_not_retired(subject: &str, not_retired: &[&PrincipalView]) -> String {
    let mut listed: Vec<String> = not_retired
        .iter()
        .map(|p| format!("{} ({})", p.id().to_base64().chars().take(8).collect::<String>(), naming::what(p)))
        .collect();
    listed.sort();
    let itself = match parts(subject) {
        Some(("Claude Code", ..)) => ", or the agent itself does in a command the fwd plugin does not stamp, as one that starts with `env` is not, with `--as` naming the one it is (`env fwd --as <its id> principal retire <the other's id>`)",
        _ => "",
    };
    format!(
        "{} principals of this project that are not retired are bound to {}, and a command acts as one, so each of its commands is refused, `fwd principal retire` too, until all but one of them are retired: the person or another agent retires the ones it is not (`fwd principal retire <id>`){itself}: {}",
        not_retired.len(),
        words(subject),
        listed.join(", ")
    )
}

/// `retired`, retired principals, the one that wrote last first: the order that says which of
/// several retired principals bound to one subject the agent is. Nothing recorded says which, so
/// the order is a choice: the one that wrote last is the principal the agent last wrote as. One
/// that never wrote counts lowest, and of two that wrote at the same moment the one with the
/// greater id comes first, so that the order is the same in whatever order the principals are
/// read. A command that carries the subject acts as the first ([`principal_among`]), and of
/// several bound to one subject a move between a session's key and one of its conversations takes
/// the first (`crate::session_key`), so that the one that moves is the one the agent acts as.
pub(crate) fn wrote_last_first<'a>(
    retired: impl IntoIterator<Item = &'a PrincipalView>,
) -> Result<Vec<&'a PrincipalView>> {
    let mut last_writes = Vec::new();
    for p in retired {
        last_writes.push(((p.last_active()?, p.id()), p));
    }
    last_writes.sort_by_key(|(last_write, _)| Reverse(*last_write));
    Ok(last_writes.into_iter().map(|(_, p)| p).collect())
}

/// Whom a command that carries `subject` acts as, given the `--as` typed on its command line, when
/// one was (`FWD_AS` is not read where a subject is, since a settings file's `env` block reaches
/// every agent of the session): the principal bound to the subject, and none while the agent has
/// not named itself. A typed `--as` must name that principal, since an agent acts only as itself;
/// one that names another principal, or any `--as` while the agent has not named itself, is refused
/// with the sentence saying so. `fwd principal bind` reads its `--as` itself.
pub async fn caller(graph: &ProjectGraph, subject: &str, typed_as: Option<&str>) -> Result<Option<EntityId>> {
    caller_bound(graph, principal_of(graph, subject).await?, subject, typed_as).await
}

/// Whom a command that carries `subject` acts as, as [`caller`] finds it, given `bound`, the
/// principal bound to the subject ([`principal_of`]), for a reader that read it already.
pub async fn caller_bound(
    graph: &ProjectGraph,
    bound: Option<PrincipalView>,
    subject: &str,
    typed_as: Option<&str>,
) -> Result<Option<EntityId>> {
    if let Some(typed) = typed_as {
        let named = naming::principal_named(graph, naming::bare(typed), None).await?;
        match (&bound, named) {
            (Some(b), Some(n)) if n.id() == b.id() => {}
            (Some(b), _) => bail!(
                "`--as {typed}` asks to act as another principal, but this command runs as {}, whose principal is @{}, and an agent acts only as itself: leave `--as` off",
                words(subject),
                b.handle()?
            ),
            (None, _) => bail!(
                "this command runs as {}, which has not named itself in this project, and an agent acts only as itself, so `--as {typed}` is refused: {}",
                words(subject),
                how_to_name_itself()
            ),
        }
    }
    Ok(bound.map(|p| p.id()))
}

/// How an agent that has not named itself does, for the sentences that refuse it.
fn how_to_name_itself() -> String {
    format!(
        "name yourself and select your role, `fwd principal add <name> --role {}`, with a name no other principal of this project has (`fwd principal list --all`); or take over, once, a principal from before the fwd plugin that no agent is bound to: `fwd --as <its name> principal bind <its name>`",
        ops::ROLE_WORDS
    )
}

/// The refusal of a command that writes, or that reads or marks the caller's own inbox or reads its
/// own tasks, from the Claude Code agent `subject` while no principal of the project is bound to it.
pub fn unnamed(subject: &str) -> String {
    format!(
        "this command runs as {}, which has not named itself in this project, and an agent writes, and reads its own inbox and its own tasks, only as itself: {}",
        words(subject),
        how_to_name_itself()
    )
}

/// The refusal of a command that writes or marks notifications, or that reads the inbox or the
/// tasks of the principal it acts as, in the Claude Code session `session`, when it carries no
/// agent's stamp and no `--as` typed on its command line (and for a read, no FWD_AS either), and
/// `bound` is a principal bound to one of the session's agents: fwd cannot tell which of them runs
/// it, and FWD_AS cannot tell it either, since every agent of the session inherits it; nor is it the
/// person's, since any of the session's agents may have run it (task JFASz_E2). The sentence names
/// both ways out: the plugin's stamp, and a typed `--as`, which no agent inherits
/// (docs/DECISIONS.md, D120).
pub fn unstamped(session: &str, bound: &str) -> String {
    format!(
        "this command runs in the Claude Code session {session}, whose agents act as themselves (@{bound} is bound to one of them), but it carries no agent's stamp, so fwd cannot tell which agent runs it, and FWD_AS cannot tell it either, since every agent of the session inherits it: run fwd on its own, which the fwd plugin stamps with the agent that runs it (a command made only of fwd, cd and the filters head, tail, grep, wc, jq, sort, uniq and cut reading fwd's output, with no `$` or backtick outside single quotes and no redirection but 2>&1 and /dev/null, in a call that does not ask to run outside the sandbox with dangerouslyDisableSandbox) and which acts as that agent once it has named itself (`fwd principal add <name> --role {}`), or type `--as <name>` on the command, which acts as the principal it names",
        ops::ROLE_WORDS
    )
}
