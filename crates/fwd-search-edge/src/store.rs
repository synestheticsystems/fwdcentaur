//! The database's store, and the one way into it.
//!
//! Every call to the database goes through [`guarded`], the dropping of the store too, since the database writes to
//! the disk as it is dropped. A panic there would end the thread that asked and leave the others with whatever it
//! had half done, so it is caught and comes back as a [`Fault`], as an error of the database does. A fault keeps
//! what was said and not the database's own error: that one's debug form holds a whole backtrace, and its type is
//! nobody's business outside this crate. What an error came from is read out of what was said (`reason.rs`).
//!
//! What a fault leaves behind is told apart here and dealt with by whoever holds the store:
//!
//! - after a panic nobody knows what the store's memory is worth, so it is no longer used;
//! - after an error the store can be used, but the call may have done a part of what it was to do. The database
//!   writes an operation to its log before it applies it, and takes points out in parts that end at the first
//!   error. So what it then holds is read from it again.

use crate::facts::{self, Damaged};
use crate::question::Question;
use crate::reason::Reason;
use crate::settings;
#[cfg(debug_assertions)]
use crate::staged::{self, Place};
use fwd_core::search_contract::bounds::SearchedKind;
use fwd_core::search_contract::modules::vector::Vector;
use fwd_core::search_contract::modules::vector_index::{VectorFacts, VectorIndexError};
use qdrant_edge::external::serde_json::Value;
use qdrant_edge::{
    EdgeShard, Payload, PayloadOps, PointId, PointInsertOperations, PointOperations, PointStruct, Record,
    RetrieveRequestBuilder, ScrollRequestBuilder, SetPayloadOp, UpdateOperation, VectorStructInternal, Vectors,
    WithPayloadInterface, WithVector,
};
use std::fmt::Display;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};

#[cfg(test)]
mod damaged;

/// How many points one reading of the whole store takes at a time.
const READ_AT_ONCE: usize = 1_000;

/// What the database is called for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Call {
    /// To make a new store and the indexes of its facts.
    Make,
    /// To hold records, each with its vector or without one.
    Put,
    /// To write another project and another kind beside a vector.
    ChangeFacts,
    /// To take records out.
    TakeOut,
    /// To take what waits into the graph.
    Build,
    /// To write to the disk what was done in memory.
    Flush,
    /// To find the vectors that are nearest to one.
    Ask,
    /// To read what the store holds.
    Read,
    /// To close the store as it is dropped.
    Close,
}

impl Call {
    /// That it failed, as words that follow "the vector index".
    fn failed(self) -> &'static str {
        match self {
            Call::Make => "could not be made",
            Call::Put => "could not take in what it was given",
            Call::ChangeFacts => "could not change the facts beside a vector",
            Call::TakeOut => "could not take records out",
            Call::Build => "could not build what waits into its graph",
            Call::Flush => "could not be written to the disk",
            Call::Ask => "could not be searched",
            Call::Read => "could not be read",
            Call::Close => "could not be closed",
        }
    }
}

/// A call to the database that gave an error or panicked.
#[derive(Debug, thiserror::Error)]
#[error("{said}")]
pub(crate) struct Fault {
    during: Call,
    pub is_panic: bool,
    said: String,
}

impl Fault {
    /// What it kept from being done, as a sentence.
    pub fn what(&self) -> String {
        format!("the vector index {}", self.during.failed())
    }

    /// What it came from. A panic is never put down to anything, whatever it says, since nobody knows what it broke off.
    pub fn reason(&self) -> Reason {
        match self.is_panic {
            true => Reason::Unknown,
            false => Reason::told_by(&self.said),
        }
    }
}

impl From<Damaged> for Fault {
    fn from(damaged: Damaged) -> Fault {
        Fault { during: Call::Read, is_panic: false, said: damaged.to_string() }
    }
}

impl From<Fault> for VectorIndexError {
    fn from(fault: Fault) -> VectorIndexError {
        match fault.reason() {
            Reason::NoRoom => VectorIndexError::no_room(fault.what(), fault),
            Reason::TheSystem => VectorIndexError::refused_by_the_system(fault.what(), fault),
            Reason::Unknown => VectorIndexError::failed(fault.what(), fault),
        }
    }
}

