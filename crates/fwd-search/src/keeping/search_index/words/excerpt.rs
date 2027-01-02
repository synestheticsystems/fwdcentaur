//! Finding the words of a query in one text, where the search found them in many.

use crate::keeping::search_index::file::TOKENIZER;
use rusqlite::{params, Connection, OptionalExtension};

/// Cuts texts around the words of a query. SQLite's full-text index finds those words in a text by the very
/// rules by which the search did, their other forms among them, so each text is handed to one in memory
/// that cuts words as the search index does and holds nothing else.
pub(crate) struct Excerpts {
    conn: Connection,
}

/// A text could not be cut around the words of a query.
#[derive(Debug, thiserror::Error)]
#[error("the words of a query could not be looked for in a text: {0}")]
pub struct ExcerptError(#[from] rusqlite::Error);

impl Excerpts {
    pub(crate) fn new() -> Result<Excerpts, ExcerptError> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch(&format!("CREATE VIRTUAL TABLE text USING fts5 (said, tokenize = '{TOKENIZER}')"))?;
        Ok(Excerpts { conn })
    }

    /// At most `most` words of `text`, those around the ones it holds of `words_asked`, and none when it
    /// holds none of them. `words_asked` are as a search asked them, in the full-text index's own language.
    pub(crate) fn around(&self, text: &str, words_asked: &str, most: usize) -> Result<Option<String>, ExcerptError> {
        self.conn.prepare_cached("DELETE FROM text")?.execute([])?;
        self.conn.prepare_cached("INSERT INTO text (said) VALUES (?1)")?.execute([text])?;
        let mut cut =
            self.conn.prepare_cached("SELECT snippet(text, 0, '', '', '…', ?2) FROM text WHERE text MATCH ?1")?;
        Ok(cut.query_row(params![words_asked, most as i64], |row| row.get(0)).optional()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keeping::search_index::made_up::{self, Tested};

    #[test]
    fn a_word_is_found_in_a_text_when_the_search_finds_it_there() -> Tested {
        let mut scratch = made_up::search_index()?;
        let text = "Le résumé of the lanterns counted";
        scratch.hand_in(&made_up::comment("comment-a", text))?;
        let excerpts = Excerpts::new()?;
        for (word, is_there) in
            [("resume", true), ("résumé", true), ("lantern", true), ("counting", true), ("sails", false)]
        {
            assert_eq!(!made_up::holding(&scratch, word)?.is_empty(), is_there, "{word}");
            assert_eq!(excerpts.around(text, &format!("\"{word}\""), 12)?.is_some(), is_there, "{word}");
        }
        Ok(())
    }
}
