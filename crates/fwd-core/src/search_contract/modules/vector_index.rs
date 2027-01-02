//! The contract of a vector index, in two halves: filling it, which is for the one process that keeps it,
//! and asking it, which is for any number of searches.
//!
//! A vector index holds the vectors of one fingerprint, one for each record, with the hash of the text
//! it was made from and the two facts a search is narrowed by. Everything in it can be made again from
//! the store, and it holds no text. It goes by fwd's own ids: a number of its own for a row, its
//! query language, its scores and its errors stay in its module.
//!
//! Where an index is kept, in files of its own or in tables among others, is its module's to say, so
//! opening one is no call of these traits. What every vector index does then is this, in this order:
//!
//! 1. Whatever stands in the place it is given and is no index of its kind is refused and left as it is,
//!    since the place may be wrong.
//! 2. So is an index that a newer build laid out: two builds in use on one machine would each empty what
//!    the other filled. One whose module keeps nothing from one opening to the next, and has it filled again
//!    from a table of vectors each time, is emptied all the same, since no build loses anything by it.
//! 3. One that an older build laid out is emptied, or brought to this build's layout with all it holds. One
//!    that is brought over is checked before the change is kept, and if the check fails it is left as it was
//!    and does not open.
//! 4. Whoever opens it to fill it says whose vectors it is to hold, by their fingerprint. One that holds an
//!    earlier model's is emptied. One that holds a later model's is refused and left as it is: two builds used
//!    in turn would otherwise each have every record embedded again. A fingerprint does not say which of two
//!    models is the later, so whoever opens it says that too. An index that is filled again from a table of
//!    vectors, with no call to a model, may be emptied in both cases. Whoever opens it and can make no vectors
//!    may take it for those it holds, and it is then neither emptied nor refused.
//!
//! One process fills an index at a time, and a second is refused with a sentence. Each call that writes
//! and gives no error has done all that it was asked, and no search sees half of it. Only a table of vectors
//! that is closed takes a write without doing it and without an error, as its module says. A search that
//! meets an index while it is being made is told that it is being made. What has to be locked for that
//! depends on where the index is kept, so each module says it of itself.
//!
//! **An error of its database in a write or in [`FillVectorIndex::prepare`] ends an index that cannot undo what was
//! half done.** It refuses every later call, so that no search sees the half, and to call again helps nothing. An ask
//! that was under way beside the call that failed is answered by what the index held before it, or is refused as the
//! later ones are. A refusal of what the index was given, before anything was written, does not end it. Whoever fills
//! an index need not tell the two apart: after any error of a write or of `prepare` it may let go of every handle and
//! make the index anew. That helps once there is room, where it was want of room, and once the system gives what it
//! refused, where it was that. A table that undoes what failed goes on with what it held.
//!
//! No query is compared with every vector of a large index, since each search would then cost the more the
//! more records there are. A set in reach of fewer than [`COMPARED_WHOLE_BELOW`] vectors may be compared
//! whole, whatever made it: a project, a kind of record, or a kind within a project. Comparing a query with so
//! few is cheap, and none of the nearest is missed. The index counts that set itself, with the vectors that its
//! database has not built in yet and without the records that are left out. It never goes by an estimate, nor
//! by a share of what it holds, since a share grows with the store. A set of that many or more is not compared
//! whole. An index that holds fewer in all can be asked once it is prepared. One that holds more, and could only
//! answer by comparing them all, may not be asked yet, and says so.
//!
//! What keeps vectors need not be able to find the nearest by itself. A table of them that has no index behind
//! it is filled as every vector index is, and gives a record's vector. It may not be asked for the nearest, in
//! its state and in [`NearestVectors::nearest`] alike, and says why.

use super::embedded_text::TextHash;
use super::embedder::Fingerprint;
use super::vector::{NotFinite, Vector};
use crate::search_contract::bounds::{Candidate, CandidateBounds, SearchedKind};
use std::error::Error;
use std::io;

#[cfg(feature = "test-support")]
pub mod suite;

/// A query may be compared with each vector of a set in reach that holds fewer than this. It is a fixed count, so
/// that no search's work grows with the store.
pub const COMPARED_WHOLE_BELOW: usize = 256;

/// How many vectors and changes of facts together may be written into an index that may be asked, before it is
/// prepared again: every search meanwhile compares with all that wait.
pub const MOST_BEFORE_PREPARING: usize = 64;

