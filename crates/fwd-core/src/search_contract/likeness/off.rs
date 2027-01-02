//! Why likeness brings nothing forward, as one word of a fixed list.

use serde::{Deserialize, Serialize};

/// Why a search has no records by likeness. That ends no search: the words of the query and what records are
/// tied to answer without it, and the searcher is told why.
///
/// It is a word and carries nothing else, since the sentence of an error can quote a record. Whoever keeps the
/// two modules logs the sentence and gives the word.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LikenessOff {
    // What whoever keeps the two modules answers.
    /// Its build has no embedding model.
    NoEmbedder,
    /// Its build has no vector index.
    NoVectorIndex,
    /// The files of the embedding model are not there, or fail their check.
    NoModelFiles,
    /// The embedding model is starting, also after it was ended, or it was ended while this search waited for
    /// its turn.
    EmbedderNotReady,
    /// The vector index may not be asked yet: at a start, or while it is brought back after a failure.
    VectorIndexNotReady,
    /// The fingerprints differ: the vectors that are held were made by another model than the one that would
    /// embed the query.
    AnotherModelsVectors,
    /// The numbers that the model gave for the query are all nothing.
    NoVectorForTheQuery,
    /// The search got no turn at the model in time, or as many wait for one as may.
    EmbedderBusy,
    /// The model failed, or what it gave cannot be compared.
    EmbedderFailed,
    /// The vector index failed as it was asked, or is given up until the daemon starts again.
    VectorIndexFailed,

    // What the search finds by itself where the daemon gave no answer. None of these is ever sent, so they can
    // be neither written nor read.
    /// The daemon is gone: nothing listens any more, the connection broke, or another daemon has taken its
    /// place.
    #[serde(skip)]
    DaemonGone,
    /// The daemon is of an older build, which does not know this ask.
    #[serde(skip)]
    NoSuchRoute,
    /// The daemon did not answer within the time that a search waits.
    #[serde(skip)]
    NoAnswerInTime,
    /// The daemon answers no ask of this process.
    #[serde(skip)]
    Refused,
    /// There was an answer, and it does not read, is too long, or does not fit the ask. The search keeps to
    /// every limit by itself, so the daemon goes by others.
    #[serde(skip)]
    NotUnderstood,
}
