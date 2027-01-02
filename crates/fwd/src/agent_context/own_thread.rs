//! The own thread of the session `fwd context --session` names, whose working set the command reads,
//! whoever runs it.

use anyhow::{bail, Result};
use fwd_core::ops::and_list;
use fwd_core::project_graph::ProjectGraph;
use fwd_core::rules::short_id;
use fwd_core::subject::{Agent, NamedSession, Session, SessionFound, SessionName};
use fwd_core::working_set::Known;
use std::collections::BTreeMap;

/// The own thread of a session that a command names.
#[derive(Debug, Clone)]
pub(super) struct NamedOwnThread {
    /// The session, by the name that names it again whichever of its ids it was named by
    /// (`NamedSession::name`).
    pub(super) session: SessionName,
    pub(super) own_thread: OwnThread,
}

impl NamedOwnThread {
    /// The own thread of the session `name` names, found in every project `graph` reaches, and refused as
    /// [`OwnThread::find`] refuses it.
    pub(super) async fn find(graph: &ProjectGraph, name: &SessionName) -> Result<NamedOwnThread> {
        let known = Known::read(graph).await?;
        let named = name.find(graph, &known).await?;
        Ok(NamedOwnThread { own_thread: OwnThread::find(&named, &known)?, session: named.name })
    }
}

/// A session's own thread, by the principals of every project that are bound to it.
#[derive(Debug, Clone)]
pub(super) enum OwnThread {
    /// Principals at work are bound to it, by this subject.
    AtWork(String),
    /// Principals are bound to it, and every one has retired.
    AllRetired,
    /// No principal was ever bound to it.
    NeverBound,
}

impl OwnThread {
    /// The own thread of the session `named` names, found among `known`'s principals as the person's
    /// view of the session finds it. Refused for a key that several sessions have, since the command
    /// reads for one agent; and for an own thread that principals at work are bound to by both the
    /// spellings its subject can have, which are one agent's (`Agent::is_same`), since the command
    /// reads the principals of one subject: each is named by its id, which retires it.
    fn find(named: &NamedSession, known: &Known) -> Result<OwnThread> {
        let session = match &named.found {
            SessionFound::One(session) => session,
            SessionFound::NoOne => return Ok(OwnThread::NeverBound),
            SessionFound::Several(sessions) => {
                let each: Vec<String> = sessions.iter().map(Session::to_string).collect();
                bail!("`{}` is the key of several sessions, {}: name one by its full id", named.name, each.join(", "))
            }
        };
        let (mut at_work, mut any_retired) = (BTreeMap::<String, Vec<_>>::new(), false);
        for (project, principals) in &known.projects {
            for principal in session.principals(principals) {
                let agent = principal.subject()?.as_deref().and_then(Agent::read);
                let Some(own_thread) = agent.filter(Agent::is_own_thread) else { continue };
                if !principal.active()? {
                    any_retired = true;
                    continue;
                }
                at_work.entry(own_thread.to_string()).or_default().push((project, principal));
            }
        }
        if at_work.len() > 1 {
            let mut spelled = Vec::new();
            for (subject, bound) in &at_work {
                let each = bound.iter().map(|(project, principal)| {
                    Ok(format!("{} (@{} in {})", short_id(&principal.id()), principal.handle()?, project.name))
                });
                spelled.push(format!("{subject} to {}", and_list(&each.collect::<Result<Vec<_>>>()?)));
            }
            bail!(
                "the own thread of the session {} is bound under two spellings, {}. Both name one agent, and this command reads the principals of one spelling: retire each principal of the spelling the agent does not run as, with `fwd principal retire <its id>` in its project",
                named.name,
                spelled.join(", and ")
            );
        }
        Ok(match at_work.into_keys().next() {
            Some(subject) => OwnThread::AtWork(subject),
            None if any_retired => OwnThread::AllRetired,
            None => OwnThread::NeverBound,
        })
    }
}
