//! What the tests of the worker share: a store with its standing queries, what reads from them while a test stands
//! between the steps, and what the files in the folder of search say.

use super::folder::room::FreeSpace;
use super::heard::searched::{OwnQuery, SearchedId, SearchedQuery};
use super::heard::Heard;
use super::reading::again::ReadAgain;
use super::reading::{Begun, FromStandingQueries, HandedIn, NotHeld, ReadsRecords};
use crate::search_records::made_up::two::{two, Two};
use crate::search_records::not_read::NotRead;
use crate::services::standing_queries::StandingQueries;
use ankurah::error::RetrievalError;
use ankurah::signals::SubscriptionGuard;
use ankurah::EntityId;
use anyhow::{ensure, Result};
use fwd_core::ops::{self, CreateTask};
use fwd_core::project::Paths;
use fwd_core::project_graph::{NodeGraph, ProjectGraph};
use fwd_core::search_contract::bounds::SearchedKind;
use fwd_core::search_contract::modules::embedded_text::EmbeddedText;
use fwd_core::search_contract::modules::embedder::Fingerprint;
use fwd_core::search_contract::modules::vector::Vector;
use fwd_core::search_contract::modules::vector_index::{FillVectorIndex, RecordVector, VectorFacts};
use fwd_search::keeping::search_index::handed_in::record::{RecordFields, VersionedRecord};
use fwd_search::likeness::vector_table::{ModelInOrder, OpenedBy, VectorTable};
use fwd_search::SearchIndex;
use rusqlite::{Connection, OpenFlags};
use std::future::{pending, Future};
use std::path::Path;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How long a test waits for what must come: it only detects what never does.
const MINUTE: Duration = Duration::from_secs(60);

/// A project in a store in memory, the standing queries over it, and a data folder for the files of search.
pub(super) struct Harbour {
    pub(super) node: NodeGraph,
    pub(super) alpha: ProjectGraph,
    pub(super) ines: EntityId,
    pub(super) queries: StandingQueries,
    pub(super) folder: tempfile::TempDir,
}

impl Harbour {
    pub(super) async fn new() -> Result<Harbour> {
        let two = two().await?;
        let queries = StandingQueries::open(&NodeGraph::new(two.node.clone())).await?;
        Harbour::with(two, queries)
    }

    /// One whose standing queries a test opened by itself.
    pub(super) fn with(two: Two, queries: StandingQueries) -> Result<Harbour> {
        let Two { node, alpha, ines, .. } = two;
        Ok(Harbour { node: NodeGraph::new(node), alpha, ines, queries, folder: tempfile::tempdir()? })
    }

    pub(super) fn paths(&self) -> Paths {
        Paths { runtime_dir: self.folder.path().join("run"), data_dir: self.folder.path().join("data") }
    }

    /// A task that is made now.
    pub(super) async fn task(&self, title: &str) -> Result<EntityId> {
        task(&self.alpha, self.ines, title).await
    }

