//! Why whoever holds the two modules has no records to give.

use crate::likeness::embedding::NoVectors;
use fwd_core::search_contract::likeness::LikenessOff;
use fwd_core::search_contract::modules::embedder::Fingerprint;
use fwd_core::search_contract::modules::vector_index::VectorIndexError;

/// Why an ask was not answered, as a sentence for the log of whoever holds the two modules. The sentence can be
/// a module's own, which can quote a record, so it stays there, and the search gets [`Self::word`].
#[derive(Debug, thiserror::Error)]
pub enum LikenessFailure {
    /// The vector index may not be asked yet, for the reason it gives.
    #[error("the vector index {0}")]
    NotReady(String),

    /// The vector index holds the vectors of another model than the one that made the query's.
    #[error("{}", the_two_models(.held, .query))]
    AnotherModels { held: Box<Fingerprint>, query: Box<Fingerprint> },

    /// The model gave nothing but zeros for the query, as for one without a word it knows.
    #[error("the embedding model made nothing of the query")]
    NoVectorForTheQuery,

    #[error(transparent)]
    EmbedderFailed(NoVectors),

    #[error(transparent)]
    VectorIndexFailed(VectorIndexError),
}

fn the_two_models(held: &Fingerprint, query: &Fingerprint) -> String {
    // Two of one model may differ in its revision, its numbers or the recipe of a record's text.
    let (held, query) = match held.model == query.model {
        true => (held.to_string(), query.to_string()),
        false => (held.model.clone(), query.model.clone()),
    };
    format!("the vector index holds the vectors of {held} and the query's is of {query}")
}

impl From<VectorIndexError> for LikenessFailure {
    fn from(error: VectorIndexError) -> LikenessFailure {
        match error {
            VectorIndexError::NotReady(why) => LikenessFailure::NotReady(why),
            VectorIndexError::AnotherModels { held, asked } => LikenessFailure::AnotherModels { held, query: asked },
            failed @ (VectorIndexError::NoRoom { .. }
            | VectorIndexError::RefusedByTheSystem { .. }
            | VectorIndexError::Failed { .. }) => LikenessFailure::VectorIndexFailed(failed),
        }
    }
}

impl LikenessFailure {
    /// The word that a search gets for it.
    pub fn word(&self) -> LikenessOff {
        match self {
            LikenessFailure::NotReady(_) => LikenessOff::VectorIndexNotReady,
            LikenessFailure::AnotherModels { .. } => LikenessOff::AnotherModelsVectors,
            LikenessFailure::NoVectorForTheQuery => LikenessOff::NoVectorForTheQuery,
            LikenessFailure::EmbedderFailed(_) => LikenessOff::EmbedderFailed,
            LikenessFailure::VectorIndexFailed(_) => LikenessOff::VectorIndexFailed,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fwd_core::search_contract::modules::embedder::EmbedError;

    #[test]
    fn each_failure_has_its_sentence_for_the_log_and_its_word_for_the_search() {
        let model = |model: &str| Box::new(Fingerprint::of_model(model, "1", 8));
        let by_recipe = |recipe| Box::new(Fingerprint { recipe, ..*model("old") });
        for (failure, sentence, word) in [
            (
                LikenessFailure::NotReady("has not been trained yet".into()),
                "the vector index has not been trained yet",
                LikenessOff::VectorIndexNotReady,
            ),
            (
                LikenessFailure::AnotherModels { held: model("old"), query: model("new") },
                "the vector index holds the vectors of old and the query's is of new",
                LikenessOff::AnotherModelsVectors,
            ),
            (
                LikenessFailure::AnotherModels { held: by_recipe(3), query: by_recipe(4) },
                "the vector index holds the vectors of old at 1, 8 numbers, recipe 3 and the query's is of old at 1, 8 numbers, recipe 4",
                LikenessOff::AnotherModelsVectors,
            ),
            (
                LikenessFailure::NoVectorForTheQuery,
                "the embedding model made nothing of the query",
                LikenessOff::NoVectorForTheQuery,
            ),
            (
                LikenessFailure::EmbedderFailed(EmbedError::new("the model stopped").into()),
                "the model stopped",
                LikenessOff::EmbedderFailed,
            ),
            (
                VectorIndexError::failed("the vector index could not be read", "gone").into(),
                "the vector index could not be read",
                LikenessOff::VectorIndexFailed,
            ),
            (
                VectorIndexError::refused_by_the_system("the vector index could not be read", "no right").into(),
                "the vector index could not be read, since the system refused it",
                LikenessOff::VectorIndexFailed,
            ),
            (
                VectorIndexError::no_room("the vector index could not be written", "a full disk").into(),
                "the vector index could not be written, since there is no room for it on the disk",
                LikenessOff::VectorIndexFailed,
            ),
        ] {
            assert_eq!(failure.to_string(), sentence);
            assert_eq!(failure.word(), word, "{sentence}");
        }
    }
}