/// Filling the vector index.
///
/// A list that is handed to it may have any length: a sweep takes everything that is gone out in one call. An
/// index that could be asked before facts were changed or records were taken out can be asked after it, unless
/// it holds too many to compare them all and every one of them may then wait. All the same [`Self::prepare`] is
/// called after each round that wrote anything, changes of facts among them, and while the index may be asked
/// never after more than [`MOST_BEFORE_PREPARING`] vectors and changes of facts together. What was written
/// since the last call can wait beside what the database has built, and every search then compares with all
/// that waits. An index that nobody may ask yet is filled in lists of any length.
pub trait FillVectorIndex {
    /// Whose vectors it holds: those that it was opened to hold, or, where whoever opened it can make none, those
    /// that it held already.
    fn fingerprint(&self) -> &Fingerprint;

    /// Every record it holds, for a sweep.
    fn held(&self) -> Result<Vec<VectorFacts>, VectorIndexError>;

    /// What it holds for one record, for a change to that record.
    fn held_for(&self, record: &str) -> Result<Option<VectorFacts>, VectorIndexError>;

    /// Holds each of `made`, in place of whatever it held for those records.
    fn put(&mut self, made: &[RecordVector]) -> Result<(), VectorIndexError>;

    /// Writes another project or another kind beside the vector of a record, which stands. For a
    /// record it does not hold it does nothing.
    fn change_facts(&mut self, record: &str, project: &str, kind: SearchedKind) -> Result<(), VectorIndexError>;

    /// Takes `records` out. One it does not hold it passes over.
    fn take_out(&mut self, records: &[&str]) -> Result<(), VectorIndexError>;

    /// Does whatever the database needs before it may be asked, and nothing when nothing is needed, so
    /// that it may be called after every batch.
    fn prepare(&mut self) -> Result<(), VectorIndexError>;
}

/// Asking the vector index.
pub trait NearestVectors {
    /// Whether it may be asked, and whose vectors it holds.
    fn state(&self) -> Result<VectorIndexState, VectorIndexError>;

    /// The records within the bounds whose vectors are nearest to `to`, the nearest first and ranked
    /// from 1. It is given a vector and not a query's words, so that one search can ask from two
    /// points.
    ///
    /// None of `left_out`, which are ids, is among them: the index leaves those out by itself. The list may
    /// then be shorter than `within.at_most`, and empty at the worst, and its ranks still run from 1
    /// without a gap. An index never asks its database for more than `at_most` to make up for them, and
    /// never widens its walk: a longer ask is a wider walk, whose cost would grow with what is left out.
    ///
    /// It refuses by itself when it may not be asked, and when `made_by`, the fingerprint of what made
    /// `to`, is not that of the vectors it holds. It looks at both in the read that compares: since
    /// [`Self::state`] was asked it may have been emptied, or filled for another model.
    fn nearest(
        &self,
        to: &Vector,
        made_by: &Fingerprint,
        within: CandidateBounds<'_>,
        left_out: &[&str],
    ) -> Result<Nearest, VectorIndexError>;

    /// The vector of a record, and none for one that it does not hold or that has none.
    ///
    /// Whoever asks compares it with vectors of its own. So it refuses, as [`Self::nearest`] does and in
    /// the read that finds the vector, when `made_by`, the fingerprint of those, is not that of the
    /// vectors it holds.
    fn vector_of(&self, record: &str, made_by: &Fingerprint) -> Result<Option<Vector>, VectorIndexError>;

    /// What it holds as the vector of each of `records`, in their order, for whoever compares that with what was put.
    /// It is given while the index may not be asked for the nearest too.
    ///
    /// A vector that cannot be read is said of its record, and the others are given beside it. An error is of the whole
    /// call. It refuses as [`Self::vector_of`] does.
    fn read_back(&self, records: &[&str], made_by: &Fingerprint) -> Result<Vec<ReadBack>, VectorIndexError>;
}

/// What a vector index gives of the records nearest to a vector.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Nearest {
    /// The records, the nearest first.
    pub candidates: Vec<Candidate>,
    /// How many records with a vector the index holds within the bounds, less those that were left out. An
    /// index counts them and never estimates. By this a list that came back shorter than it could have is
    /// told from one of a small set: `at_most` or this many could have come, whichever is fewer.
    pub in_reach: usize,
}

