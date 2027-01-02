//! The few of a message's words that a line has room for.

use super::phrases::on_one_line;
use crate::keeping::search_index::{ExcerptError, Excerpts};

/// How many words of a message a line has at the most.
const WORDS: usize = 12;

/// At most twelve words of `text`, on one line: those around the ones it holds of `words_asked`, and its
/// opening twelve when it holds none.
pub(super) fn of(excerpts: &Excerpts, text: &str, words_asked: Option<&str>) -> Result<String, ExcerptError> {
    let around = match words_asked {
        Some(words_asked) => excerpts.around(text, words_asked, WORDS)?,
        None => None,
    };
    Ok(around.map_or_else(|| opening(text), |around| on_one_line(&around)))
}

fn opening(text: &str) -> String {
    let mut words = text.split_whitespace();
    let mut opening = words.by_ref().take(WORDS).collect::<Vec<_>>().join(" ");
    if words.next().is_some() {
        opening.push('…');
    }
    opening
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keeping::search_index::made_up::Tested;

    #[test]
    fn an_excerpt_is_twelve_words_around_those_asked_for_or_the_opening_twelve() -> Tested {
        let excerpts = Excerpts::new()?;
        let text = "one two three four five six seven eight nine ten\neleven twelve thirteen fourteen the lanterns were counted and seven of them were dark at last";
        let around = of(&excerpts, text, Some(r#""lantern" OR "dark""#))?;
        assert_eq!(around, "…the lanterns were counted and seven of them were dark at last");
        let opening = "one two three four five six seven eight nine ten eleven twelve…";
        assert_eq!(of(&excerpts, text, Some(r#""sails""#))?, opening);
        assert_eq!(of(&excerpts, text, None)?, opening);
        assert_eq!(of(&excerpts, "Seven were\n dark", Some(r#""dark""#))?, "Seven were dark");
        Ok(())
    }
}
