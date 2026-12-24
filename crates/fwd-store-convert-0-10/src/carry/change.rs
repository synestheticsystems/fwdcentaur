//! The changes that an event of Ankurah 0.10.2 holds, written: each a function of what it is given, so
//! that a second run writes the same bytes and gives every record and event the same id.

mod last_writer_wins;
mod rekeyed_text;
mod written_text;

pub use last_writer_wins::{entries_of, last_writer_wins, WriteError};
pub use rekeyed_text::{rekeyed, text_keys, TextError};
pub use written_text::{WrittenText, NEW_TEXT_WRITER};