/// What a vector index holds as the vector of one record. Two are equal where their numbers are to the last bit, so 0
/// is not -0 here.
#[derive(Debug, Clone)]
pub enum ReadBack {
    /// The numbers as the index holds them. Where nothing has changed them they are those that were put, to the last
    /// bit: they are not brought to length one again, as [`Vector::of`] would, since that could hide a difference or
    /// make one.
    Numbers(Vec<f32>),
    /// It holds no vector of this record: it does not hold the record, or its text gives none.
    NotHeld,
    /// It is to hold one, and cannot give it or gives something that is no vector, for this reason.
    CannotBeRead(String),
}

impl PartialEq for ReadBack {
    fn eq(&self, other: &ReadBack) -> bool {
        match (self, other) {
            (ReadBack::Numbers(one), ReadBack::Numbers(other)) => {
                one.iter().map(|number| number.to_bits()).eq(other.iter().map(|number| number.to_bits()))
            }
            (ReadBack::CannotBeRead(one), ReadBack::CannotBeRead(other)) => one == other,
            (ReadBack::NotHeld, ReadBack::NotHeld) => true,
            _ => false,
        }
    }
}

impl Eq for ReadBack {}

impl ReadBack {
    /// What an index that is to hold the vectors of `holds` read as one.
    pub fn of(numbers: Vec<f32>, holds: &Fingerprint) -> ReadBack {
        let why_not = match &numbers[..] {
            read if read.len() != holds.numbers => {
                format!("it has {} numbers, and those of {holds} are held", read.len())
            }
            read if read.iter().any(|number| !number.is_finite()) => NotFinite.to_string(),
            read if read.iter().all(|number| *number == 0.0) => "its numbers are all nothing".to_owned(),
            _ => return ReadBack::Numbers(numbers),
        };
        ReadBack::CannotBeRead(why_not)
    }
}

/// The facts of a record's vector: which record it is of, which text it is made from, and the two that a
/// search is narrowed by. A vector index holds them beside the vector, and they are known before there is
/// one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VectorFacts {
    /// The record's id.
    pub record: String,
    /// The hash of the text the vector is made from.
    pub text_hash: TextHash,
    /// The project the record belongs to, by its id.
    pub project: String,
    pub kind: SearchedKind,
}

/// A record's vector as it is put into a vector index.
#[derive(Debug, Clone, PartialEq)]
pub struct RecordVector {
    pub facts: VectorFacts,
    /// None for a record whose text gives none. It is held all the same, so that it does not wait for
    /// one again.
    pub vector: Option<Vector>,
}

/// What a vector index says of itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VectorIndexState {
    /// Why it may not be asked, as words that follow "the vector index", and none when it may.
    pub not_ready: Option<String>,
    /// Whose vectors it holds.
    pub fingerprint: Fingerprint,
}

/// Why a vector index did not do what it was asked, as a sentence a person can act on.
#[derive(Debug, thiserror::Error)]
pub enum VectorIndexError {
    /// It may not be asked yet, for the reason its state gives.
    #[error("the vector index {0}")]
    NotReady(String),

    #[error("the vector index holds the vectors of {held}, which cannot be compared with those of {asked}")]
    AnotherModels { held: Box<Fingerprint>, asked: Box<Fingerprint> },

    /// What it was to do found no room on the disk. An index that this ended is made anew, which helps once there is
    /// room, and not before.
    #[error("{what}, since there is no room for it on the disk")]
    NoRoom {
        what: String,
        /// The module's own error, whose type its caller need not know.
        #[source]
        cause: Box<dyn Error + Send + Sync>,
    },

    /// The system refused something else that it needed: a right to a file, one more open file, a write to a disk that
    /// can only be read. An index that this ended is made anew here too, which helps once the system gives it.
    #[error("{what}, since the system refused it")]
    RefusedByTheSystem {
        what: String,
        /// The module's own error, whose type its caller need not know.
        #[source]
        cause: Box<dyn Error + Send + Sync>,
    },

    #[error("{what}")]
    Failed {
        what: String,
        /// The module's own error, whose type its caller need not know.
        #[source]
        cause: Option<Box<dyn Error + Send + Sync>>,
    },
}

