//! What stands in the database beside each vector: the record's id, the hash of its text, its project, its kind,
//! whether it has a vector, and its project and kind joined as one fact. No text of a record stands there.
//!
//! **Why the joined fact.** Asked for a kind within a project by two conditions, the database goes through all
//! points of the one and checks each for the other, so that the work grows with the store though few vectors are
//! compared. By one fact that holds both it goes through that set alone. The fact is this module's own: the
//! contract knows a project and a kind. It is there from the first put, since the database takes a point that
//! gets it later out of its graph.

use fwd_core::search_contract::bounds::SearchedKind;
use fwd_core::search_contract::modules::embedded_text::TextHash;
use fwd_core::search_contract::modules::vector_index::VectorFacts;
use qdrant_edge::external::serde_json::{Map, Value};
use qdrant_edge::{JsonPath, OperationError, OperationResult, Payload};

pub(crate) const PROJECT: &str = "project";
pub(crate) const KIND: &str = "kind";
pub(crate) const PROJECT_AND_KIND: &str = "project_and_kind";
const RECORD: &str = "record";
const TEXT_HASH: &str = "text_hash";
const HAS_VECTOR: &str = "has_vector";

/// A fact's name as the database takes it.
pub(crate) fn path(fact: &str) -> OperationResult<JsonPath> {
    fact.parse().map_err(|()| OperationError::service_error_light(format!("{fact} names no fact")))
}

/// The project and the kind of a record as one value. No word for a kind holds a slash, so no two pairs share one.
pub(crate) fn project_and_kind(project: &str, kind: SearchedKind) -> String {
    format!("{project}/{}", kind.word())
}

/// The facts that a search is narrowed by, which are all that a change of facts writes. A put takes them from here
/// too, so none is ever written without the others.
pub(crate) fn narrowed_by(project: &str, kind: SearchedKind) -> Map<String, Value> {
    Map::from_iter([
        (PROJECT.to_owned(), project.into()),
        (KIND.to_owned(), kind.word().into()),
        (PROJECT_AND_KIND.to_owned(), project_and_kind(project, kind).into()),
    ])
}

/// Everything that stands beside the vector of a record, or in place of one.
pub(crate) fn beside(facts: &VectorFacts, has_vector: bool) -> Map<String, Value> {
    let mut all = narrowed_by(&facts.project, facts.kind);
    all.insert(RECORD.to_owned(), facts.record.as_str().into());
    all.insert(TEXT_HASH.to_owned(), in_figures(&facts.text_hash).into());
    all.insert(HAS_VECTOR.to_owned(), has_vector.into());
    all
}

/// Reads back what [`beside`] wrote, and whether the record has a vector. Facts that it would not have written are
/// an error and never passed over: a record that is left out of the count of what is held could be compared all
/// the same.
pub(crate) fn read(written: &Payload) -> Result<(VectorFacts, bool), Damaged> {
    let word = |fact: &'static str| written.0.get(fact).and_then(Value::as_str).ok_or(Damaged(fact));
    let facts = VectorFacts {
        record: word(RECORD)?.to_owned(),
        text_hash: from_figures(word(TEXT_HASH)?).ok_or(Damaged(TEXT_HASH))?,
        project: word(PROJECT)?.to_owned(),
        kind: SearchedKind::of_word(word(KIND)?).ok_or(Damaged(KIND))?,
    };
    if word(PROJECT_AND_KIND)? != project_and_kind(&facts.project, facts.kind) {
        return Err(Damaged(PROJECT_AND_KIND));
    }
    let has_vector = written.0.get(HAS_VECTOR).and_then(Value::as_bool).ok_or(Damaged(HAS_VECTOR))?;
    Ok((facts, has_vector))
}

/// Which fact of a point is missing, or is not one that this module writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("a record is held whose {0} is missing or damaged")]
pub(crate) struct Damaged(pub &'static str);

fn in_figures(hash: &TextHash) -> String {
    hash.0.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn from_figures(written: &str) -> Option<TextHash> {
    let mut hash = TextHash([0; 32]);
    for (at, byte) in hash.0.iter_mut().enumerate() {
        *byte = u8::from_str_radix(written.get(2 * at..2 * at + 2)?, 16).ok()?;
    }
    // A longer text, or one with a sign among its figures, is none that was written here.
    (in_figures(&hash) == written).then_some(hash)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a_record(kind: SearchedKind) -> VectorFacts {
        let text_hash = TextHash(std::array::from_fn(|at| at as u8 * 8));
        VectorFacts { record: "record-a".to_owned(), text_hash, project: "project-a".to_owned(), kind }
    }

    #[test]
    fn what_is_written_beside_a_vector_is_read_back_for_every_kind() {
        for kind in SearchedKind::ALL {
            for has_vector in [true, false] {
                let facts = a_record(kind);
                assert_eq!(read(&Payload(beside(&facts, has_vector))), Ok((facts, has_vector)));
            }
        }
    }

    #[test]
    fn a_point_that_lacks_a_fact_or_has_a_damaged_one_is_an_error_that_names_it() {
        let whole = beside(&a_record(SearchedKind::Task), true);
        for fact in [RECORD, TEXT_HASH, PROJECT, KIND, HAS_VECTOR, PROJECT_AND_KIND] {
            let mut without = whole.clone();
            without.remove(fact);
            assert_eq!(read(&Payload(without)), Err(Damaged(fact)));
        }
        let hash = in_figures(&a_record(SearchedKind::Task).text_hash);
        for (fact, damaged) in [
            // Another project's, as when a change had written the project and not this.
            (PROJECT_AND_KIND, "project-b/task".to_owned()),
            (KIND, "a-kind-of-its-own".to_owned()),
            (TEXT_HASH, hash[2..].to_owned()),
            (TEXT_HASH, format!("{hash}00")),
            (TEXT_HASH, hash.replacen("00", "+0", 1)),
        ] {
            let mut with = whole.clone();
            with.insert(fact.to_owned(), damaged.into());
            assert_eq!(read(&Payload(with)), Err(Damaged(fact)));
        }
    }
}