/// Calls the database for `call`, and turns an error and a panic into a [`Fault`].
///
/// That it may go on after a panic is asserted, and not known: whoever gets a fault that is a panic lets the store go.
fn guarded<T, E: Display>(folder: &Path, call: Call, calls: impl FnOnce() -> Result<T, E>) -> Result<T, Fault> {
    let calls = || {
        #[cfg(debug_assertions)]
        staged::come_by(folder, Place::Before(call))?;
        calls().map_err(|error| error.to_string())
    };
    match catch_unwind(AssertUnwindSafe(calls)) {
        Ok(came_to) => came_to.map_err(|said| Fault { during: call, is_panic: false, said }),
        Err(panic) => {
            let said = panic.downcast_ref::<&str>().map(|said| (*said).to_owned());
            let said = said.or_else(|| panic.downcast_ref::<String>().cloned());
            let said = format!("a panic in the database: {}", said.as_deref().unwrap_or("it says nothing of itself"));
            tracing::error!(folder = %folder.display(), ?call, said, "a panic in its database was caught");
            Err(Fault { during: call, is_panic: true, said })
        }
    }
}

/// The open store. Dropping it closes it.
pub(crate) struct Store {
    /// There until the store is dropped.
    shard: Option<EdgeShard>,
    /// The folder of the index, as its caller named it: for what is logged, and for a test that stages a fault.
    folder: PathBuf,
}

/// A record as it is put.
pub(crate) struct Point<'a> {
    /// The database's own number for it.
    pub number: u64,
    pub facts: &'a VectorFacts,
    pub vector: Option<&'a Vector>,
}

/// A record as the store holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Stored {
    /// The database's own number for it.
    pub number: u64,
    pub facts: VectorFacts,
    pub has_vector: bool,
}

/// What a building came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Building {
    /// Whether anything was built. The database builds by itself only where enough waits.
    pub built: bool,
    /// How many vectors the graph was made of. Those that have left it since are among them.
    pub in_a_graph: usize,
}

impl Store {
    /// Makes a new store in `at`, a folder beneath `folder` that is not there yet, for vectors of `numbers` numbers.
    pub fn make(folder: &Path, at: &Path, numbers: usize) -> Result<Store, Fault> {
        let shard = guarded(folder, Call::Make, || EdgeShard::new(at, settings::of_a_store(numbers)))?;
        let store = Store { shard: Some(shard), folder: folder.to_owned() };
        store.call(Call::Make, settings::index_facts)?;
        Ok(store)
    }

    fn call<T, E: Display>(&self, call: Call, calls: impl FnOnce(&EdgeShard) -> Result<T, E>) -> Result<T, Fault> {
        let Some(shard) = &self.shard else {
            return Err(Fault { during: call, is_panic: false, said: "it is closed".to_owned() });
        };
        guarded(&self.folder, call, || calls(shard))
    }

    /// Holds `points`, in place of whatever stood there by their numbers. No number may stand in it twice.
    pub fn put(&self, points: &[Point<'_>]) -> Result<(), Fault> {
        let as_the_database_takes_it = |point: &Point<'_>| {
            let vectors = match point.vector {
                Some(vector) => Vectors::from(vector.numbers().to_vec()),
                None => Vectors::from(Vec::<(String, qdrant_edge::Vector)>::new()),
            };
            let facts = Value::Object(facts::beside(point.facts, point.vector.is_some()));
            PointStruct::new(point.number, vectors, facts).into()
        };
        let points = PointInsertOperations::PointsList(points.iter().map(as_the_database_takes_it).collect());
        self.update(Call::Put, UpdateOperation::PointOperation(PointOperations::UpsertPoints(points)))
    }

    /// Writes another project and another kind beside the vector of a point, and what follows from the two, in one
    /// operation.
    pub fn change_facts(&self, number: u64, project: &str, kind: SearchedKind) -> Result<(), Fault> {
        let change = SetPayloadOp {
            payload: Payload(facts::narrowed_by(project, kind)),
            points: Some(vec![PointId::NumId(number)]),
            filter: None,
            key: None,
        };
        self.update(Call::ChangeFacts, UpdateOperation::PayloadOperation(PayloadOps::SetPayload(change)))
    }

