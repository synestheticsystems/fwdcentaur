//! Which errors of a read are of a stored value, and which of the read itself.
//!
//! A reader may say of a record that a value of it does not read, and go on to the next. It must not say so where
//! the read failed: then what is stored is not known, and the next read may give it.

use super::ProjectGraphError;
use ankurah::property::{PropertyAccessError, PropertyError};

/// What is wrong with the stored value that `error` is of, and none for an error of anything else, such as a read
/// that failed.
pub fn unread_value(error: &anyhow::Error) -> Option<&PropertyError> {
    match error.downcast_ref::<ProjectGraphError>() {
        Some(error) => error.unread_value(),
        None => error.downcast_ref().and_then(of_a_getter),
    }
}

impl ProjectGraphError {
    /// What [`unread_value`] says of it.
    pub fn unread_value(&self) -> Option<&PropertyError> {
        match self {
            ProjectGraphError::Property(error) => of_a_getter(error),
            _ => None,
        }
    }
}

/// An error of a getter may say that a read of its own failed, as well as what is wrong with the value.
fn of_a_getter(error: &PropertyAccessError) -> Option<&PropertyError> {
    match error {
        PropertyAccessError::Property(fault) => Some(fault),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ankurah::error::RetrievalError;
    use ankurah::EntityId;

    #[test]
    fn an_error_is_of_a_value_where_a_getter_found_one_that_is_none_and_not_where_a_read_failed() {
        let failed = || RetrievalError::EntityNotFound(EntityId::from_bytes([7; 32]));
        let of_a_value = || PropertyAccessError::from(PropertyError::Missing);
        for error in [of_a_value().into(), ProjectGraphError::from(of_a_value()).into()] {
            assert!(matches!(unread_value(&error), Some(PropertyError::Missing)), "{error:?}");
        }
        let of_a_getters_read = || PropertyAccessError::from(failed());
        for error in [
            of_a_getters_read().into(),
            ProjectGraphError::from(of_a_getters_read()).into(),
            ProjectGraphError::from(failed()).into(),
            anyhow::anyhow!("another error"),
        ] {
            assert!(unread_value(&error).is_none(), "{error:?}");
        }
    }
}
