//! A relation's kind as a store holds it. Builds of fwd differ in the kinds they know, and a build may
//! be started on a store in which another wrote, so a relation's kind is read here, before anything
//! goes by it, as one this build knows, as the word of one it does not, or, where it is neither, as the
//! error it is. A relation of a kind this build does not know means something this
//! build cannot say: whatever names it names it as what it is ([`StoredRelationKind::relation_named`]).

use super::{Relation, RelationKind, RelationView};
use ankurah::core::schema::StructPropertyExt;
use ankurah::property::{PropertyAccessError, PropertyError};
use ankurah::{BaseComponent, Property, Value, View};
use std::fmt;

/// The kind of a stored relation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoredRelationKind {
    Known(RelationKind),
    /// A well-formed word ([`is_kind_word`]) that names no kind this build knows.
    Unknown(String),
}

/// The most characters the word of a kind has.
const LONGEST_KIND_WORD: usize = 64;

/// Whether `word` is formed as the word of a kind is, so that it may name a kind of another build:
/// lower-case ASCII letters, digits and underscores, a letter first, [`LONGEST_KIND_WORD`]
/// characters at most. Anything else names no kind of any build.
fn is_kind_word(word: &str) -> bool {
    word.starts_with(|c: char| c.is_ascii_lowercase())
        && word.len() <= LONGEST_KIND_WORD
        && word.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

impl StoredRelationKind {
    /// What a relation of this kind is called where it is named by its kind: `a depends_on relation`.
    pub fn relation_named(&self) -> String {
        match self {
            StoredRelationKind::Known(kind) => format!("a {kind} relation"),
            StoredRelationKind::Unknown(word) => format!("a relation of a kind this build does not know, `{word}`"),
        }
    }
}

/// The word the store holds.
impl fmt::Display for StoredRelationKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StoredRelationKind::Known(kind) => kind.fmt(f),
            StoredRelationKind::Unknown(word) => f.write_str(word),
        }
    }
}

/// Reads the property that [`Relation::kind`] declares, as `RelationKind` does but for a word of an
/// unknown kind, which `RelationKind` refuses: what is no kind fails with the error that one gives.
impl Property for StoredRelationKind {
    const VALUE_TYPE: &'static str = RelationKind::VALUE_TYPE;

    fn into_value(&self) -> Result<Option<Value>, PropertyError> {
        Ok(Some(Value::String(self.to_string())))
    }

    fn from_value(value: Option<Value>) -> Result<Self, PropertyError> {
        match value {
            Some(Value::String(word)) if is_kind_word(&word) && word.parse::<RelationKind>().is_err() => {
                Ok(StoredRelationKind::Unknown(word))
            }
            value => RelationKind::from_value(value).map(StoredRelationKind::Known),
        }
    }
}

impl RelationView {
    /// The relation's kind, of a kind this build knows or not; an error where what is stored is no
    /// kind. `kind()` is for a relation that a selection by its kind found.
    pub fn stored_kind(&self) -> Result<StoredRelationKind, PropertyAccessError> {
        self.track();
        let kind = Relation::descriptor().field_by_name("kind").expect("a relation has a kind");
        kind.read(self.entity())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::LINKED;

    fn read(word: &str) -> Result<StoredRelationKind, PropertyError> {
        StoredRelationKind::from_value(Some(Value::String(word.into())))
    }

    #[test]
    fn the_word_of_every_kind_this_build_knows_is_well_formed_and_reads_as_that_kind() {
        // `LINKED` holds every kind but these two.
        for kind in LINKED.iter().copied().chain([RelationKind::Mention, RelationKind::AssignedTo]) {
            let word = kind.to_string();
            assert!(is_kind_word(&word), "{word}");
            assert_eq!(read(&word).ok(), Some(StoredRelationKind::Known(kind)));
        }
    }

    #[test]
    fn a_well_formed_word_of_no_known_kind_is_kept_as_that_word() {
        let longest = format!("a{}", "b".repeat(63));
        for word in ["seconded_by", "borrowed_from", "x", "v2_of", &longest] {
            assert_eq!(read(word).ok(), Some(StoredRelationKind::Unknown(word.into())));
        }
    }

    /// What is no kind of any build fails with the error a kind this build reads alone gives for it.
    #[test]
    fn a_missing_kind_one_that_is_no_text_and_a_malformed_word_are_errors() {
        let too_long = "a".repeat(65);
        let malformed = ["", "Seconded_by", "seconded by", "seconded-by", "2nd", "_by", "agréé", &too_long];
        let texts = malformed.map(|word| Some(Value::String(word.into())));
        for value in texts.into_iter().chain([None, Some(Value::I64(3)), Some(Value::Bool(true))]) {
            let refused = StoredRelationKind::from_value(value.clone()).map_err(|e| e.to_string());
            let as_a_known_kind = RelationKind::from_value(value.clone()).map(|_| ()).map_err(|e| e.to_string());
            assert_eq!(refused.map(|_| ()), as_a_known_kind, "{value:?}");
            assert!(as_a_known_kind.is_err(), "{value:?}");
        }
    }
}
