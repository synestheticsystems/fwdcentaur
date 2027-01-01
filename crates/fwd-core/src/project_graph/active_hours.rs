//! The records of the hours in which a session's agents ran commands (`model::ActiveHour`), as
//! `crate::active_hours` reads them: one hour's in a project, which every command of an agent looks for
//! first, and a session's in every project, since its agents act in several and the record names only the
//! one its command ran in. Both name the record's own properties, and the store's engine would load the
//! whole store for that while the node holds no such record, so each first asks whether it holds one, by a
//! read of one record at most, and reads no more where it does not (`held`). A reader that waits for a
//! session's next hour listens for any meanwhile: `LiveRead::active_hours_of` chooses which of the two live
//! queries here it opens, and nothing outside the crate opens either.

use super::selections::{among_texts, equals};
use super::{ProjectGraph, SelectedQuery};
use crate::model::{ActiveHour, ActiveHourView};
use crate::query::{comparing, selecting};
use crate::subject::Session;
use ankurah::ankql::ast::{ComparisonOperator, Parsed, Predicate, Selection};
use ankurah::error::RetrievalError;
use ankurah::Value;
use std::collections::BTreeSet;

impl ProjectGraph {
    /// Whether the node holds an active hour of any session, in any project, which any agent's command may
    /// write the first of: asked of the store until it has said yes (`held`).
    pub(crate) async fn holds_active_hours(&self) -> Result<bool, RetrievalError> {
        self.active_hours_held.ask::<ActiveHour>(&self.ctx).await
    }

    /// Whether the project has `hour`, by its first millisecond, recorded as an active hour of `session`.
    pub(crate) async fn has_active_hour(&self, session: &Session, hour: i64) -> Result<bool, RetrievalError> {
        if !self.holds_active_hours().await? {
            return Ok(false);
        }
        let of_session = equals("session", Value::String(session.to_string()));
        let of_hour = equals("hour", Value::I64(hour));
        let recorded = selecting(Predicate::And(Box::new(of_session), Box::new(of_hour)));
        Ok(!self.fetch::<ActiveHourView>(recorded).await?.is_empty())
    }

    /// The records of an hour of any of `sessions` from `hour`, the first millisecond of one, on, of every
    /// project and in no order: an hour has one in each project an agent ran a command in, and more where
    /// two first commands overlapped.
    pub(crate) async fn active_hours_of_any(
        &self,
        sessions: &BTreeSet<Session>,
        hour: i64,
    ) -> Result<Vec<ActiveHourView>, RetrievalError> {
        if !self.holds_active_hours().await? {
            return Ok(Vec::new());
        }
        self.ctx.fetch::<ActiveHour>(of_any(sessions, hour)).await
    }

    /// A live query on what [`ProjectGraph::active_hours_of_any`] reads. Its first results are read by the
    /// record's properties, so it is opened only where the node holds an hour, as
    /// `LiveRead::active_hours_of` chooses.
    pub(crate) fn query_active_hours_of_any(
        &self,
        sessions: &BTreeSet<Session>,
        hour: i64,
    ) -> Result<SelectedQuery<ActiveHourView>, RetrievalError> {
        SelectedQuery::open::<ActiveHour>(&self.ctx, of_any(sessions, hour))
    }

    /// A live query on every active hour, of every session and project: what a reader waiting for a session's
    /// next hour listens to while the node holds none, as `LiveRead::active_hours_of` chooses. Its first
    /// results are none, but for hours recorded since the node was asked whether it holds one, and it changes
    /// with the first hour recorded.
    pub(crate) fn query_every_active_hour(&self) -> Result<SelectedQuery<ActiveHourView>, RetrievalError> {
        SelectedQuery::open::<ActiveHour>(&self.ctx, selecting(Predicate::True))
    }
}

/// The records of an hour of any of `sessions` from `hour` on. Every record has both properties it compares, so
/// neither is guarded.
fn of_any(sessions: &BTreeSet<Session>, hour: i64) -> Selection<Parsed> {
    let of_sessions = among_texts("session", sessions.iter().map(Session::to_string));
    let from_hour = comparing("hour", ComparisonOperator::GreaterThanOrEqual, Value::I64(hour));
    selecting(Predicate::And(Box::new(of_sessions), Box::new(from_hour)))
}
