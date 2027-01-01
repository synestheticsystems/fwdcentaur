//! The records of the hours in which a session's agents ran commands (`model::ActiveHour`), as
//! `crate::active_hours` reads them: one hour's in a project, which every command of an agent looks for
//! first, and a session's in every project, since its agents act in several and the record names only the
//! one its command ran in. Both name the record's own properties, and the store's engine would load the
//! whole store for that while the node holds no such record, so each first asks whether it holds one, by a
//! read of one record at most, and reads no more where it does not (`held`).

use super::selections::{among_texts, equals};
use super::ProjectGraph;
use crate::model::{ActiveHour, ActiveHourView};
use crate::query::{comparing, selecting};
use crate::subject::Session;
use ankurah::ankql::ast::{ComparisonOperator, Predicate};
use ankurah::error::RetrievalError;
use ankurah::Value;
use std::collections::BTreeSet;

impl ProjectGraph {
    /// Whether the project has `hour`, by its first millisecond, recorded as an active hour of `session`.
    pub(crate) async fn has_active_hour(&self, session: &Session, hour: i64) -> Result<bool, RetrievalError> {
        if !self.active_hours_held.ask::<ActiveHour>(&self.ctx).await? {
            return Ok(false);
        }
        let of_session = equals("session", Value::String(session.to_string()));
        let of_hour = equals("hour", Value::I64(hour));
        let recorded = selecting(Predicate::And(Box::new(of_session), Box::new(of_hour)));
        Ok(!self.fetch::<ActiveHourView>(recorded).await?.is_empty())
    }

    /// The records of an hour of any of `sessions` from `hour`, the first millisecond of one, on, of every
    /// project and in no order: an hour has one in each project an agent ran a command in, and more where
    /// two first commands overlapped. Every record has both properties it compares, so neither is guarded.
    pub(crate) async fn active_hours_of_any(
        &self,
        sessions: &BTreeSet<Session>,
        hour: i64,
    ) -> Result<Vec<ActiveHourView>, RetrievalError> {
        if !self.active_hours_held.ask::<ActiveHour>(&self.ctx).await? {
            return Ok(Vec::new());
        }
        let of_sessions = among_texts("session", sessions.iter().map(Session::to_string));
        let from_hour = comparing("hour", ComparisonOperator::GreaterThanOrEqual, Value::I64(hour));
        self.ctx.fetch::<ActiveHour>(selecting(Predicate::And(Box::new(of_sessions), Box::new(from_hour)))).await
    }
}
