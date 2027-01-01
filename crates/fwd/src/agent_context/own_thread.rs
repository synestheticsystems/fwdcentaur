//! The own thread of the session `fwd context --session` names, whose working set the command reads,
//! whoever runs it.

use anyhow::{bail, Result};
use fwd_core::subject::{Agent, NamedSession, Session, SessionFound};
use fwd_core::working_set::Known;
use std::collections::BTreeSet;

/// A session's own thread, by the principals of every project that are bound to it.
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
    /// view of the session finds it. Refused for a key that several sessions have, and for an own
    /// thread that principals at work are bound to by both spellings its subject can have, since the
    /// command reads for one agent.
    pub(super) fn find(named: &NamedSession, known: &Known) -> Result<OwnThread> {
        let session = match &named.found {
            SessionFound::One(session) => session,
            SessionFound::NoOne => return Ok(OwnThread::NeverBound),
            SessionFound::Several(sessions) => {
                let each: Vec<String> = sessions.iter().map(Session::to_string).collect();
                bail!("`{}` is the key of several sessions, {}: name one by its full id", named.name, each.join(", "))
            }
        };
        let (mut spelled, mut any_retired) = (BTreeSet::new(), false);
        for principal in known.projects.iter().flat_map(|(_, principals)| session.principals(principals)) {
            let agent = principal.subject()?.as_deref().and_then(Agent::read);
            if let Some(own_thread) = agent.filter(Agent::is_own_thread) {
                if principal.active()? {
                    spelled.insert(own_thread.to_string());
                } else {
                    any_retired = true;
                }
            }
        }
        match &Vec::from_iter(spelled)[..] {
            [] if any_retired => Ok(OwnThread::AllRetired),
            [] => Ok(OwnThread::NeverBound),
            [subject] => Ok(OwnThread::AtWork(subject.clone())),
            several => bail!(
                "the own thread of the session {} is bound under two spellings, {}, and this command reads for one agent",
                named.name,
                several.join(" and ")
            ),
        }
    }
}