    /// What reads from the standing queries, with `act` between the steps of each record's reading.
    pub(super) fn reads<A>(&self, act: impl Fn(Moment, SearchedId) -> A + Send + Sync + 'static) -> ReadsBetween
    where
        A: Future<Output = Then> + Send + 'static,
    {
        ReadsBetween {
            reads: FromStandingQueries::of(self.node.clone(), &self.queries),
            begun: Mutex::new(None),
            seen: Arc::default(),
            lists: Box::new(|_| true),
            tries: Arc::new(|_| Box::pin(async {})),
            act: Arc::new(move |moment, id| -> Acting { Box::pin(act(moment, id)) }),
        }
    }

    /// The same, where the reading of each record of which `is_read` says no fails as `fails` says.
    pub(super) fn reads_or(
        &self,
        fails: Fails,
        is_read: impl Fn(SearchedId) -> bool + Send + Sync + 'static,
    ) -> ReadsBetween {
        self.reads(move |moment, id| {
            let goes_on = moment == Moment::AfterTheFields || is_read(id);
            async move {
                match fails {
                    _ if goes_on => Then::GoesOn,
                    Fails::ForItself => Then::IsNotRead,
                    Fails::NeverEnds => pending().await,
                    Fails::Panics => panic!("a test has the reading panic"),
                }
            }
        })
    }

    /// The ids of the records whose words hold `word`, in order.
    pub(super) fn holding(&self, word: &str) -> Result<Vec<String>> {
        holding(&self.paths().search_words_path(), word)
    }

    /// Has the search index hold `record` before anyone keeps it.
    pub(super) fn holds(&self, record: &VersionedRecord<'_>) -> Result<()> {
        SearchIndex::open(&self.paths().search_words_path())?.hand_in(record)?;
        Ok(())
    }

    /// Has the table hold a vector by `model` for each of `tasks`, tasks of alpha's that say no more than their
    /// titles, as a build with that model left it.
    pub(super) fn holds_vectors(&self, model: &ModelInOrder, tasks: &[(EntityId, &str)]) -> Result<()> {
        let mut made = Vec::new();
        for (id, title) in tasks {
            let (record, project) = (id.to_base64(), self.alpha.record().to_base64());
            let text_hash = EmbeddedText::of(title, "").hash();
            let vector = Vector::of(vec![1.0; model.fingerprint.numbers])?;
            made.push(RecordVector {
                facts: VectorFacts { record, text_hash, project, kind: SearchedKind::Task },
                vector,
            });
        }
        let path = self.paths().search_vectors_path();
        let mut table = VectorTable::open(&path, model, OpenedBy::ABuildWithTheModel);
        ensure!(table.opening().is_ok(), "{:?}", table.opening());
        Ok(table.put(&made)?)
    }

    /// Runs `before` on the table of vectors, and then has each `write` of a row, an `UPDATE` or a `DELETE`, refused.
    pub(super) fn has_the_vectors_fail(&self, write: &str, before: &str) -> Result<()> {
        Ok(Connection::open(self.paths().search_vectors_path())?.execute_batch(&format!(
            "{before};
             CREATE TRIGGER refused BEFORE {write} ON vector BEGIN SELECT RAISE(ABORT, 'refused by a test'); END"
        ))?)
    }

    /// The record, the hash of the text and the project of each row of the table of vectors, in order.
    pub(super) fn vectors(&self) -> Result<Vec<(String, Vec<u8>, String)>> {
        let path = self.paths().search_vectors_path();
        let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let mut select = conn.prepare("SELECT record, text_hash, project FROM vector")?;
        let rows = select.query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?;
        let mut rows = rows.collect::<Result<Vec<_>, _>>()?;
        rows.sort();
        Ok(rows)
    }
}

/// A model of a test's own, whose vectors have 8 numbers.
pub(super) fn model(name: &str, ordinal: u32) -> ModelInOrder {
    ModelInOrder { fingerprint: Fingerprint::of_model(name, "1", 8), ordinal }
}

/// A record under `id` that no store holds, with "lanterns" in its title.
pub(super) fn lacking(id: &str) -> VersionedRecord<'_> {
    let fields = RecordFields::Task { title: "Sell the lanterns", what: "", why: "", done_when: "", labels: &[] };
    VersionedRecord { id, project: "a project", version: b"1", fields }
}

pub(super) async fn task(graph: &ProjectGraph, by: EntityId, title: &str) -> Result<EntityId> {
    ops::create_task(graph, by, CreateTask { title: title.into(), ..Default::default() }).await
}

/// The ids of the records whose words the file at `path` holds with `word` among them, in order.
pub(super) fn holding(path: &Path, word: &str) -> Result<Vec<String>> {
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let mut select =
        conn.prepare("SELECT record.id FROM words JOIN record ON record.n = words.rowid WHERE words MATCH ?1")?;
    let mut ids = select.query_map([word], |row| row.get(0))?.collect::<Result<Vec<String>, _>>()?;
    ids.sort();
    Ok(ids)
}

/// `ids` as the search index has them, in order.
pub(super) fn in_order<const N: usize>(ids: [EntityId; N]) -> Vec<String> {
    let mut ids: Vec<String> = ids.iter().map(EntityId::to_base64).collect();
    ids.sort();
    ids
}

/// Where a test stands as a record is read. Its version was read before either.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Moment {
    BeforeTheFields,
    AfterTheFields,
}

/// What comes of a reading that a test stood in.
pub(super) enum Then {
    GoesOn,
    /// It ends in an error of the record's own.
    IsNotRead,
}

/// How a reading fails.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Fails {
    /// It ends in an error of the record's own.
    ForItself,
    NeverEnds,
    Panics,
}

/// Something that is so once a test has said it, and that the worker can be kept waiting for.
#[derive(Clone, Default)]
pub(super) struct Gate(Arc<AtomicBool>);

