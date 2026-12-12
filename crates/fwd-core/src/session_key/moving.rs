//! The move of a session's principals to its key: which principals bound under a conversation's id
//! move, and which stay, so that an agent acts under the key as a build from before the key had it
//! act in a conversation of its session, retired or not, by the rules that bind a principal to an
//! agent. The back-out runs the same move the other way, from the key to the session's latest
//! conversation (`super::undo`), so that it binds a principal nowhere these rules forbid. An agent
//! acts as the one principal bound to it, or, where several are, the one that is not retired, and
//! where every one is retired the one that wrote last (`subject::principal_among`). So a retired
//! principal holds no place against one that is not: a session's own thread can have a retired
//! principal under each earlier conversation beside one that is not, its lead succeeded after each
//! rewind. The principals that are not retired move first, each only to a place no other that is
//! not retired holds, and one that holds lead only where no other leads the session, since a
//! session has one lead (`ops::lead_of_session`). Then a retired one moves only to a place no
//! principal holds. Beside one that is not retired it would take no place. Beside a retired one,
//! its agent would act as whichever of the two wrote last, which need not be the one the move
//! reaches first in the order it is given the conversations ([`plan`]): at a conversation's first
//! command, the one under the conversation the command carries, then the one under the latest, so
//! that the agent acts as the principal a build from before the key had it act as in the
//! conversation it runs in. Of several retired principals bound to one subject, the move reaches
//! first the one the agent acts as there, the one that wrote last. A principal that is not retired
//! and stays is never left silently: the command that moves says so, naming it and the one that
//! keeps it out ([`LeftBehind`]; the back-out says its own sentence, `undo::LeftUnderKey`). A
//! retired one that stays is not said: it writes nothing, and its agent acts as the one that holds
//! the place.

use crate::model::{AgentRole, PrincipalView};
use crate::ops;
use crate::project_graph::ProjectTransaction;
use crate::subject;
use ankurah::EntityId;
use anyhow::Result;
use std::collections::HashMap;

/// A principal that is not retired that a move leaves bound where it is, with the principal that
/// keeps it out of where the rules forbid binding it, so that the command says so and none is left
/// silently. `plan` gives one of each such principal, whichever way the move runs. Displayed, it
/// is what the move to a session's key says of one it leaves under its conversation's id; of one
/// the back-out leaves under the key, the back-out says its own sentence (`undo::LeftUnderKey`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeftBehind {
    /// The project it is a principal of, by name.
    pub project: String,
    /// Its name.
    pub principal: String,
    /// The subject it stays bound to.
    pub subject: String,
    /// The name of the principal that keeps it out: the one that holds its agent's place where it
    /// would move, or the one that leads the session it would move to, as `why` says.
    pub kept_out_by: String,
    pub why: Why,
}

/// Why a principal stays, and the word a command's JSON gives for it (`agent_taken`,
/// `second_lead`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, strum::Display)]
#[strum(serialize_all = "snake_case")]
pub enum Why {
    /// Another principal that is not retired is bound to the same agent where it would move: the
    /// agent acts as that one there.
    AgentTaken,
    /// It holds lead, and another principal that is not retired leads the session it would move
    /// to, which has one lead: its agent does not act as it there.
    SecondLead,
}

impl std::fmt::Display for LeftBehind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let LeftBehind { project, principal, subject, kept_out_by, why } = self;
        match why {
            Why::AgentTaken => write!(
                f,
                "in project {project}, @{principal} stays bound to {subject}, since @{kept_out_by} is bound to the same agent under its session's key and is not retired: the agent acts as @{kept_out_by}"
            ),
            Why::SecondLead => write!(
                f,
                "in project {project}, @{principal} stays bound to {subject}, since it holds lead and its session has a lead already, @{kept_out_by}, and a session has one lead: its agent does not act as @{principal} under the session's key"
            ),
        }
    }
}

/// What a move does in one project: the principals it binds to new subjects, and those that are
/// not retired that it leaves.
#[derive(Debug, Default)]
pub(super) struct Plan {
    pub moves: Vec<(PrincipalView, String)>,
    pub left: Vec<LeftBehind>,
}

