//! Why a vector index did not open, and whose doing that is.
//!
//! An opening empties its folder and makes a new store in it. So it never meets an error of a store that an earlier run
//! left, and none of these errors says that the folder is damaged.

use crate::database::store::Fault;
use fwd_core::search_contract::modules::vector_index::{NotGiven, VectorIndexError};
use std::error::Error;
use std::path::PathBuf;

/// Why a vector index did not open, as a sentence a person can act on.
#[derive(Debug, thiserror::Error)]
pub enum OpeningError {
    /// The place may be wrong, so nothing in it was changed. It is a file, a folder that holds something and has no
    /// mark of this module's, or a link, whatever that leads to. An index on another disk is reached by a link to a
    /// folder above its own.
    #[error("{} is a link, or holds something else than a vector index of fwd's, and is left as it is", .0.display())]
    NotItsFolder(PathBuf),

    #[error("{} does not end in the name of a folder, so no vector index can be kept there", .0.display())]
    NamesNoFolder(PathBuf),

    /// By this process or by another. One that was dropped counts until its last handle is gone and its store is
    /// closed, which begins only as that handle goes. So right after that this is nobody's mistake, and means: try
    /// again shortly.
    #[error("the vector index in {} is open already", .0.display())]
    OpenElsewhere(PathBuf),

    #[error("{what}, since there is no room for it on the disk")]
    NoRoom {
        what: String,
        /// The module's own error, whose type its caller need not know.
        #[source]
        cause: Box<dyn Error + Send + Sync>,
    },

    /// Something that needs a right this process does not have, a file more than it may open, a disk that can be
    /// written.
    #[error("{what}, since the system refused it")]
    RefusedByTheSystem {
        what: String,
        /// The same, with the system's error.
        #[source]
        cause: Box<dyn Error + Send + Sync>,
    },

    /// For a reason that this module does not know. A panic in its database is one.
    #[error("{what}")]
    Failed {
        what: String,
        /// The same.
        #[source]
        cause: Box<dyn Error + Send + Sync>,
    },
}

/// Whose doing it is that an index did not open, and with that what can help.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WhoseDoing {
    /// It opened a wrong place, or one that is open. Trying again changes nothing until that does. An index whose last
    /// handle has just gone is closed by itself a moment later ([`OpeningError::OpenElsewhere`]).
    TheCallers,
    /// The system's. It may open once the system gives what it refused.
    TheSystems,
    /// Nobody knows. How often it is tried again is the caller's to say.
    Unknown,
}

impl OpeningError {
    pub fn whose_doing(&self) -> WhoseDoing {
        match self {
            OpeningError::NotItsFolder(_) | OpeningError::NamesNoFolder(_) | OpeningError::OpenElsewhere(_) => {
                WhoseDoing::TheCallers
            }
            OpeningError::NoRoom { .. } | OpeningError::RefusedByTheSystem { .. } => WhoseDoing::TheSystems,
            OpeningError::Failed { .. } => WhoseDoing::Unknown,
        }
    }

    /// The error of an opening that could not do `what`, by what the system did not give it, if that is why.
    pub(crate) fn of(
        not_given: Option<NotGiven>,
        what: String,
        cause: impl Into<Box<dyn Error + Send + Sync>>,
    ) -> OpeningError {
        let cause = cause.into();
        match not_given {
            Some(NotGiven::Room) => OpeningError::NoRoom { what, cause },
            Some(NotGiven::SomethingElse) => OpeningError::RefusedByTheSystem { what, cause },
            None => OpeningError::Failed { what, cause },
        }
    }
}

impl From<Fault> for OpeningError {
    fn from(fault: Fault) -> OpeningError {
        OpeningError::of(fault.not_given(), fault.what(), fault)
    }
}

/// So that whoever holds an index by its contract is told of an opening as of every other call.
impl From<OpeningError> for VectorIndexError {
    fn from(error: OpeningError) -> VectorIndexError {
        match error {
            OpeningError::NoRoom { what, cause } => VectorIndexError::no_room(what, cause),
            OpeningError::RefusedByTheSystem { what, cause } => VectorIndexError::refused_by_the_system(what, cause),
            other => VectorIndexError::failed(other.to_string(), other),
        }
    }
}
