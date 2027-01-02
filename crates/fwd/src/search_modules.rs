//! The embedding model whose vectors fwd keeps, and which of the two modules of search by likeness, an embedding
//! model and a vector index, this build holds. The rest of the program knows the two by the contracts they keep
//! (`fwd_core::search_contract`), and names them nowhere else.
//!
//! A build without the model names it too, since the table that keeps the vectors is opened by its name
//! (`fwd_search::likeness::vector_table`).

use fwd_core::search_contract::modules::embedder::Fingerprint;
use fwd_search::likeness::vector_table::{ModelInOrder, OpenedBy};

/// The model whose vectors the table is kept for, with its place among those that fwd has had.
///
/// The place goes up by one with each change of what is in the fingerprint: the model, its revision, how many
/// numbers it gives, and the recipe by which a record's text is made for it. By the place alone a build knows an
/// earlier model's vectors, which it empties, from a later one's, which it leaves.
pub(crate) fn embedding_model() -> ModelInOrder {
    let fingerprint =
        Fingerprint::of_model("Qwen/Qwen3-Embedding-0.6B", "97b0c614be4d77ee51c0cef4e5f07c00f9eb65b3", 1_024);
    ModelInOrder { fingerprint, ordinal: 1 }
}

/// This build has no model, and opens the table as one that has none. As one that has the model it would empty a
/// table of an earlier model, and every record would then wait for vectors that it cannot make.
pub(crate) const TABLE_OPENED_BY: OpenedBy = OpenedBy::ABuildWithoutAModel;

/// The embedding model that this build holds, by name.
pub(crate) const EMBEDDER: Option<&str> = None;

/// The vector index that this build holds, by name.
pub(crate) const VECTOR_INDEX: Option<&str> = None;

#[cfg(test)]
mod tests {
    use super::*;

    /// Every fingerprint that fwd has kept vectors under, each with its place, the present one last.
    ///
    /// When this fails because the model or `embedded_text::RECIPE` changed, add a line with the new
    /// fingerprint and the next number, and give `embedding_model` that number. Change no line that stands: there
    /// are tables made under it. Under the old number a build would refuse its own table, since nothing would say
    /// which of the two fingerprints is the later.
    #[test]
    fn a_changed_model_or_recipe_has_the_next_place_in_the_order() {
        let had: [(&str, &str, usize, u32, u32); 1] =
            [("Qwen/Qwen3-Embedding-0.6B", "97b0c614be4d77ee51c0cef4e5f07c00f9eb65b3", 1_024, 1, 1)];
        let had = had.map(|(model, revision, numbers, recipe, ordinal)| ModelInOrder {
            fingerprint: Fingerprint { model: model.into(), revision: revision.into(), numbers, recipe },
            ordinal,
        });
        assert_eq!(had.last(), Some(&embedding_model()));
        for (at, ModelInOrder { fingerprint, ordinal }) in had.iter().enumerate() {
            assert_eq!(*ordinal as usize, at + 1, "{fingerprint}");
            assert!(had[..at].iter().all(|earlier| earlier.fingerprint != *fingerprint), "{fingerprint} stands twice");
        }
    }
}
