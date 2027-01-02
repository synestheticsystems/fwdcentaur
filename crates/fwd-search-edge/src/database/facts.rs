//! What stands in the database beside each vector: its project, its kind, and the two joined as one fact. By these a
//! search is narrowed, and nothing else of a record stands there. Which record a vector is of is told by its number, in
//! the list that the index keeps of its own (`vector_index/held.rs`), which alone has the records that have no vector.
//!
//! **Why the joined fact.** Asked for a kind within a project by two conditions, the database goes through all
//! points of the one and checks each for the other, so that the work grows with the store though few vectors are
//! compared. By one fact that holds both it goes through that set alone. The fact is this crate's own: the
//! contract knows a project and a kind. It is there from the first put, since the database takes a point that
//! gets it later out of its graph.

use fwd_core::search_contract::bounds::SearchedKind;
use qdrant_edge::external::serde_json::{Map, Value};
use qdrant_edge::{JsonPath, OperationError, OperationResult};

pub(crate) const PROJECT: &str = "project";
pub(crate) const KIND: &str = "kind";
pub(crate) const PROJECT_AND_KIND: &str = "project_and_kind";

/// A fact's name as the database takes it.
pub(crate) fn path(fact: &str) -> OperationResult<JsonPath> {
    fact.parse().map_err(|()| OperationError::service_error_light(format!("{fact} names no fact")))
}

/// The project and the kind of a record as one value. No word for a kind holds a slash, so no two pairs share one.
pub(crate) fn project_and_kind(project: &str, kind: SearchedKind) -> String {
    format!("{project}/{}", kind.word())
}

/// The facts beside a record's vector as the database holds them. A put and a change of facts both take them from here,
/// so none is ever written without the others.
pub(crate) fn narrowed_by(project: &str, kind: SearchedKind) -> Map<String, Value> {
    Map::from_iter([
        (PROJECT.to_owned(), project.into()),
        (KIND.to_owned(), kind.word().into()),
        (PROJECT_AND_KIND.to_owned(), project_and_kind(project, kind).into()),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use qdrant_edge::external::serde_json::json;

    #[test]
    fn the_project_the_kind_and_the_two_joined_stand_beside_a_vector_and_nothing_else() {
        let facts = Value::Object(narrowed_by("project-a", SearchedKind::Task));
        assert_eq!(facts, json!({"project": "project-a", "kind": "task", "project_and_kind": "project-a/task"}));
    }
}
