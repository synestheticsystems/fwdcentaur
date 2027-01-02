//! Whoever runs a command on memories, and whom memories are attached to for them. What is attached
//! to an agent is attached to any principal bound to it, in any project, and what is attached to its
//! session to any principal of an agent of that session. Which principals those are is read here alone.

use crate::model::{PrincipalKind, PrincipalView};
use crate::project_graph::ProjectGraph;
use crate::subject::{self, Agent};
use crate::working_set::{Holder, Known};
use ankurah::EntityId;
use anyhow::{anyhow, bail, Result};
use std::collections::BTreeSet;

/// Whom a reader's memories are attached to: an agent, by every principal bound to it, with the
/// session it is of; or, for a command that carries no agent, the one principal it acts as, a
/// person's or an agent's.
#[derive(Debug, Clone)]
pub struct Attachees {
    principals: BTreeSet<EntityId>,
    /// None for a principal bound to no agent of a session.
    session: Option<AttachedSession>,
}

#[derive(Debug, Clone)]
struct AttachedSession {
    /// Those of its own thread and of its subagents, in every project, retired ones among them: a
    /// subagent's principal retires as its job ends, and what it learned stays.
    principals: BTreeSet<EntityId>,
    /// Those of them that are the reader's agent's: the reader's own, and, where it is read for as one
    /// principal alone, that agent's in other projects.
    of_agent: BTreeSet<EntityId>,
    /// Whether the reader is the session's own thread, and not a subagent of it.
    own_thread: bool,
}

impl Attachees {
    /// Those of `holder`, among the principals of every project of `graph`'s node.
    pub async fn read(graph: &ProjectGraph, holder: Holder<'_>) -> Result<Attachees> {
        Attachees::of(&Known::read(graph).await?, holder)
    }

    /// Those of `holder`, among the principals `known` holds. An agent no principal is bound to has none of
    /// its own, which is no error, so a read of its own is of nobody's.
    pub fn of(known: &Known, holder: Holder<'_>) -> Result<Attachees> {
        let among = |select: &dyn Fn(&[PrincipalView]) -> Vec<&PrincipalView>| -> BTreeSet<EntityId> {
            known.projects.iter().flat_map(|(_, principals)| select(principals)).map(|p| p.id()).collect()
        };
        let (principals, subject) = match holder {
            Holder::Agent(agent) => (among(&|p| subject::bound_to(p, agent)), Some(agent.to_string())),
            Holder::Principal(id) => {
                let mut everyone = known.projects.iter().flat_map(|(_, principals)| principals);
                let principal = everyone
                    .find(|p| p.id() == id)
                    .ok_or_else(|| anyhow!("{} is no principal of a project the node holds", id.to_base64()))?;
                (BTreeSet::from([id]), principal.subject()?)
            }
        };
        let session = subject.as_deref().and_then(Agent::read).map(|agent| {
            let is_the_agents = |p: &PrincipalView| {
                p.subject().ok().flatten().as_deref().and_then(Agent::read).is_some_and(|its| its.is_same(&agent))
            };
            AttachedSession {
                principals: among(&|p| agent.session().principals(p)),
                of_agent: among(&|p| p.iter().filter(|p| is_the_agents(p)).collect()),
                own_thread: agent.is_own_thread(),
            }
        });
        Ok(Attachees { principals, session })
    }

    /// The reader's own principals.
    pub fn principals(&self) -> &BTreeSet<EntityId> {
        &self.principals
    }

    /// The principals of the reader's whole session; none where no session is known for it.
    pub fn session(&self) -> Option<&BTreeSet<EntityId>> {
        self.session.as_ref().map(|s| &s.principals)
    }

    /// The principals of the reader's own agent; its own where no session is known for it.
    pub(super) fn of_agent(&self) -> &BTreeSet<EntityId> {
        self.session.as_ref().map_or(&self.principals, |s| &s.of_agent)
    }

    /// Whether the reader is its session's own thread.
    pub fn is_own_thread(&self) -> bool {
        self.session.as_ref().is_some_and(|s| s.own_thread)
    }
}

/// Whoever runs a command, with whom memories are attached to for it.
#[derive(Debug, Clone)]
pub struct Actor {
    /// The principal the command acts as, to which what it writes is attributed.
    pub(super) me: EntityId,
    kind: PrincipalKind,
    whose: Attachees,
}

impl Actor {
    /// Whoever runs a command that acts as the principal `me` of `graph`'s project, for `holder`,
    /// the agent it carries or that principal.
    pub async fn read(graph: &ProjectGraph, me: EntityId, holder: Holder<'_>) -> Result<Actor> {
        let acting: PrincipalView = graph.get(me).await?;
        let whose = Attachees::read(graph, holder).await?;
        Ok(Actor { me, kind: acting.kind()?, whose })
    }

    /// Whom memories are attached to for the actor.
    pub fn whose(&self) -> &Attachees {
        &self.whose
    }

    /// The actor's own principals.
    pub fn principals(&self) -> &BTreeSet<EntityId> {
        self.whose.principals()
    }

    /// The principals of the actor's whole session; none where no session is known for it.
    pub fn session(&self) -> Option<&BTreeSet<EntityId>> {
        self.whose.session()
    }

    /// The principals of the actor's session, or its own where no session is known for it.
    pub(super) fn session_or_self(&self) -> &BTreeSet<EntityId> {
        self.session().unwrap_or(self.principals())
    }

    /// Whom the actor takes a memory off: the whole session for its own thread, so that it can let
    /// go what a finished subagent left; itself for a subagent.
    pub(super) fn lets_go_for(&self) -> &BTreeSet<EntityId> {
        if self.whose.is_own_thread() {
            self.session_or_self()
        } else {
            self.principals()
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
