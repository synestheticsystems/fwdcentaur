//! The own thread of the session `fwd context --session` names, whose working set the command reads,
//! whoever runs it.

use anyhow::{bail, Result};
use fwd_core::subject::{Agent, NamedSession, Session, SessionFound};
use fwd_core::working_set::Known;
use std::collections::BTreeSet;

/// The subject of the own thread of the session `named` names, found among `known`'s principals as
/// the person's view of the session finds it: none where no principal at work is bound to it. Refused
/// for a key that several sessions have, and for an own thread that principals at work are bound to
/// by both spellings its subject can have, since the command reads for one agent.
pub(super) fn subject_at_work(named: &NamedSession, known: &Known) -> Result<Option<String>> {
    let session = match &named.found {
        SessionFound::One(session) => session,
        SessionFound::NoOne => return Ok(None),
        SessionFound::Several(sessions) => {
            let each: Vec<String> = sessions.iter().map(Session::to_string).collect();
            bail!("`{}` is the key of several sessions, {}: name one by its full id", named.name, each.join(", "))
        }
    };
    let mut spelled = BTreeSet::new();
    for principal in known.projects.iter().flat_map(|(_, principals)| session.principals(principals)) {
        let agent = principal.subject()?.as_deref().and_then(Agent::read);
        if let Some(own_thread) = agent.filter(Agent::is_own_thread) {
            if principal.active()? {
                spelled.insert(own_thread.to_string());
            }
        }
    }
    match &Vec::from_iter(spelled)[..] {
        [] => Ok(None),
        [subject] => Ok(Some(subject.clone())),
        several => bail!(
            "the own thread of the session {} is bound under two spellings, {}, and this command reads for one agent",
            named.name,
            several.join(" and ")
        ),
    }
}
