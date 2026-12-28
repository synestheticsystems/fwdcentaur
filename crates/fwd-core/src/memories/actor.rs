//! Whoever runs a command on memories. What is attached to an agent is attached to any principal
//! bound to it, in any project, and what is attached to its session to any principal of an agent of
//! that session. Which principals those are is read here alone.

use crate::model::{PrincipalKind, PrincipalView};
use crate::project_graph::ProjectGraph;
use crate::subject;
use crate::working_set::{Holder, Known};
use ankurah::EntityId;
use anyhow::{bail, Result};
use std::collections::BTreeSet;

/// An agent, by every principal bound to it, with the session it is of; or, for a command that
/// carries no agent, the one principal it acts as, a person's or an agent's.
#[derive(Debug, Clone)]
pub struct Actor {
    /// The principal the command acts as, to which what it writes is attributed.
    pub(super) me: EntityId,
    kind: PrincipalKind,
    principals: BTreeSet<EntityId>,
    /// None for a principal bound to no agent of a session.
    session: Option<ActorsSession>,
}

#[derive(Debug, Clone)]
struct ActorsSession {
    /// Those of its own thread and of its subagents, in every project, retired ones among them: a
    /// subagent's principal retires as its job ends, and what it learned stays.
    principals: BTreeSet<EntityId>,
    /// Whether the actor is the session's own thread, and not a subagent of it.
    own_thread: bool,
}

impl Actor {
    /// Whoever runs a command that acts as the principal `me` of `graph`'s project, for `holder`,
    /// the agent it carries or that principal.
    pub async fn read(graph: &ProjectGraph, me: EntityId, holder: Holder<'_>) -> Result<Actor> {
        let acting: PrincipalView = graph.get(me).await?;
        let known = Known::read(graph).await?;
        let among = |select: &dyn Fn(&[PrincipalView]) -> Vec<&PrincipalView>| -> BTreeSet<EntityId> {
            known.projects.iter().flat_map(|(_, principals)| select(principals)).map(|p| p.id()).collect()
        };
        let (principals, subject) = match holder {
            Holder::Agent(agent) => (among(&|p| subject::bound_to(p, agent)), Some(agent.to_string())),
            Holder::Principal(id) => (BTreeSet::from([id]), acting.subject()?),
        };
        let session = subject.filter(|s| subject::session_of(s).is_some()).map(|agent| ActorsSession {
            principals: among(&|p| subject::of_same_session(p, &agent)),
            own_thread: subject::is_main_thread(&agent),
        });
        Ok(Actor { me, kind: acting.kind()?, principals, session })
    }

    /// The actor's own principals.
    pub fn principals(&self) -> &BTreeSet<EntityId> {
        &self.principals
    }

    /// The principals of the actor's whole session; none where no session is known for it.
    pub fn session(&self) -> Option<&BTreeSet<EntityId>> {
        self.session.as_ref().map(|s| &s.principals)
    }

    /// The principals of the actor's session, or its own where no session is known for it.
    pub(super) fn session_or_self(&self) -> &BTreeSet<EntityId> {
        self.session().unwrap_or(&self.principals)
    }

    /// Whom the actor takes a memory off: the whole session for its own thread, so that it can let
    /// go what a finished subagent left; itself for a subagent.
    pub(super) fn lets_go_for(&self) -> &BTreeSet<EntityId> {
        match &self.session {
            Some(session) if session.own_thread => &session.principals,
            _ => &self.principals,
        }
    }

    pub(super) fn is_person(&self) -> bool {
        self.kind == PrincipalKind::Human
    }

    /// Refuses a person what an agent alone does, saying `why`.
    pub(super) fn refuse_person(&self, why: &str) -> Result<()> {
        if self.is_person() {
            bail!("refused: {why}");
        }
        Ok(())
    }
}
