//! Who searches, and what is active for them, which every search leans on and is lifted by.
//!
//! What is active is read by the one reader of it (`fwd_core::working_set::active`), so that a search leans on the
//! same work as the person's view of the session shows. The crate takes each id as its base64 text.

use crate::App;
use anyhow::Result;
use fwd_core::subject::{self, Session};
use fwd_core::working_set::active::{self, ActiveFor, ActiveKind, ActiveWork, HowActive};
use fwd_search::search::searcher::{self, ActiveThing, ComesBy, Searcher};
use fwd_search::SearchedKind;
use std::collections::BTreeSet;

/// Whoever searches, as the crate's [`Searcher`] borrows it ([`WhoSearches::with_searcher`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct WhoSearches {
    /// The record of the project the command runs in.
    project: String,
    /// The scope the command works in, else those its session's active tasks are worked in.
    scopes: Vec<String>,
    /// None where neither a principal nor the session of a command without a stamp is known of whoever searches. That is
    /// another thing than work that holds nothing.
    work: Option<Work>,
}

/// What is active for whoever searches.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Work {
    /// The name of the searcher itself, and none where which agent of the session it is is not known.
    name: Option<String>,
    /// Whether it is outside every session, as a person is.
    alone: bool,
    active: Vec<Active>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Active {
    record: String,
    kind: SearchedKind,
    how: HowActive,
}

/// Reads who searches by `app`'s command. What may be active and could not be read is told beside the answer, which
/// stays as it is: the search then leans on less than the session holds.
///
/// A scope that has ended stands in as any other, since the task is at work there, and no state of a record moves
/// anything in a search.
pub(super) async fn who_searches(app: &App) -> Result<WhoSearches> {
    let graph = app.graph();
    let (agent, session) = (agent_who_searches(app).await?, app.unstamped_session());
    let (work, name) = match whom(app, agent.as_ref(), session.as_ref()) {
        Some((whose, name)) => {
            let work = active::read(graph, whose).await?;
            // A command says which session it runs in, so that is known also where no agent of it is bound anywhere.
            let in_a_session = matches!(whose, ActiveFor::Session(_));
            (work.or_else(|| in_a_session.then(ActiveWork::default)), name)
        }
        None => (None, None),
    };
    let mut unreadable = work.as_ref().map(|work| work.unreadable.clone()).unwrap_or_default();
    let scopes = match (app.scope, &work) {
        (Some(scope), _) => vec![scope],
        (None, Some(work)) => {
            let worked_in = active::scopes_worked_in(graph, work).await?;
            unreadable.extend(worked_in.unreadable);
            worked_in.scopes
        }
        (None, None) => Vec::new(),
    };
    if let Some(note) = may_lean_on_less(&unreadable) {
        app.note(note);
    }
    Ok(WhoSearches {
        project: graph.record().to_base64(),
        scopes: scopes.iter().map(|scope| scope.to_base64()).collect(),
        work: work.map(|work| Work { name: name.map(str::to_owned), alone: work.alone, active: each_active(work) }),
    })
}

/// An agent as a search goes by it.
struct AgentWhoSearches {
    subject: String,
    /// The name of the principal bound to it in the project, a retired one's too, and none where none is.
    name: Option<String>,
}

/// The agent that searches: the one the command carries, or the Codex thread in whose shell it was typed where the
/// person only stands in, since no principal at work is bound to the thread in the project. It is that thread's search
/// all the same, as it is when the thread calls the tool.
async fn agent_who_searches(app: &App) -> Result<Option<AgentWhoSearches>> {
    if let Some(subject) = app.subject.clone() {
        return Ok(Some(AgentWhoSearches { subject, name: app.acting.map(|_| app.me_handle.clone()) }));
    }
    let Some(thread) = app.codex_thread.as_ref().filter(|_| app.person_stands_in) else { return Ok(None) };
    let subject = thread.to_string();
    let bound = subject::principal_of(app.graph(), &subject).await?;
    Ok(Some(AgentWhoSearches { subject, name: bound.map(|principal| principal.handle()).transpose()? }))
}

/// Whom what is active is read for, and the name of the searcher where it is known, `agent` being the one that searches
/// ([`agent_who_searches`]) and `session` the one that a command without an agent's stamp runs in. None for a command of
/// which neither an agent, a principal nor a session is known.
///
/// What the person has in hand would bias the search of an agent of theirs. So a command that acts as no one is never
/// taken for its `me`, which is the person then, or nobody at all. And where the person only stands in for a caller
/// that nothing names, an agent or a session that is known comes before them, since an agent of it may be the one that
/// asks.
fn whom<'a>(
    app: &'a App,
    agent: Option<&'a AgentWhoSearches>,
    session: Option<&'a Session>,
) -> Option<(ActiveFor<'a>, Option<&'a str>)> {
    let named = app.acting.filter(|_| !(app.person_stands_in && (agent.is_some() || session.is_some())));
    match (agent, named) {
        (Some(agent), _) => Some((ActiveFor::Agent(&agent.subject), agent.name.as_deref())),
        (None, Some(principal)) => Some((ActiveFor::Principal(principal), Some(&app.me_handle))),
        (None, None) => session.map(|session| (ActiveFor::Session(session), None)),
    }
}

/// What is said where something that may be active could not be read. No id is in it: whoever searches can do nothing
/// with one here.
fn may_lean_on_less(unreadable: &BTreeSet<ankurah::EntityId>) -> Option<String> {
    let things = match unreadable.len() {
        0 => return None,
        1 => "1 thing".to_owned(),
        more => format!("{more} things"),
    };
    Some(format!(
        "NOTE: {things} that may be active for you could not be read, so this search may lean on less than you hold"
    ))
}

fn each_active(work: ActiveWork) -> Vec<Active> {
    let active = |record: active::ActiveRecord| Active {
        record: record.id.to_base64(),
        kind: match record.kind {
            ActiveKind::Task => SearchedKind::Task,
            ActiveKind::Question => SearchedKind::Question,
            ActiveKind::Intention => SearchedKind::Intention,
            ActiveKind::Decision => SearchedKind::Decision,
        },
        how: record.how,
    };
    work.records.into_iter().map(active).collect()
}

impl WhoSearches {
    /// Gives `work` the searcher as the crate takes it, which borrows from this.
    pub(super) fn with_searcher<T>(&self, work: impl FnOnce(&Searcher<'_>) -> T) -> T {
        let scopes: Vec<&str> = self.scopes.iter().map(String::as_str).collect();
        let active: Vec<ActiveThing<'_>> =
            self.work.iter().flat_map(|work| &work.active).map(Active::as_the_crate_has_it).collect();
        let session = self.work.as_ref().map(|work| searcher::Session {
            searcher: work.name.as_deref(),
            alone: work.alone,
            active: &active,
        });
        work(&Searcher { project: &self.project, scopes: &scopes, session })
    }
}

impl Active {
    fn as_the_crate_has_it(&self) -> ActiveThing<'_> {
        let comes_by = match &self.how {
            HowActive::HeldByCaller => ComesBy::Searcher,
            HowActive::HeldByAgent { handle } => ComesBy::Agent(handle),
            HowActive::WaitsOnThePerson => ComesBy::WaitsOnThePerson,
        };
        ActiveThing { record: &self.record, kind: self.kind, comes_by }
    }
}

#[cfg(test)]
mod tests;
