//! The hours of the clock in which a session was at work: those in which one of its agents, its own
//! thread or a subagent, ran an fwd command, a read among them. Each is a record of its own
//! ([`ActiveHour`]), which the first such command of the hour makes. An hour in which the agents worked
//! and ran no fwd command is not among them, since fwd knows of none.

use crate::calendar::hour_of;
use crate::model::ActiveHour;
use crate::project_graph::{ProjectGraph, ProjectGraphError};
use crate::subject::Session;

/// Records the hour that `at`, in milliseconds since the epoch, falls in as an active one of `session`,
/// where the project has no record of it yet: what a command of an agent of `session` that runs at `at`
/// does first, before it reads, so that its own answer counts the hour. It asks nothing of who the agent
/// is: one that has no principal yet is at work all the same. Two commands at once may both find no
/// record and each make one.
pub async fn open(graph: &ProjectGraph, session: &Session, at: i64) -> Result<(), ProjectGraphError> {
    let hour = hour_of(at);
    if graph.has_active_hour(session, hour).await? {
        return Ok(());
    }
    let trx = graph.begin();
    trx.create(&ActiveHour { project: graph.project(), session: session.to_string(), hour }).await?;
    trx.commit().await
}
