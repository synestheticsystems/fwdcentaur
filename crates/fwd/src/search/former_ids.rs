//! The ids that records had before they were renumbered, as far as a query names one.
//!
//! Texts that were written before a renumbering hold the former ids, and people still search by them. The search index
//! knows only the ids of now, so they are looked up in the store, and the crate is handed what each names.

use anyhow::{Context, Result};
use fwd_core::former_ids::FormerIds;
use fwd_core::project_graph::ProjectGraph;
use fwd_search::search::candidates::starts_of_ids;
use std::collections::BTreeMap;
use tokio::task::JoinSet;

/// Each word of `query` that starts the former ids of one record, of whichever project, with the id that record has
/// now. A word that starts those of several records names none of them, and is a word to look for as any other.
///
/// Only the former ids are read, and whether an id of now starts with the word is the search's to see. An ordinary
/// word of six letters may start an id too, so each costs a read, and they are made together. One that fails is an
/// error: a word that could not be looked up is not one that names nothing. So a query that is longer than a search
/// takes is refused before it comes here.
pub(super) async fn formerly(graph: &ProjectGraph, query: &str) -> Result<Vec<(String, String)>> {
    let mut reads = JoinSet::new();
    for (place, start) in starts_of_ids(query).into_iter().enumerate() {
        let (graph, start) = (graph.clone(), start.to_owned());
        reads.spawn(async move { (place, graph.former_ids_starting(&start).await, start) });
    }
    // The reads end in any order, and what they found is given in the order of the query.
    let mut found = BTreeMap::new();
    while let Some(read) = reads.join_next().await {
        let (place, former, start) = read.context("a read of the former ids ended without an answer")?;
        let former = former.context("the former ids that a word of the query may start could not be read")?;
        if let Some(record) = the_one_named(&FormerIds::from_views(&former), &start) {
            found.insert(place, (start, record));
        }
    }
    Ok(found.into_values().collect())
}

/// The id of the one record whose former ids `start` starts, and none where it starts those of several, or none.
fn the_one_named(former: &FormerIds, start: &str) -> Option<String> {
    let mut records = former.starting(start).map(|(_, record)| record);
    let first = records.next()?;
    records.all(|another| another == first).then(|| first.to_base64())
}

#[cfg(test)]
mod tests;