    /// Takes points out by their numbers, in one operation.
    pub fn take_out(&self, numbers: &[u64]) -> Result<(), Fault> {
        let ids = numbers.iter().map(|number| PointId::NumId(*number)).collect();
        self.update(Call::TakeOut, UpdateOperation::PointOperation(PointOperations::DeletePoints { ids }))
    }

    fn update(&self, call: Call, operation: UpdateOperation) -> Result<(), Fault> {
        self.call(call, |shard| shard.update(operation))
    }

    pub fn flush(&self) -> Result<(), Fault> {
        self.call(Call::Flush, EdgeShard::flush)
    }

    /// Has the database take what waits into the graph, where enough waits, and writes what it built to the disk.
    /// Searches go on meanwhile.
    pub fn build(&self) -> Result<Building, Fault> {
        let built = self.call(Call::Build, |shard| {
            let built = shard.optimize().map_err(|error| error.to_string())?;
            #[cfg(debug_assertions)]
            staged::come_by(&self.folder, Place::Built)?;
            Ok::<bool, String>(built)
        })?;
        self.flush()?;
        Ok(Building { built, in_a_graph: self.in_a_graph()? })
    }

    /// How many vectors the graph was made of, and nothing where none stands.
    pub fn in_a_graph(&self) -> Result<usize, Fault> {
        Ok(self.call(Call::Read, EdgeShard::info)?.indexed_vectors_count)
    }

    /// The numbers of the points that `question` asks for whose vectors are nearest to `to`, the nearest first.
    pub fn nearest(&self, to: &Vector, question: &Question<'_>) -> Result<Vec<u64>, Fault> {
        let found = self.call(Call::Ask, |shard| shard.query(question.request(to)?))?;
        Ok(found.into_iter().map(|point| number(point.id)).collect::<Result<_, _>>()?)
    }

    /// The vector of a point that has one.
    pub fn vector_of(&self, number: u64) -> Result<Vector, Fault> {
        let held = self.numbers_of(number)?.and_then(|numbers| Vector::of(numbers).ok().flatten());
        Ok(held.ok_or(Damaged("vector"))?)
    }

    /// The numbers that stand as the vector of a point, whatever they are, and nothing where none stand there.
    pub fn numbers_of(&self, number: u64) -> Result<Option<Vec<f32>>, Fault> {
        let point =
            RetrieveRequestBuilder::new(vec![PointId::NumId(number)]).with_vector(WithVector::Bool(true)).build();
        match self.call(Call::Read, |shard| shard.retrieve(point))?.pop().and_then(|point| point.vector) {
            Some(VectorStructInternal::Single(numbers)) => Ok(Some(numbers)),
            _ => Ok(None),
        }
    }

    /// What stands beside the vector of a point, as the database gives it back and unread.
    #[cfg(test)]
    pub fn beside(&self, number: u64) -> Result<Option<Payload>, Fault> {
        let point = RetrieveRequestBuilder::new(vec![PointId::NumId(number)])
            .with_payload(WithPayloadInterface::Bool(true))
            .build();
        Ok(self.call(Call::Read, |shard| shard.retrieve(point))?.pop().and_then(|point| point.payload))
    }

    /// Every record that stands in the store, read from the store itself.
    pub fn everything(&self) -> Result<Vec<Stored>, Fault> {
        let mut all = Vec::new();
        let mut from = None;
        loop {
            let mut page =
                ScrollRequestBuilder::new().limit(READ_AT_ONCE).with_payload(WithPayloadInterface::Bool(true));
            if let Some(from) = from {
                page = page.offset(from);
            }
            let (points, next) = self.call(Call::Read, |shard| shard.scroll(page.build()))?;
            for point in points {
                all.push(stored(point)?);
            }
            match next {
                Some(next) => from = Some(next),
                None => return Ok(all),
            }
        }
    }
}

