//! The contract of an embedding model.

use super::embedded_text;
use std::error::Error;
use std::fmt;

/// Makes vectors from texts. One module for each model.
///
/// It runs on this machine: a module that sends a record's text or a query anywhere else does not
/// keep this contract. No call asks a module whether it does, since the answer could only be taken on
/// trust.
///
/// A module gives back plain numbers. Whoever calls it checks them, and brings them to length one, before
/// anything is done with them.
///
/// A model can fail to give numbers for one text, with values among them that are infinite or no number
/// at all, and give sound ones for the same text by itself. A module gives such a list back as it is, in
/// its place among the others, and an error only when it has no lists to give. Whoever calls it tries the
/// text once more by itself, and refuses that text a vector, and no other, when that fails as well.
pub trait Embedder {
    /// Which model this is, by which its vectors are told from another's.
    fn fingerprint(&self) -> &Fingerprint;

    /// The numbers of each text, in the order of `texts`, which are none of them empty.
    fn embed_records(&mut self, texts: &[&str]) -> Result<Vec<Vec<f32>>, EmbedError>;

    /// The numbers of a query. It is a call of its own because some models want words of their own in
    /// front of a query and none in front of a record. Those words are the module's business.
    fn embed_query(&mut self, query: &str) -> Result<Vec<f32>, EmbedError>;
}

/// What made a vector. The numbers of two models compare as noise, with nothing to show for it, so
/// every vector is held and asked for under the fingerprint of what made it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fingerprint {
    /// The model's name.
    pub model: String,
    /// Which revision of its files.
    pub revision: String,
    /// How many numbers it gives for a text.
    pub numbers: usize,
    /// The version of the recipe by which a record's text was made.
    pub recipe: u32,
}

impl Fingerprint {
    /// The fingerprint of a model as it embeds now, by this build's recipe of a record's text. A
    /// module need not know that there is one.
    pub fn of_model(model: &str, revision: &str, numbers: usize) -> Fingerprint {
        Fingerprint { model: model.to_owned(), revision: revision.to_owned(), numbers, recipe: embedded_text::RECIPE }
    }
}

impl fmt::Display for Fingerprint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} at {}, {} numbers, recipe {}", self.model, self.revision, self.numbers, self.recipe)
    }
}

/// Why a model made no vectors, as a sentence a person can act on.
#[derive(Debug, thiserror::Error)]
#[error("{what}")]
pub struct EmbedError {
    what: String,
    /// The module's own error, whose type its caller need not know.
    #[source]
    cause: Option<Box<dyn Error + Send + Sync>>,
}

impl EmbedError {
    pub fn new(what: impl Into<String>) -> EmbedError {
        EmbedError { what: what.into(), cause: None }
    }

    /// The same error, with what the module met as its cause.
    pub fn caused_by(self, cause: impl Into<Box<dyn Error + Send + Sync>>) -> EmbedError {
        EmbedError { cause: Some(cause.into()), ..self }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_models_vectors_of_texts_made_by_another_recipe_are_another_fingerprints() {
        let now = Fingerprint::of_model("counts", "1", 8);
        assert_eq!(now.recipe, embedded_text::RECIPE);
        assert_ne!(now, Fingerprint { recipe: embedded_text::RECIPE + 1, ..now.clone() });
    }
}
