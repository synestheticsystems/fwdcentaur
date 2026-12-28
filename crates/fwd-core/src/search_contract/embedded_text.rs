//! The one text an embedding model is given of a record, under a version.

use sha2::{Digest, Sha256};

/// The version of the recipe by which [`EmbeddedText::of`] makes a text. It is counted up with every
/// change to the recipe, and is part of a model's fingerprint, so that the vectors made from texts of
/// an older recipe are made anew.
pub const RECIPE: u32 = 1;

/// How many characters of one text a model is given at the most. A record's text is cut there. A query is not
/// cut but refused, since nothing would tell the searcher which of its words had no part in the answer.
pub const MOST_CHARACTERS: usize = 2_000;

/// What of a record is embedded: its title, a line break and the opening of its body. One without a
/// title gives its body alone.
///
/// Nothing else goes in. A record's project or scope would go stale there with nothing to tell of it,
/// and a decision's number means nothing to a model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmbeddedText(String);

impl EmbeddedText {
    /// The text of a record with this title and this body, by the recipe of version [`RECIPE`].
    pub fn of(title: &str, body: &str) -> EmbeddedText {
        // A body is made of several fields, and one that is empty leaves nothing but a line break.
        let (title, body) = (title.trim(), body.trim());
        let between = if title.is_empty() || body.is_empty() { "" } else { "\n" };
        EmbeddedText([title, between, body].into_iter().flat_map(str::chars).take(MOST_CHARACTERS).collect())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Whether it says nothing, so that no vector can be made from it.
    pub fn is_blank(&self) -> bool {
        self.0.is_empty()
    }

    pub fn hash(&self) -> TextHash {
        TextHash(Sha256::digest(&self.0).into())
    }
}

/// The hash of an embedded text. A vector is held beside the hash of the text it was made from, so
/// that the text need not be held to see that it changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextHash(pub [u8; 32]);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_is_a_title_a_line_break_and_the_opening_of_a_body() {
        assert_eq!(EmbeddedText::of("Count the lanterns", "At dusk").as_str(), "Count the lanterns\nAt dusk");
        assert_eq!(EmbeddedText::of("", "At dusk").as_str(), "At dusk");
        assert_eq!(EmbeddedText::of("Count the lanterns", "\n\n").as_str(), "Count the lanterns");
        assert_eq!(EmbeddedText::of("Count ", "\nAt dusk\n\nBy two\n").as_str(), "Count\nAt dusk\n\nBy two");
        assert!(EmbeddedText::of("", " \n").is_blank());
    }

    #[test]
    fn a_text_is_cut_at_two_thousand_characters_and_never_within_one() {
        let text = EmbeddedText::of("é", &"ü".repeat(5_000));
        assert_eq!(text.as_str(), format!("é\n{}", "ü".repeat(1_998)));
        assert_eq!(text.hash(), EmbeddedText::of("é", &"ü".repeat(1_998)).hash(), "what is cut off is not hashed");
        assert_ne!(text.hash(), EmbeddedText::of("é", &"ü".repeat(1_997)).hash());
    }
}
