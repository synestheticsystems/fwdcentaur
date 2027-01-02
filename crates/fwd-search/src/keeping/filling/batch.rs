//! A batch on its way through an embedding model: the texts that go in, and the vectors that come out.

use super::FillingError;
use crate::likeness::embedding::{embed_records, NoVectors};
use fwd_core::search_contract::modules::embedded_text::{EmbeddedText, TextHash};
use fwd_core::search_contract::modules::embedder::{Embedder, Fingerprint};
use fwd_core::search_contract::modules::vector_index::{RecordVector, VectorFacts};

/// The texts of records that wait for a vector.
#[derive(Debug)]
pub struct Batch {
    pub(super) for_index_of: Fingerprint,
    pub(super) waiting: Vec<(VectorFacts, EmbeddedText)>,
}

/// The vectors a model made for a [`Batch`].
#[derive(Debug)]
pub struct MadeVectors {
    pub(super) made_by: Fingerprint,
    pub(super) vectors: Vec<RecordVector>,
    /// The records of the batch that have none, for whoever runs the model to tell of. As the vectors of the
    /// others are written, what these have of an older text goes ([`super::Filling::put`]), and nothing is said of
    /// it.
    pub refused: Vec<RefusedRecord>,
}

/// A record that a model gave no vector for that could be compared, and why. It goes on waiting, without the
/// vector of its text before.
#[derive(Debug)]
pub struct RefusedRecord {
    /// The record's id.
    pub record: String,
    /// The hash of the text that it was refused for. The record may have been edited while its batch was on its
    /// way, so by this it is seen whether it still waits with that very text ([`super::Filling::refuse`]).
    pub text_hash: TextHash,
    pub why: NoVectors,
}

impl Batch {
    /// The second step of a batch: `embedder` makes the vectors. It holds neither index, so records may
    /// be handed in meanwhile. An embedder of another model than the vector index is open for is
    /// refused before it is asked.
    ///
    /// An error is of the whole batch, and nothing came of it. A text that the model gave no numbers for
    /// is refused by itself.
    pub fn embed(self, embedder: &mut dyn Embedder) -> Result<MadeVectors, FillingError> {
        if *embedder.fingerprint() != self.for_index_of {
            let embedder = Box::new(embedder.fingerprint().clone());
            return Err(FillingError::AnotherModels { held: Box::new(self.for_index_of), embedder });
        }
        let mut made = MadeVectors { made_by: self.for_index_of, vectors: Vec::new(), refused: Vec::new() };
        if self.waiting.is_empty() {
            return Ok(made);
        }
        let texts: Vec<&str> = self.waiting.iter().map(|(_, text)| text.as_str()).collect();
        let vectors = embed_records(embedder, &texts)?;
        for ((facts, _), vector) in self.waiting.into_iter().zip(vectors) {
            match vector {
                Ok(vector) => made.vectors.push(RecordVector { facts, vector }),
                Err(why) => {
                    let VectorFacts { record, text_hash, .. } = facts;
                    made.refused.push(RefusedRecord { record, text_hash, why });
                }
            }
        }
        Ok(made)
    }
}
