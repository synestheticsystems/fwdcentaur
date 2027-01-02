//! What an embedding model (`embedder`) and a vector index (`vector_index`) are each held to, with what passes between
//! them: the text that a model is given of a record (`embedded_text`), and the vector it makes of it (`vector`).

pub mod embedded_text;
pub mod embedder;
pub mod vector;
pub mod vector_index;