/// The move of the principals of the project named `project`, `principals`, bound to agents of a
/// session under the ids `from`, taken in that order, to the same agents under the id `to`, and of
/// those bound to the agent `agent` alone where one is given. The move to a session's key runs it
/// from the ids of the session's conversations to the key, and the back-out from the key to the id
/// of the session's latest conversation. First each that is not retired moves to its agent's place
/// under `to`, unless another that is not retired holds that place, or, holding lead, unless
/// another that is not retired leads the session `to` names, either as bound now or as the move
/// binds it ([`kept_out`]); one so kept out stays where it is, and is given as left. Then each
/// retired one moves there where no principal is bound, as bound now or as the move binds it. So of
/// an agent's retired principals, where none that is not retired moves, the one under the first id
/// of `from` that holds one moves, and of several bound to one subject the one the agent acts as
/// there (`subject::wrote_last_first`).
pub(super) fn plan(
    principals: &[PrincipalView],
    from: &[String],
    to: &str,
    agent: Option<&str>,
    project: &str,
) -> Result<Plan> {
    // Each principal's subject, as the moves planned so far leave it.
    let mut bound: HashMap<EntityId, String> =
        principals.iter().filter_map(|p| Some((p.id(), p.subject().ok().flatten()?))).collect();
    let mut plan = Plan::default();
    for retired in [false, true] {
        for id in from {
            let mut movers: Vec<&PrincipalView> = subject::of_session(principals, id)
                .into_iter()
                .filter(|p| p.active().unwrap_or(false) != retired)
                .collect();
            if retired {
                movers = subject::wrote_last_first(movers)?;
            } else {
                movers.sort_by_key(|p| (p.handle().ok(), p.id()));
            }
            for p in movers {
                let Some(was) = bound.get(&p.id()).cloned() else { continue };
                if agent.is_some_and(|agent| subject::agent_of(&was) != Some(agent)) {
                    continue;
                }
                let Some(place) = subject::same_agent_under(&was, to)? else { continue };
                if retired {
                    // Beside one that is not retired it would take no place. Beside a retired one,
                    // under the key, its agent would act as whichever of the two wrote last, which
                    // need not be the one `from`'s order reaches first; under a conversation, a
                    // build from before the key refuses every command of an agent two retired
                    // principals are bound to. So it stays, unsaid.
                    if principals.iter().any(|q| q.id() != p.id() && bound.get(&q.id()) == Some(&place)) {
                        continue;
                    }
                } else if let Some((kept_out_by, why)) = kept_out(principals, &bound, p, &place) {
                    let (principal, kept_out_by) = (p.handle()?, kept_out_by.handle()?);
                    plan.left.push(LeftBehind {
                        project: project.to_string(),
                        principal,
                        subject: was,
                        kept_out_by,
                        why,
                    });
                    continue;
                }
                bound.insert(p.id(), place.clone());
                plan.moves.push((p.clone(), place));
            }
        }
    }
    Ok(plan)
}

/// What keeps `p`, a principal that is not retired, out of the place `place`, each principal of
/// `principals` bound as `bound` holds it: another that is not retired bound there, or, `p`
/// holding lead, another that is not retired leading the session `place` is of.
fn kept_out<'a>(
    principals: &'a [PrincipalView],
    bound: &HashMap<EntityId, String>,
    p: &PrincipalView,
    place: &str,
) -> Option<(&'a PrincipalView, Why)> {
    let holds_place = |q: &&PrincipalView| {
        q.id() != p.id() && q.active().unwrap_or(false) && bound.get(&q.id()).is_some_and(|s| s == place)
    };
    if let Some(holder) = principals.iter().find(holds_place) {
        return Some((holder, Why::AgentTaken));
    }
    if !ops::holds(p, AgentRole::Lead) {
        return None;
    }
    let as_bound = principals.iter().filter_map(|q| Some((q, bound.get(&q.id())?.clone())));
    ops::lead_of_session(as_bound, place, &[p.id()]).map(|lead| (lead, Why::SecondLead))
}

/// Binds each principal of `moves` to its new subject, in `trx`.
pub(super) fn rebind(trx: &ProjectTransaction, moves: &[(PrincipalView, String)]) -> Result<()> {
    for (p, to) in moves {
        trx.edit(p)?.subject()?.set(&Some(to.clone()))?;
    }
    Ok(())
}
