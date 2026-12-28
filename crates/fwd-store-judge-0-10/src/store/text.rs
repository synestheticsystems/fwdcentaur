//! Collaborative text: one edit of a record's texts as the items it adds and the ranges it deletes,
//! and the texts that a run of edits gives.

mod edit;
mod plain;
mod replay;
#[cfg(test)]
mod writing;

pub use edit::{Edit, TextChange};
pub use replay::Texts;

/// Why a stored text cannot be read. No message says anything of the text.
#[derive(Debug, thiserror::Error)]
pub enum TextError {
    #[error("yrs does not read the edit")]
    Unreadable(#[from] yrs::encoding::read::Error),
    #[error("yrs does not apply the edit")]
    NotApplied(#[from] yrs::error::UpdateError),
    #[error("the plain encoding of the edit is not what it should be")]
    Encoding,
    #[error("an item of the edit holds content that is no text")]
    Content,
    #[error("a text stands under a key that is no id")]
    Key,
    #[error("the edit builds on one that is not there")]
    Pending,
}
