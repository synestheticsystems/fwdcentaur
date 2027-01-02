//! How search stands in a daemon, as its `/health` tells it, and how a command reads that.
//!
//! The words and the vectors stand apart, since search goes on by its words whatever becomes of the vectors. As
//! with the words alone (`words_state.rs`), nothing here names a record or a path, or quotes an error: whoever
//! asks a daemon how it is may be anyone, and the daemon's log has the whole sentence.

use super::words_state::WordsState;
use serde::{Deserialize, Deserializer, Serialize};

/// How search stands in a daemon that keeps it.
///
/// As in [`WordsState`], what may be none is read as none where it is missing, and a field that is not known is
/// passed over.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchHealth {
    pub words: WordsState,
    pub vectors: TableState,
    /// The embedding model that the daemon's build holds, by name, and none in a build without one.
    pub embedder: Option<String>,
    /// The vector index that the build holds, by name, and none in a build without one.
    pub vector_index: Option<String>,
}

/// How the table that keeps every vector stands. That it is open does not say that every record has a vector.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableState {
    pub level: TableLevel,
    /// Why it is closed, where it is.
    pub reason: Option<WhyTableClosed>,
}

/// Whether the table of vectors is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TableLevel {
    /// The daemon has not come to it yet.
    NotOpenYet,
    Open,
    /// It did not open, or was closed after an error of its own. The daemon goes on with the words, and tries the
    /// table again.
    Closed,
}

/// Why the table of vectors is closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WhyTableClosed {
    /// It holds the vectors of a model that nothing says is an earlier one than the build's.
    AnotherModelsVectors,
    /// A newer build of fwd laid it out.
    NewerLayout,
    /// The file is a database that is no table of vectors of fwd's.
    NotATable,
    Damaged,
    /// Another process fills it.
    Held,
    /// Something else kept it from being opened, or it failed while it was open.
    Failed,
}

/// What a daemon's health said of search, as a command reads it.
///
/// A command goes by a daemon's health to know whether the daemon answers at all, so reading this never fails:
/// a command would otherwise take a daemon of another build for none.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum SearchSaid {
    /// Nothing: the daemon is of a build that keeps no search index.
    #[default]
    NoField,
    /// Something that this build cannot read, a null among it: the daemon is of another build. It is neither a
    /// daemon that keeps none, nor one of which nothing is wrong.
    NotUnderstood,
    Stands(SearchHealth),
}

/// Reads the value of a field that is there. Whoever holds the field has it default where it is not.
impl<'de> Deserialize<'de> for SearchSaid {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<SearchSaid, D::Error> {
        let said = serde_json::Value::deserialize(deserializer)?;
        Ok(SearchHealth::deserialize(said).map_or(SearchSaid::NotUnderstood, SearchSaid::Stands))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::search_contract::health::words_state::{WhyNotLevel, WordsLevel};
    use serde_json::{json, Value};

    /// Words that are level, a table that `vectors` tells of, and a build that holds neither module.
    fn with_vectors(vectors: TableState) -> SearchHealth {
        let words = WordsState { level: WordsLevel::Current, reason: None, last_level_ms: Some(1_000), unreadable: 2 };
        SearchHealth { words, vectors, embedder: None, vector_index: None }
    }

    /// [`with_vectors`] as it is written, for a table that is open.
    fn written() -> Value {
        json!({
            "words": {"level": "current", "reason": null, "last_level_ms": 1_000, "unreadable": 2},
            "vectors": {"level": "open", "reason": null},
            "embedder": null,
            "vector_index": null,
        })
    }

    const OPEN: TableState = TableState { level: TableLevel::Open, reason: None };

    /// What stands under a field `search` as a daemon's health is read, and none for no field.
    fn read(search: Option<Value>) -> serde_json::Result<SearchSaid> {
        #[derive(Deserialize)]
        struct Health {
            #[serde(default)]
            search: SearchSaid,
        }
        let health = search.map_or_else(|| json!({}), |search| json!({ "search": search }));
        Ok(serde_json::from_value::<Health>(health)?.search)
    }

