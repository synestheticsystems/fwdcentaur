//! What is said of a principal that has retired: that its writes are refused, which principal carries on its
//! job, and the command that brings it back, with what may keep it from coming back. The refusal of any
//! agent's write says it, and so does what a Codex thread is told in its shell (`codex::shell`) and what
//! `fwd context` says to an agent it shows nothing (`agent_context::none_at_work`).

use anyhow::{bail, Result};
use fwd_core::model::{AgentRole, PrincipalKind, PrincipalView};
use fwd_core::ops;
use fwd_core::project_graph::ProjectGraph;

/// What the way back of a retired principal ([`refuse_retired`]) says that the principal itself does not
/// decide: by default its command gives neither `--as` nor `--project`, and nothing follows it.
#[derive(Default)]
pub(crate) struct WayBack<'a> {
    /// Whether the command that brings the principal back names it by `--as`.
    pub named: bool,
    /// The flag of the project that command is to run in, where it needs one
    /// ([`crate::App::project_flag_if_needed`]).
    pub project_flag: &'a str,
    /// What the harness of the agent that runs the refused command alone says, which ends the sentence.
    pub harness_adds: String,
}

/// Refuses a write by `p` while it is retired (task Wbkkwpyq): a principal retires when its
/// job ends (docs/DECISIONS.md, D123, "A subagent retires its own user when its job ends"), and no
/// picker offers it from then on, while a write of its would not bring it back, so an agent resumed
/// after it retired itself would write on as an author the pickers hide. The sentence names the way
/// back, `fwd principal add` run as the principal, which [`crate::refuse_by_identity`] lets through, as
/// `way_back` has it: with the role the principal holds, and for one succeeded, which holds none since
/// its role moved, with the roles to choose from and the name of its successor, which carries on its job.
pub(crate) async fn refuse_retired(graph: &ProjectGraph, p: &PrincipalView, way_back: WayBack<'_>) -> Result<()> {
    if p.active()? {
        return Ok(());
    }
    let (handle, succeeded) = (p.handle()?, succession(graph, p).await?);
    let WayBack { named, project_flag, harness_adds } = way_back;
    let as_it = if named { format!("--as {handle} ") } else { String::new() };
    let command = come_back_command(p, &format!("{as_it}{project_flag}"))?;
    bail!(
        "`@{handle}` is retired{succeeded}, and a retired principal writes nothing, since no picker offers it: to write again, bring it back first with {command}, run as it{harness_adds}"
    )
}

/// The command by which the retired principal `p` comes back, run as it, with `options` after `fwd`: with
/// the role it holds, and the roles to choose from where it holds none.
pub(crate) fn come_back_command(p: &PrincipalView, options: &str) -> Result<String> {
    let role = match p.kind()? {
        PrincipalKind::Human => String::new(),
        PrincipalKind::Agent => {
            format!(" --role {}", ops::role_of(p).map_or_else(|| ops::ROLE_WORDS.to_string(), |r| r.to_string()))
        }
    };
    Ok(format!("`fwd {options}principal add {}{role}`", p.handle()?))
}

/// What ends a sentence that gives the command by which the retired principal `p` comes back, where another
/// may hold its role by then, which refuses that command. A principal that holds no role takes one as it
/// comes back.
pub(crate) fn unless_its_role_is_held(p: &PrincipalView) -> &'static str {
    match ops::role_of(p) {
        Some(AgentRole::Implementer | AgentRole::Reviewer) => "",
        Some(AgentRole::Lead | AgentRole::Triage) | None => {
            " unless another holds its role (the lead of its session, or the triage agent of what it serves)"
        }
    }
}

/// What is said of the retired principal `p` of `graph`'s project where another succeeded it, after that it
/// is retired: empty where none did.
pub(crate) async fn succession(graph: &ProjectGraph, p: &PrincipalView) -> Result<String> {
    Ok(match p.succeeded_by()?.map(|r| r.id()).transpose()? {
        Some(successor) => {
            format!(", succeeded by @{}, which carries on its job", ops::handle_of(graph, successor).await?)
        }
        None => String::new(),
    })
}
