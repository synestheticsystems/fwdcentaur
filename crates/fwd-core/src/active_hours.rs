//! The hours of the clock in which a session was at work: those in which one of its agents, its own
//! thread or a subagent, ran an fwd command, a read among them. Each is a record of its own
//! ([`ActiveHour`]), which the first such command of the hour in a project makes, for the session as that
//! command names it. An hour in which the agents worked
//! and ran no fwd command is not among them, since fwd knows of none. The hours from before fwd recorded
//! any are worked out once, from what the agents wrote in them (`past`).

#[cfg(feature = "native")]
pub mod past;

use crate::calendar::hour_of;
use crate::live_read::LiveRead;
use crate::model::ActiveHour;
use crate::project_graph::{ProjectGraph, ProjectGraphError};
use crate::subject::Session;
use std::collections::BTreeSet;

/// Records the hour that `at`, in milliseconds since the epoch, falls in as an active one of `session`,
/// where the project has no record of it under that name yet: what a command of an agent of `session` that runs at `at`
/// does first, before it reads, so that its own answer counts the hour. It asks nothing of who the agent
/// is: one that has no principal yet is at work all the same. Two commands at once may both find no
/// record and each make one, and so may two in a row where the session's key has changed between them.
pub async fn open(graph: &ProjectGraph, session: &Session, at: i64) -> Result<(), ProjectGraphError> {
    let hour = hour_of(at);
    if graph.has_active_hour(session, hour).await? {
        return Ok(());
    }
    let trx = graph.begin();
    trx.create(&ActiveHour { project: graph.project(), session: session.to_string(), hour }).await?;
    trx.commit().await
}

/// The active hours of `session`, in whatever project its agents ran their commands, from the hour that
/// `since`, in milliseconds since the epoch, falls in: each once, by its first millisecond, however many
/// records it has. A reader gives the oldest moment it measures from, so that it reads no hour before.
///
/// `session` is named by its key as it is now (`crate::session_key`). Its hours are those recorded under it
/// and those recorded under the id of each conversation recorded for it: a command that ran before its
/// conversation was recorded for the session opened its hour under the conversation's id, and an hour is
/// never moved.
pub async fn of_session(
    graph: &ProjectGraph,
    session: &Session,
    since: i64,
) -> Result<BTreeSet<i64>, ProjectGraphError> {
    recorded_since(graph, &recorded_under(graph, session).await?, hour_of(since)).await
}

/// What [`of_session`] gives, with what a reader that keeps it current listens to
/// ([`LiveRead::active_hours_of`]).
pub(crate) async fn of_session_followed(
    graph: &ProjectGraph,
    session: &Session,
    since: i64,
) -> Result<(BTreeSet<i64>, LiveRead), ProjectGraphError> {
    let (names, from) = (recorded_under(graph, session).await?, hour_of(since));
    let hours = recorded_since(graph, &names, from).await?;
    Ok((hours, LiveRead::active_hours_of(graph, names, from).await?))
}

/// The hours from `from` on that are recorded under any of `names`, each once.
async fn recorded_since(
    graph: &ProjectGraph,
    names: &BTreeSet<Session>,
    from: i64,
) -> Result<BTreeSet<i64>, ProjectGraphError> {
    graph.active_hours_of_any(names, from).await?.iter().map(|record| Ok(record.hour()?)).collect()
}

/// `session`, named by its key as it is now, and as each conversation recorded for it names it: what an
/// hour of the session's may be recorded under.
async fn recorded_under(graph: &ProjectGraph, session: &Session) -> Result<BTreeSet<Session>, ProjectGraphError> {
    let mut names = BTreeSet::from([session.clone()]);
    for recorded in graph.conversations_of_session(session.key()).await? {
        names.insert(session.issuer().session(&recorded.conversation()?));
    }
    Ok(names)
}
