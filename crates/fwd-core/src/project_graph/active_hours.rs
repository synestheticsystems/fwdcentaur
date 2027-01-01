//! The records of the hours in which a session's agents ran commands (`model::ActiveHour`), as the
//! opening of an hour reads them (`crate::active_hours`), which every command of an agent does first.
//! It names the record's own properties, so it reads nothing while the node holds no such record, when
//! the store's engine would load the whole store (`held`).

use super::selections::equals;
use super::ProjectGraph;
use crate::model::{ActiveHour, ActiveHourView};
use crate::query::selecting;
use crate::subject::Session;
use ankurah::ankql::ast::Predicate;
use ankurah::error::RetrievalError;
use ankurah::Value;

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
}
