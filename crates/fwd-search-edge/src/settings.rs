//! What the database is told of how it keeps vectors, links them and walks the links, each number with its reason.
//! With another number here a search compares more or finds less.

use crate::facts::{path, KIND, PROJECT, PROJECT_AND_KIND};
use fwd_core::search_contract::modules::vector_index::COMPARED_WHOLE_BELOW;
use qdrant_edge::{
    CreateIndex, Distance, EdgeConfig, EdgeConfigBuilder, EdgeOptimizersConfig, EdgeShard, EdgeVectorParamsBuilder,
    FieldIndexOperations, HnswIndexConfig, KeywordIndexParamsBuilder, OperationResult, PayloadFieldSchema,
    PayloadSchemaParams, UpdateOperation, DEFAULT_VECTOR_NAME,
};

/// How many near vectors each is linked to. With fewer a walk misses more of the nearest, and with more it
/// compares more at each step.
pub(crate) const LINKS: usize = 16;

/// How many of the best finds the walk keeps in hand that looks for a new vector's neighbours.
const WIDTH_WHILE_BUILDING: usize = 100;

/// Below what size the database scans a set by itself: never. It estimates the size of most sets from a sample,
/// and reads a set in each of its parts apart, so it would scan some that hold more than
/// [`COMPARED_WHOLE_BELOW`]. This module counts the set and says so itself where one is to be compared whole.
const SCANNED_UNASKED_BELOW: usize = 0;

/// How many parts with a graph it aims for. Each is walked by itself at the full width, so with more of them a
/// search compares more.
const PARTS: usize = 1;

/// One, so that a search runs on the thread that asks.
const SEARCH_THREADS: usize = 1;

/// How the links are walked where a set in reach is not compared whole.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Walk {
    /// How many of the best finds it keeps in hand. It ends when none that it looks at is nearer than those, so a wider
    /// walk finds more of the nearest and compares more. The database takes the number of candidates that are asked for
    /// where that is higher, and it never is: a list holds no more than `MOST_CANDIDATES`.
    pub width: usize,
    /// Whether it goes on through vectors that do not pass the filter, to those behind them that do.
    pub looks_past: bool,
}

/// For records of every kind, in every project and in one. Every link leads to a vector in reach, or stays within the
/// project, so nothing has to be looked past.
pub(crate) const WALK_FOR_EVERY_KIND: Walk = Walk { width: 50, looks_past: false };

/// For records of some kinds, in every project and in one. A kind has no links of its own, so the vectors of one can
/// lie behind those of another, where a walk that stays within the filter would not come.
pub(crate) const WALK_FOR_SOME_KINDS: Walk = Walk { width: 50, looks_past: true };

/// How large a share of the vectors a filter may let through for a walk to look past the others: any. The database
/// estimates that share, and would not look past them where it takes it for higher.
pub(crate) const LOOKS_PAST_UP_TO: f64 = 1.0;

/// The configuration of a store of vectors of `numbers` numbers each.
pub(crate) fn of_a_store(numbers: usize) -> EdgeConfig {
    let graph = HnswIndexConfig {
        m: LINKS,
        ef_construct: WIDTH_WHILE_BUILDING,
        full_scan_threshold: SCANNED_UNASKED_BELOW,
        ..Default::default()
    };
    let building = EdgeOptimizersConfig {
        default_segment_number: Some(PARTS),
        indexing_threshold: Some(kilobytes_of_a_graph(numbers)),
        ..Default::default()
    };
    EdgeConfigBuilder::new()
        // The dot product is the likeness of two vectors of length one, which all that come here are.
        .vector(DEFAULT_VECTOR_NAME, EdgeVectorParamsBuilder::new(numbers, Distance::Dot).build())
        .hnsw_config(graph)
        .optimizers(building)
        .max_search_threads(SEARCH_THREADS)
        .build()
}

/// From what size on vectors get a graph, in the kilobytes that the database takes it in: that of
/// [`COMPARED_WHOLE_BELOW`] vectors, since fewer are compared whole anyway.
fn kilobytes_of_a_graph(numbers: usize) -> usize {
    COMPARED_WHOLE_BELOW * numbers * size_of::<f32>() / 1024
}

/// Has the database index the facts that a search is narrowed by. A graph takes its links within a project from
/// the index of projects, so these stand before any graph is built.
pub(crate) fn index_facts(shard: &EdgeShard) -> OperationResult<()> {
    // Under a filter a walk goes on only through vectors that pass it, so one kept to a project needs links that
    // stay within the project. A walk for some kinds looks past the vectors in between instead, and by the joined
    // fact nothing is walked at all.
    for (fact, has_links) in [(PROJECT, true), (KIND, false), (PROJECT_AND_KIND, false)] {
        let keyword = KeywordIndexParamsBuilder::new().is_tenant(has_links).enable_hnsw(has_links).build();
        let index = CreateIndex {
            field_name: path(fact)?,
            field_schema: Some(PayloadFieldSchema::FieldParams(PayloadSchemaParams::Keyword(keyword))),
        };
        shard.update(UpdateOperation::FieldIndexOperation(FieldIndexOperations::CreateIndex(index)))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn as_many_vectors_get_a_graph_as_are_too_many_to_be_compared_whole_whatever_their_length() {
        for numbers in [8, 384, 1_024] {
            let bytes_of_one = numbers * 4;
            assert_eq!(kilobytes_of_a_graph(numbers) * 1024 / bytes_of_one, COMPARED_WHOLE_BELOW, "{numbers} numbers");
        }
    }
}
