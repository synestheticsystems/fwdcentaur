//! The move of a session's principals to its key: which principals bound under a conversation's id
//! move, and which stay, so that an agent acts under the key as a build from before the key had it
//! act in a conversation of its session, retired or not, by the rules that bind a principal to an
//! agent. An agent acts as the one principal bound to it, or, where several are, the one that is
//! not retired, and where every one is retired the one that wrote last
//! (`subject::principal_among`). So a retired principal holds no place against one that is not: a
//! session's own thread can have a retired principal under each earlier conversation beside one
//! that is not, its lead succeeded after each rewind. The principals that are not retired move
//! first, each only to a place no other that is not retired holds, and one that holds lead only
//! where no other leads the session, since a session has one lead (`ops::lead_of_session`). Then a
//! retired one moves only to a place no principal holds. Beside one that is not retired it would
//! take no place. Beside a retired one, its agent would act as whichever of the two wrote last,
//! which need not be the one the move reaches first in the order it is given the conversations
//! ([`plan`]): at a conversation's first command, the one under the conversation the command
//! carries, then the one under the latest, so that the agent acts as the principal a build from
//! before the key had it act as in the conversation it runs in. A principal that is not retired and
//! stays is never left silently: the command that moves says so, naming it and the one that holds
//! its place ([`LeftBehind`]). A retired one that stays is not said: it writes nothing, and its
//! agent acts as the one that holds the place.

use crate::model::{AgentRole, PrincipalView};
use crate::ops;
use crate::project_graph::ProjectTransaction;
use crate::subject;
use ankurah::EntityId;
use anyhow::Result;
use std::collections::HashMap;

/// A principal that is not retired and stays bound under its conversation's id, which the move to
/// its session's key would have bound where the rules forbid it, with the principal that holds the
/// place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeftBehind {
    /// The project it is a principal of, by name.
    pub project: String,
    /// Its name.
    pub principal: String,
    /// The subject it stays bound to.
    pub subject: String,
    /// The name of the principal that holds the place.
    pub held_by: String,
    pub why: Why,
}

/// Why a principal stays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// Another principal that is not retired is bound to the same agent under the key: the agent
    /// acts as that one.
    AgentTaken,
    /// It holds lead, and another principal that is not retired leads the session: its agent acts
    /// as no principal of the project.
    SecondLead,
}

impl std::fmt::Display for LeftBehind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let LeftBehind { project, principal, subject, held_by, why } = self;
        match why {
            Why::AgentTaken => write!(
                f,
                "in project {project}, @{principal} stays bound to {subject}, since @{held_by} is bound to the same agent under its session's key and is not retired: the agent acts as @{held_by} from now on"
            ),
            Why::SecondLead => write!(
                f,
                "in project {project}, @{principal} stays bound to {subject}, since it holds lead and its session has a lead already, @{held_by}, and a session has one lead: its agent acts as no principal of the project from now on"
            ),
        }
    }
}

/// What a move does in one project: the principals it binds to new subjects, and those it leaves.
#[derive(Debug, Default)]
pub(super) struct Plan {
    pub moves: Vec<(PrincipalView, String)>,
    pub left: Vec<LeftBehind>,
}

/// The move to the key `key` of the principals of the project named `project`, `principals`, bound
/// under the ids of the conversations `from`, in that order, and to the agent `agent` alone where
/// one is given: first each that is not retired moves to the same agent under the key, unless
/// another that is not retired holds that place, or, holding lead, unless another that is not
/// retired leads the session, either as bound now or as the move binds it ([`kept_out`]), those it
/// leaves behind; then each retired one moves there where no principal is bound, as bound now or as
/// the move binds it, so that of an agent's retired principals, where none that is not retired
/// moves, the one under the first conversation in `from`'s order that holds one moves.
pub(super) fn plan(
    principals: &[PrincipalView],
    from: &[String],
    key: &str,
    agent: Option<&str>,
    project: &str,
) -> Result<Plan> {
    // Each principal's subject, as the moves planned so far leave it.
    let mut bound: HashMap<EntityId, String> =
        principals.iter().filter_map(|p| Some((p.id(), p.subject().ok().flatten()?))).collect();
    let mut plan = Plan::default();
    for retired in [false, true] {
        for conversation in from {
            let mut movers: Vec<&PrincipalView> = subject::of_session(principals, conversation)
                .into_iter()
                .filter(|p| p.active().unwrap_or(false) != retired)
                .collect();
            movers.sort_by_key(|p| (p.handle().ok(), p.id()));
            for p in movers {
                let Some(was) = bound.get(&p.id()).cloned() else { continue };
                if agent.is_some_and(|agent| subject::agent_of(&was) != Some(agent)) {
                    continue;
                }
                let Some(to) = subject::under_key(&was, key)? else { continue };
                if retired {
                    // Beside one that is not retired it would take no place, and beside a retired one
                    // its agent would act as whichever of the two wrote last, which need not be the
                    // one `from`'s order reaches first, so it stays, unsaid.
                    if principals.iter().any(|q| q.id() != p.id() && bound.get(&q.id()) == Some(&to)) {
                        continue;
                    }
                } else if let Some((held_by, why)) = kept_out(principals, &bound, p, &to) {
                    let (principal, held_by) = (p.handle()?, held_by.handle()?);
                    plan.left.push(LeftBehind { project: project.to_string(), principal, subject: was, held_by, why });
                    continue;
                }
                bound.insert(p.id(), to.clone());
                plan.moves.push((p.clone(), to));
            }
        }
    }
    Ok(plan)
}

/// What keeps `p`, a principal that is not retired, out of the place `to` under the key, each
/// principal of `principals` bound as `bound` holds it: another that is not retired bound there,
/// or, `p` holding lead, another that is not retired leading the session.
fn kept_out<'a>(
    principals: &'a [PrincipalView],
    bound: &HashMap<EntityId, String>,
    p: &PrincipalView,
    to: &str,
) -> Option<(&'a PrincipalView, Why)> {
    let holds_place = |q: &&PrincipalView| {
        q.id() != p.id() && q.active().unwrap_or(false) && bound.get(&q.id()).is_some_and(|s| s == to)
    };
    if let Some(holder) = principals.iter().find(holds_place) {
        return Some((holder, Why::AgentTaken));
    }
    if !ops::holds(p, AgentRole::Lead) {
        return None;
    }
    let as_bound = principals.iter().filter_map(|q| Some((q, bound.get(&q.id())?.clone())));
    ops::lead_of_session(as_bound, to, &[p.id()]).map(|lead| (lead, Why::SecondLead))
}

/// Binds each principal of `moves` to its new subject, in `trx`.
pub(super) fn rebind(trx: &ProjectTransaction, moves: &[(PrincipalView, String)]) -> Result<()> {
    for (p, to) in moves {
        trx.edit(p)?.subject()?.set(&Some(to.clone()))?;
    }
    Ok(())
}
