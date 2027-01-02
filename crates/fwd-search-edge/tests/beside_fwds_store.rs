//! fwd's own store and the vector index in one process: both are written to at once, closed and opened again.
//!
//! The index's database turns features on in crates that fwd's store is built on too. With it a JSON map keeps the
//! order it was filled in, where it is sorted without it, and fwd's store holds such maps. So a record has to come
//! back equal by value whatever that order was.
#![cfg(feature = "edge")]

use ankurah::policy::DEFAULT_CONTEXT;
use ankurah::property::Json;
use ankurah_commons::git::Repository;
use ankurah_storage_sqlite::SqliteStorageEngine;
use fwd_core::search_contract::bounds::{CandidateBounds, SearchReach, SearchedKind};
use fwd_core::search_contract::modules::embedded_text::TextHash;
use fwd_core::search_contract::modules::embedder::Fingerprint;
use fwd_core::search_contract::modules::vector::Vector;
use fwd_core::search_contract::modules::vector_index::{FillVectorIndex, NearestVectors, RecordVector, VectorFacts};
use fwd_search_edge::{open_anew, Opened};
use serde_json::{json, Value};
use std::error::Error;
use std::path::Path;

type Failure = Box<dyn Error + Send + Sync>;

/// How many records fwd's store is given.
const RECORDS: usize = 40;

/// How many vectors the index is given at a time, and how many times at the least: enough for a graph.
const AT_A_TIME: usize = 64;
const TIMES: usize = 6;

const NUMBERS: usize = 8;

fn made_by() -> Fingerprint {
    Fingerprint::of_model("made-up", "1", NUMBERS)
}

fn a_vector(place: usize) -> Result<Vector, Failure> {
    let (across, along) = ((place % 1_000) as f32 * 0.002).sin_cos();
    let numbers = (0..NUMBERS).map(|number| if number % 2 == 0 { along } else { across });
    Ok(Vector::of(numbers.collect())?.ok_or("its numbers are not all nothing")?)
}

fn a_row(place: usize) -> Result<RecordVector, Failure> {
    let facts = VectorFacts {
        record: format!("task-{place}"),
        text_hash: TextHash([7; 32]),
        project: "project-a".to_owned(),
        kind: SearchedKind::Task,
    };
    Ok(RecordVector { facts, vector: Some(a_vector(place)?) })
}

/// A map whose keys are handed in out of their order.
fn a_map(number: usize) -> Value {
    json!({ "zebra": number, "apple": { "y": [1, 2], "b": "two" }, "mango": null })
}

fn name(number: usize) -> String {
    format!("made-up-{number:02}")
}

/// Runs `work` on a runtime of its own, so that nothing of a store that was closed lives on when it is opened again.
fn on_a_runtime<T>(work: impl std::future::Future<Output = Result<T, Failure>>) -> Result<T, Failure> {
    tokio::runtime::Builder::new_multi_thread().enable_all().build()?.block_on(work)
}

fn write_to_fwds_store(store: &Path) -> Result<(), Failure> {
    on_a_runtime(async {
        let node = fwd_core::durable::open(SqliteStorageEngine::open(store).await?).await?;
        let context = node.context_async(DEFAULT_CONTEXT).await?;
        for number in 0..RECORDS {
            let trx = context.begin();
            trx.create(&Repository {
                name: name(number),
                remote_urls: Json::new(a_map(number)),
                default_branch: "main".into(),
            })
            .await?;
            trx.commit().await?;
        }
        Ok(())
    })
}

/// The name and the map of every record in fwd's store, by the name.
fn read_fwds_store(store: &Path) -> Result<Vec<(String, Value)>, Failure> {
    on_a_runtime(async {
        let node = fwd_core::durable::open(SqliteStorageEngine::open(store).await?).await?;
        let context = node.context_async(DEFAULT_CONTEXT).await?;
        let mut read = Vec::new();
        for repository in context.fetch::<Repository>("true").await? {
            read.push((repository.name()?, repository.remote_urls()?.0));
        }
        read.sort_by(|(a, _), (b, _)| a.cmp(b));
        Ok(read)
    })
}

/// Asks an index that holds so many `vectors`, whose answer has to be a whole list.
fn ask(asked: &impl NearestVectors, vectors: usize) -> Result<(), Failure> {
    let within = CandidateBounds { at_most: 10, ..CandidateBounds::of(SearchReach::of("project-a")) };
    let found = asked.nearest(&a_vector(0)?, &made_by(), within, &[])?;
    assert_eq!((found.candidates.len(), found.in_reach), (10, vectors));
    Ok(())
}

/// Fills, builds and asks the index for as long as `goes_on` says so, and gives how many vectors it then holds.
fn fill_and_ask(opened: &mut Opened, goes_on: impl Fn() -> bool) -> Result<usize, Failure> {
    let mut vectors = 0;
    while vectors < AT_A_TIME * TIMES || goes_on() {
        let rows: Vec<RecordVector> = (vectors..vectors + AT_A_TIME).map(a_row).collect::<Result<_, _>>()?;
        opened.filled.put(&rows)?;
        opened.filled.prepare()?;
        vectors += AT_A_TIME;
        ask(&opened.asked, vectors)?;
    }
    Ok(vectors)
}

#[test]
fn fwds_store_and_the_index_are_written_at_once_and_open_again_beside_each_other() -> Result<(), Failure> {
    let folder = tempfile::tempdir()?;
    let (store, index) = (folder.path().join("store.sqlite"), folder.path().join("index"));
    let mut opened = open_anew(&index, &made_by())?;
    let vectors = std::thread::scope(|threads| {
        let writes = threads.spawn(|| write_to_fwds_store(&store));
        let vectors = fill_and_ask(&mut opened, || !writes.is_finished())?;
        writes.join().expect("the thread that writes fwd's store does not panic")?;
        Ok::<usize, Failure>(vectors)
    })?;
    assert_eq!(opened.filled.held()?.len(), vectors);
    drop(opened);

    // An opening makes the index anew, so it holds nothing of what it held, and is filled again beside fwd's store.
    let mut opened = open_anew(&index, &made_by())?;
    assert_eq!(opened.filled.held()?, []);
    fill_and_ask(&mut opened, || false)?;
    let as_written: Vec<(String, Value)> = (0..RECORDS).map(|number| (name(number), a_map(number))).collect();
    assert_eq!(read_fwds_store(&store)?, as_written);
    ask(&opened.asked, AT_A_TIME * TIMES)
}
