//! The move of a session's principals to its key: which principals bound under a conversation's id
//! move, and which stay, by the rules that bind a principal to an agent. Only a principal that is
//! not retired moves, and only to a place no other one that is not retired holds, since an agent
//! acts as the one principal bound to it (`subject::principal_among`); and one that holds lead moves
//! only where no other one leads the session, since a session has one lead
//! (`ops::lead_of_session`). A principal that stays is never left silently: the command that moves
//! says so, naming it and the one that holds its place ([`LeftBehind`]).

use crate::model::{AgentRole, PrincipalView};
use crate::ops;
use crate::project_graph::ProjectTransaction;
use crate::subject;
use ankurah::EntityId;
use anyhow::Result;
use std::collections::HashMap;

/// A principal that stays bound under its conversation's id, which the move to its session's key
/// would have bound where the rules forbid it, with the principal that holds the place.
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
/// one is given: each that is not retired moves to the same agent under the key, unless another
/// that is not retired holds that place, or, holding lead, unless another that is not retired leads
/// the session, either as bound now or as the move binds it; those it leaves behind. A retired
/// principal stays where it is, holding nothing.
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
    let active = |p: &PrincipalView| p.active().unwrap_or(false);
    let mut plan = Plan::default();
    for conversation in from {
        let mut movers: Vec<&PrincipalView> =
            subject::of_session(principals, conversation).into_iter().filter(|p| active(p)).collect();
        movers.sort_by_key(|p| (p.handle().ok(), p.id()));
        for p in movers {
            let Some(was) = bound.get(&p.id()).cloned() else { continue };
            if agent.is_some_and(|agent| subject::agent_of(&was) != Some(agent)) {
                continue;
            }
            let Some(to) = subject::under_key(&was, key)? else { continue };
            let holder = principals.iter().find(|q| q.id() != p.id() && active(q) && bound.get(&q.id()) == Some(&to));
            let lead = match ops::holds(p, AgentRole::Lead) {
                true => {
                    let as_bound = principals.iter().filter_map(|q| Some((q, bound.get(&q.id())?.clone())));
                    ops::lead_of_session(as_bound, &to, &[p.id()])
                }
                false => None,
            };
            let why = match (holder, lead) {
                (Some(holder), _) => Some((holder, Why::AgentTaken)),
                (None, Some(lead)) => Some((lead, Why::SecondLead)),
                (None, None) => None,
            };
            match why {
                Some((held_by, why)) => plan.left.push(LeftBehind {
                    project: project.to_string(),
                    principal: p.handle()?,
                    subject: was,
                    held_by: held_by.handle()?,
                    why,
                }),
                None => {
                    bound.insert(p.id(), to.clone());
                    plan.moves.push((p.clone(), to));
                }
            }
        }
    }
    Ok(plan)
}

/// Binds each principal of `moves` to its new subject, in `trx`.
pub(super) fn rebind(trx: &ProjectTransaction, moves: &[(PrincipalView, String)]) -> Result<()> {
    for (p, to) in moves {
        trx.edit(p)?.subject()?.set(&Some(to.clone()))?;
    }
    Ok(())
}