impl VectorIndexError {
    /// That an index could not do `what`, by the case of what the system did not give it, and as a failure where it
    /// lacked nothing of the system's.
    pub fn of(
        not_given: Option<NotGiven>,
        what: impl Into<String>,
        cause: impl Into<Box<dyn Error + Send + Sync>>,
    ) -> VectorIndexError {
        match not_given {
            Some(NotGiven::Room) => VectorIndexError::no_room(what, cause),
            Some(NotGiven::SomethingElse) => VectorIndexError::refused_by_the_system(what, cause),
            None => VectorIndexError::failed(what, cause),
        }
    }

    pub fn no_room(what: impl Into<String>, cause: impl Into<Box<dyn Error + Send + Sync>>) -> VectorIndexError {
        VectorIndexError::NoRoom { what: what.into(), cause: cause.into() }
    }

    pub fn refused_by_the_system(
        what: impl Into<String>,
        cause: impl Into<Box<dyn Error + Send + Sync>>,
    ) -> VectorIndexError {
        VectorIndexError::RefusedByTheSystem { what: what.into(), cause: cause.into() }
    }

    pub fn failed(what: impl Into<String>, cause: impl Into<Box<dyn Error + Send + Sync>>) -> VectorIndexError {
        VectorIndexError::Failed { what: what.into(), cause: Some(cause.into()) }
    }
}

/// What the system did not give, by the two cases that [`VectorIndexError`] has for it. Every module that keeps vectors
/// sorts the system's errors by this, so that each means the same by either case.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotGiven {
    /// The disk is full, or what this user may have of it is.
    Room,
    /// A right to a file, one more open file, or a write to a disk that can only be read.
    SomethingElse,
}

impl NotGiven {
    /// What was not given where the system gave this error, and nothing where the error is not of that kind. A file
    /// that is gone, or that the disk does not give back, tells of what an index holds.
    pub fn by(error: &io::Error) -> Option<NotGiven> {
        /// More open files than the system gives to all, and than it gives to one process, on Linux and on macOS alike.
        /// The standard library's name for the two is not stable yet.
        const TOO_MANY_OPEN_FILES: [i32; 2] = [23, 24];
        match error.kind() {
            io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => Some(NotGiven::Room),
            io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem => Some(NotGiven::SomethingElse),
            _ => {
                let is_of_open_files = |number| TOO_MANY_OPEN_FILES.contains(&number);
                error.raw_os_error().is_some_and(is_of_open_files).then_some(NotGiven::SomethingElse)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_system_did_not_give_is_told_by_its_number() {
        const DISK_IS_FULL: i32 = 28;
        const QUOTA_IS_USED_UP: i32 = if cfg!(target_os = "macos") { 69 } else { 122 };
        for (numbers, expected) in [
            (&[DISK_IS_FULL, QUOTA_IS_USED_UP][..], Some(NotGiven::Room)),
            // No right to change a file or to open one, a disk that can only be read, too many open files.
            (&[1, 13, 30, 23, 24], Some(NotGiven::SomethingElse)),
            // No such file, a disk that gives an error when it is read, and no memory.
            (&[2, 5, 12], None),
        ] {
            for number in numbers {
                let error = io::Error::from_raw_os_error(*number);
                assert_eq!(NotGiven::by(&error), expected, "{number}: {error}");
            }
        }
    }

    #[test]
    fn what_was_read_is_given_to_the_last_bit_unless_it_is_no_vector() {
        let holds = Fingerprint::of_model("made-up", "1", 2);
        let read = |numbers: &[f32]| ReadBack::of(numbers.to_vec(), &holds);
        // Of no length but one, as after a bit was turned.
        assert_eq!(read(&[3.0, 4.0]), ReadBack::Numbers(vec![3.0, 4.0]));
        assert_eq!(read(&[3.0, -0.0]), ReadBack::Numbers(vec![3.0, -0.0]));
        assert_ne!(read(&[3.0, -0.0]), ReadBack::Numbers(vec![3.0, 0.0]), "-0 is another number");
        for (numbers, says) in [
            (&[1.0][..], "it has 1 numbers"),
            (&[0.0, 0.0], "all nothing"),
            (&[1.0, f32::NAN], "infinite or no number"),
            (&[f32::INFINITY, 1.0], "infinite or no number"),
        ] {
            let came_to = read(numbers);
            assert!(matches!(&came_to, ReadBack::CannotBeRead(why) if why.contains(says)), "{came_to:?}");
        }
    }
}
