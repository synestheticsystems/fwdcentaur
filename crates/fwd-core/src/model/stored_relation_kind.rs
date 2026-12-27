//! A relation's kind as a store holds it. Builds of fwd differ in the kinds they know, and a build may
//! be started on a store in which another wrote, so whatever must answer for every relation it meets
//! reads the kind here ([`RelationView::stored_kind`]), as one this build knows, as the word of one it
//! does not, or, where it is neither, as the error it is. A read that goes by the kinds it names, as the
//! page's do, may read `kind()` and skip a relation whose kind does not read. A relation of a kind this
//! build does not know means something this build cannot say: a read that lists relations passes over it
//! and says so ([`RelationsOfUnknownKinds`]), whatever names it names it as what it is
//! ([`StoredRelationKind::relation_named`]), and no write of this build changes it
//! ([`RelationView::kind_for_a_change`]).

use super::{Relation, RelationKind, RelationView};
use ankurah::core::schema::StructPropertyExt;
use ankurah::property::{PropertyAccessError, PropertyError};
use ankurah::{BaseComponent, EntityId, Property, Value, View};
use std::collections::{BTreeMap, BTreeSet};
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

/// Why this build does not change a relation.
#[derive(Debug, thiserror::Error)]
pub enum ChangeRefused {
    #[error("refused: the relation {relation} is of a kind this build does not know, `{word}`, and this build changes no such relation")]
    UnknownKind { relation: EntityId, word: String },
    #[error("refused: the kind of the relation {relation} cannot be read, and this build changes no such relation")]
    KindNotRead { relation: EntityId, source: Box<PropertyAccessError> },
}

impl ChangeRefused {
    pub(crate) fn kind_not_read(relation: &RelationView, source: PropertyAccessError) -> ChangeRefused {
        ChangeRefused::KindNotRead { relation: relation.id(), source: Box::new(source) }
    }
}

impl RelationView {
    /// The relation's kind, whether or not this build knows it; an error where what is stored is no
    /// kind. `kind()` is for a relation that a selection by its kind found; and a read that goes by the
    /// kinds it names, as the page's do, may read `kind()` and skip a relation whose kind does not read.
    pub fn stored_kind(&self) -> Result<StoredRelationKind, PropertyAccessError> {
        self.track();
        let kind = Relation::descriptor().field_by_name("kind").expect("a relation has a kind");
        kind.read(self.entity())
    }

    /// The relation's kind, for a write that changes the relation: refused where this build does not
    /// know the kind, since what the change would mean for such a relation, it cannot tell, and where
    /// what is stored is no kind.
    pub fn kind_for_a_change(&self) -> Result<RelationKind, ChangeRefused> {
        match self.stored_kind().map_err(|e| ChangeRefused::kind_not_read(self, e))? {
            StoredRelationKind::Known(kind) => Ok(kind),
            StoredRelationKind::Unknown(word) => Err(ChangeRefused::UnknownKind { relation: self.id(), word }),
        }
    }
}

/// The relations of kinds this build does not know that a read passed over, or that keep a write from
/// being made: each once, by the word of its kind.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RelationsOfUnknownKinds(BTreeMap<String, BTreeSet<EntityId>>);

impl RelationsOfUnknownKinds {
    /// Counts `relation` here where this build does not know its kind, and answers whether it did.
    pub fn count_if_unknown(&mut self, relation: &RelationView) -> Result<bool, PropertyAccessError> {
        match relation.stored_kind()? {
            StoredRelationKind::Known(_) => Ok(false),
            StoredRelationKind::Unknown(word) => {
                self.0.entry(word).or_default().insert(relation.id());
                Ok(true)
            }
        }
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// How many relations there are, of every word.
    pub fn count(&self) -> usize {
        self.0.values().map(BTreeSet::len).sum()
    }

    /// Each word and how many relations have it, the words in alphabetical order.
    pub fn by_word(&self) -> impl Iterator<Item = (&str, usize)> {
        self.0.iter().map(|(word, relations)| (word.as_str(), relations.len()))
    }
}

/// `3 relations of kinds this build does not know: borrowed_from 1, seconded_by 2`.
impl fmt::Display for RelationsOfUnknownKinds {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let relations = if self.count() == 1 { "relation" } else { "relations" };
        let kinds = if self.0.len() == 1 { "a kind" } else { "kinds" };
        let words: Vec<String> = self.by_word().map(|(word, n)| format!("{word} {n}")).collect();
        write!(f, "{} {relations} of {kinds} this build does not know: {}", self.count(), words.join(", "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use strum::IntoEnumIterator;

    fn read(word: &str) -> Result<StoredRelationKind, PropertyError> {
        StoredRelationKind::from_value(Some(Value::String(word.into())))
    }

    #[test]
    fn the_word_of_every_kind_this_build_knows_is_well_formed_and_reads_as_that_kind() {
        for kind in RelationKind::iter() {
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

    #[test]
    fn unknown_kinds_are_said_with_their_numbers_in_alphabetical_order() {
        let relations = |n: usize| (0..n).map(|_| EntityId::random()).collect::<BTreeSet<_>>();
        let counted = |words: &[(&str, usize)]| {
            RelationsOfUnknownKinds(words.iter().map(|(word, n)| (word.to_string(), relations(*n))).collect())
                .to_string()
        };
        assert_eq!(
            counted(&[("seconded_by", 2), ("borrowed_from", 1)]),
            "3 relations of kinds this build does not know: borrowed_from 1, seconded_by 2"
        );
        assert_eq!(counted(&[("seconded_by", 2)]), "2 relations of a kind this build does not know: seconded_by 2");
        assert_eq!(counted(&[("seconded_by", 1)]), "1 relation of a kind this build does not know: seconded_by 1");
    }
}