impl Drop for Store {
    fn drop(&mut self) {
        let shard = self.shard.take();
        let closed = guarded(&self.folder, Call::Close, || {
            drop(shard);
            Ok::<(), String>(())
        });
        if let Err(fault) = closed {
            tracing::warn!(folder = %self.folder.display(), said = %fault, "{}", fault.what());
        }
    }
}

fn stored(point: Record) -> Result<Stored, Damaged> {
    let (facts, has_vector) = facts::read(&point.payload.unwrap_or_default())?;
    Ok(Stored { number: number(point.id)?, facts, has_vector })
}

/// The number that this module gave a point.
fn number(id: PointId) -> Result<u64, Damaged> {
    match id {
        PointId::NumId(number) => Ok(number),
        PointId::Uuid(_) => Err(Damaged("number")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fwd_core::search_contract::modules::embedded_text::TextHash;
    use std::error::Error;

    fn a_record(number: u64) -> VectorFacts {
        VectorFacts {
            record: format!("record-{number:04}"),
            text_hash: TextHash([7; 32]),
            project: "project-a".to_owned(),
            kind: SearchedKind::Task,
        }
    }

    fn made_in(folder: &Path) -> Result<Store, Fault> {
        Store::make(folder, &folder.join("store"), 2)
    }

    #[test]
    fn everything_that_was_put_is_read_back_though_it_takes_more_than_one_reading() -> Result<(), Box<dyn Error>> {
        let folder = tempfile::tempdir()?;
        let store = made_in(folder.path())?;
        let vector = Vector::of(vec![3.0, 4.0])?;
        let records: Vec<VectorFacts> = (0..READ_AT_ONCE as u64 + 1).map(a_record).collect();
        // Every other one has a vector.
        let points: Vec<Point<'_>> = (0..)
            .zip(&records)
            .map(|(number, facts)| Point { number, facts, vector: vector.as_ref().filter(|_| number % 2 == 0) })
            .collect();
        store.put(&points)?;
        let mut held = store.everything()?;
        held.sort_by_key(|stored| stored.number);
        let put: Vec<Stored> =
            (0..).zip(records).map(|(number, facts)| Stored { number, facts, has_vector: number % 2 == 0 }).collect();
        assert!(held == put, "each record once, with its facts and whether it has a vector");
        Ok(())
    }

    #[test]
    fn an_error_of_the_database_comes_back_as_words_of_its_own_and_without_a_backtrace() -> Result<(), Box<dyn Error>> {
        let folder = tempfile::tempdir()?;
        drop(made_in(folder.path())?);
        let Err(fault) = made_in(folder.path()) else { return Err("a store was made over another".into()) };
        assert!(!fault.is_panic);
        assert_eq!(fault.what(), "the vector index could not be made");
        assert!(fault.to_string().contains("already contains"), "{fault}");
        let error = format!("{:?}", VectorIndexError::from(fault));
        assert!(error.len() < 300 && !error.contains("backtrace"), "{error}");
        Ok(())
    }

    #[cfg(debug_assertions)]
    #[test]
    fn a_panic_in_a_call_is_caught_and_told_from_an_error() -> Result<(), Box<dyn Error>> {
        use crate::staged::{at_next, Happens, SAID};
        let folder = tempfile::tempdir()?;
        let store = made_in(folder.path())?;
        for (happens, is_panic) in [(Happens::Fails, false), (Happens::Panics, true)] {
            at_next(folder.path(), Place::Before(Call::Flush), happens);
            let Err(fault) = store.flush() else { return Err("the staged fault did not come".into()) };
            assert_eq!(fault.is_panic, is_panic);
            assert_eq!(fault.what(), "the vector index could not be written to the disk");
            assert!(fault.to_string().contains(SAID), "{fault}");
        }
        // Nobody knows what it broke off, though it may say that the disk is full.
        let said = std::io::Error::from_raw_os_error(28).to_string();
        for (is_panic, reason) in [(false, Reason::NoRoom), (true, Reason::Unknown)] {
            assert_eq!(Fault { during: Call::Put, is_panic, said: said.clone() }.reason(), reason);
        }
        // Nothing holds the store back from being closed, and a panic there ends no thread either.
        at_next(folder.path(), Place::Before(Call::Close), Happens::Panics);
        drop(store);
        Ok(())
    }
}