    #[test]
    fn each_state_of_the_table_is_written_and_read_by_its_fixed_words() -> serde_json::Result<()> {
        use WhyTableClosed::*;
        let closed = |why| TableState { level: TableLevel::Closed, reason: Some(why) };
        for (vectors, level, reason) in [
            (TableState { level: TableLevel::NotOpenYet, reason: None }, "not_open_yet", json!(null)),
            (OPEN, "open", json!(null)),
            (closed(AnotherModelsVectors), "closed", json!("another_models_vectors")),
            (closed(NewerLayout), "closed", json!("newer_layout")),
            (closed(NotATable), "closed", json!("not_a_table")),
            (closed(Damaged), "closed", json!("damaged")),
            (closed(Held), "closed", json!("held")),
            (closed(Failed), "closed", json!("failed")),
        ] {
            let search = with_vectors(vectors);
            let mut expected = written();
            expected["vectors"] = json!({"level": level, "reason": reason});
            assert_eq!(serde_json::to_value(&search)?, expected);
            assert_eq!(read(Some(expected))?, SearchSaid::Stands(search));
        }
        Ok(())
    }

    #[test]
    fn the_modules_of_a_build_are_told_by_name() -> serde_json::Result<()> {
        let search =
            SearchHealth { embedder: Some("counts".into()), vector_index: Some("scan".into()), ..with_vectors(OPEN) };
        let mut expected = written();
        (expected["embedder"], expected["vector_index"]) = (json!("counts"), json!("scan"));
        assert_eq!(serde_json::to_value(&search)?, expected);
        assert_eq!(read(Some(expected))?, SearchSaid::Stands(search));
        Ok(())
    }

    #[test]
    fn a_health_without_the_field_has_none_and_one_that_does_not_read_is_not_understood() -> serde_json::Result<()> {
        assert_eq!(read(None)?, SearchSaid::NoField);

        let but = |pointer: &str, value: Value| {
            let mut search = written();
            *search.pointer_mut(pointer).expect("a field of it") = value;
            search
        };
        let without = |part: &str, field: &str| {
            let mut search = written();
            let part = search.pointer_mut(part).and_then(Value::as_object_mut).expect("a part of it");
            part.remove(field).expect("a field of the part");
            search
        };
        for not_understood in [
            json!(null),
            json!("current"),
            json!({}),
            but("/words/level", json!("asleep")),
            but("/words/reason", json!("asleep")),
            but("/vectors/level", json!("asleep")),
            but("/vectors/reason", json!("asleep")),
            without("", "words"),
            without("", "vectors"),
            without("/words", "level"),
            without("/words", "unreadable"),
            without("/vectors", "level"),
        ] {
            let said = read(Some(not_understood.clone()))?;
            assert_eq!(said, SearchSaid::NotUnderstood, "{not_understood}");
        }
        Ok(())
    }

    #[test]
    fn what_may_be_none_may_be_missing_and_a_field_that_is_not_known_is_passed_over() -> serde_json::Result<()> {
        let search = json!({
            "words": {"level": "behind", "unreadable": 0, "new": true},
            "vectors": {"level": "open", "new": true},
            "new": {"level": "asleep"},
        });
        let words = WordsState { level: WordsLevel::Behind, reason: None, last_level_ms: None, unreadable: 0 };
        assert_eq!(read(Some(search))?, SearchSaid::Stands(SearchHealth { words, ..with_vectors(OPEN) }));
        Ok(())
    }

    #[test]
    fn a_daemon_whose_view_of_the_store_is_in_doubt_says_so_of_its_words() -> serde_json::Result<()> {
        let mut said = written();
        (said["words"]["level"], said["words"]["reason"]) = (json!("behind"), json!("view_in_doubt"));
        let SearchSaid::Stands(search) = read(Some(said))? else { panic!("it reads") };
        assert_eq!((search.words.level, search.words.reason), (WordsLevel::Behind, Some(WhyNotLevel::ViewInDoubt)));
        Ok(())
    }
}
