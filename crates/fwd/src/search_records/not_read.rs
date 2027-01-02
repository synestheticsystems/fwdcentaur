//! Why a record or a relation could not be read for the search index, or a record to be printed.

use ankurah::property::{PropertyAccessError, PropertyError};
use ankurah::EntityId;
use fwd_core::project_graph::unread_value;
use std::error::Error;

/// Why a record or a relation could not be read, which is another thing than a part that it does not carry.
/// It names the record by its id, and the part, and quotes nothing of what is stored: an error of a value may
/// give the value, and this one goes into a log.
#[derive(Debug, thiserror::Error)]
pub(crate) enum NotRead {
    /// It was reached, and what is stored of the part is no value the part can have.
    #[error("{}: {part} cannot be read, since {fault}", .record.to_base64())]
    Value { record: EntityId, part: &'static str, fault: &'static str },
    /// The read itself failed, so what is stored is not known.
    #[error("{}: {part} could not be read", .record.to_base64())]
    Failed { record: EntityId, part: &'static str, source: Box<dyn Error + Send + Sync> },
}

impl NotRead {
    pub(super) fn failed(
        record: EntityId,
        part: &'static str,
        source: impl Into<Box<dyn Error + Send + Sync>>,
    ) -> NotRead {
        NotRead::Failed { record, part, source: source.into() }
    }

    pub(super) fn of_a_value(record: EntityId, part: &'static str, fault: &PropertyError) -> NotRead {
        let fault = match fault {
            PropertyError::Missing => "it has no value",
            _ => NO_SUCH_VALUE,
        };
        NotRead::Value { record, part, fault }
    }
}

const NO_SUCH_VALUE: &str = "its value is not one it can have";

/// What a getter, or a rule of fwd's over getters, gave for `part` of the record `record`. What a rule refuses is a
/// value too, whatever it says of it.
pub(super) fn value_of<T, E: Into<anyhow::Error>>(
    record: EntityId,
    part: &'static str,
    read: Result<T, E>,
) -> Result<T, NotRead> {
    read.map_err(|error| {
        let error = error.into();
        match unread_value(&error) {
            Some(fault) => NotRead::of_a_value(record, part, fault),
            None if error.is::<PropertyAccessError>() => NotRead::failed(record, part, error),
            None => NotRead::Value { record, part, fault: NO_SUCH_VALUE },
        }
    })
}