impl Gate {
    pub(super) fn open(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    pub(super) fn is_open(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }

    pub(super) async fn opens(&self) {
        until("a test opens it", || self.is_open()).await;
    }

    /// Holds the thread it is called on, which is none of the runtime's, until it is open.
    pub(super) fn holds_the_thread(&self) {
        let deadline = Instant::now() + MINUTE;
        while !self.is_open() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

/// A disk that is full while a test says so, and otherwise has more room than anyone asks for.
#[derive(Clone, Default)]
pub(super) struct Disk {
    is_full: Arc<AtomicBool>,
    found_full: Arc<AtomicUsize>,
}

impl Disk {
    pub(super) fn is_full(&self, is_full: bool) {
        self.is_full.store(is_full, Ordering::SeqCst);
    }

    /// How often it was looked at while it was full.
    pub(super) fn found_full(&self) -> usize {
        self.found_full.load(Ordering::SeqCst)
    }

    pub(super) fn free(&self) -> FreeSpace {
        let Disk { is_full, found_full } = self.clone();
        Box::new(move |_| {
            if !is_full.load(Ordering::SeqCst) {
                return Ok(u64::MAX);
            }
            found_full.fetch_add(1, Ordering::SeqCst);
            Ok(0)
        })
    }
}

type Acting = Pin<Box<dyn Future<Output = Then> + Send>>;
/// Where a test stands as a query of search's own is read again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MomentOfATry {
    Begins,
    HasRead,
}

type Tries = dyn Fn(MomentOfATry) -> Pin<Box<dyn Future<Output = ()> + Send>> + Send + Sync;
type Lists = dyn Fn(SearchedQuery) -> bool + Send + Sync;
type Act = dyn Fn(Moment, SearchedId) -> Acting + Send + Sync;

/// Reads from the standing queries as the daemon does, and lets a test act between the steps.
pub(super) struct ReadsBetween {
    reads: FromStandingQueries,
    /// The record whose version was read last, which is the next to be read.
    begun: Mutex<Option<SearchedId>>,
    /// What was asked of it, in order.
    pub(super) seen: Arc<Mutex<Vec<Seen>>>,
    /// Called on the worker's thread as the ids of a query are asked for, and says whether they are given.
    pub(super) lists: Box<Lists>,
    /// Waited for in the task that reads a query again, before and after it does.
    pub(super) tries: Arc<Tries>,
    act: Arc<Act>,
}

/// What the worker asked of what reads the records.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Seen {
    /// The ids of a whole query, which a sweep alone asks for.
    Listed(SearchedQuery),
    Read(SearchedId),
}

impl ReadsBetween {
    fn sees(&self, seen: Seen) {
        self.seen.lock().expect("no test panics with it").push(seen);
    }
}

impl ReadsRecords for ReadsBetween {
    fn is_whole(&self, of: SearchedQuery) -> bool {
        self.reads.is_whole(of)
    }

    fn all(&self, of: SearchedQuery) -> Result<Vec<EntityId>, NotHeld> {
        self.sees(Seen::Listed(of));
        if !(self.lists)(of) {
            return Err(NotHeld(of));
        }
        self.reads.all(of)
    }

    fn at_version(&self, id: SearchedId) -> Option<Begun> {
        *self.begun.lock().expect("no test panics with it") = Some(id);
        self.reads.at_version(id)
    }

    async fn read(&self, begun: Begun) -> Result<HandedIn, NotRead> {
        let id = self.begun.lock().expect("no test panics with it").expect("its version is read first");
        self.sees(Seen::Read(id));
        if let Then::IsNotRead = (self.act)(Moment::BeforeTheFields, id).await {
            return Err(NotRead::Value { record: id.id, part: "the title", fault: "a test says so" });
        }
        let read = self.reads.read(begun).await;
        (self.act)(Moment::AfterTheFields, id).await;
        read
    }

    fn read_again(
        &self,
        of: OwnQuery,
        heard: &Arc<Heard>,
    ) -> impl Future<Output = Result<ReadAgain, RetrievalError>> + Send + 'static {
        let (again, tries) = (self.reads.read_again(of, heard), Arc::clone(&self.tries));
        async move {
            tries(MomentOfATry::Begins).await;
            let read = again.await;
            tries(MomentOfATry::HasRead).await;
            read
        }
    }

    fn takes(&mut self, again: ReadAgain) -> Option<SubscriptionGuard> {
        self.reads.takes(again)
    }
}

/// Waits until `is_so`, and fails with `what` when it is not within a minute.
pub(super) async fn until(what: &str, mut is_so: impl FnMut() -> bool) {
    let deadline = Instant::now() + MINUTE;
    while !is_so() {
        assert!(Instant::now() < deadline, "{what}");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

/// How many sweeps began, as what was `seen` of them tells.
pub(super) fn sweeps(seen: &Mutex<Vec<Seen>>) -> usize {
    how_often(seen, Seen::Listed(SearchedQuery::ALL[0]))
}

/// How often `what` was asked.
pub(super) fn how_often(seen: &Mutex<Vec<Seen>>, what: Seen) -> usize {
    seen.lock().expect("no test panics with it").iter().filter(|seen| **seen == what).count()
}
