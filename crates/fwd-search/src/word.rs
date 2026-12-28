//! What a word and an id are, where a text is read here and not by the full-text index.
//!
//! The full-text index cuts a record's title and body into words with its own tokenizer. A
//! record's text is read here for the decisions it names, and a query for the words it asks. A
//! word of a query is cut again by that tokenizer as it is asked, so what matters here is to end no
//! word where the tokenizer goes on. It goes on over letters, digits and the accents that follow a
//! letter as characters of their own, which is how macOS writes the name of a file. It goes on over
//! characters its tables do not know as well, a newer emoji among them, and that is not followed.
//!
//! A message names a thing by its full id, `[[<id>]]`, and an id has `-` and `_` in its alphabet, so
//! by the rule for words it would fall into pieces that say something else: `D7-...` a decision.
//! Both readers therefore take a full id for one, and for nothing else. The start of an id looks like
//! words, and a query takes one for an id once a record was found by it (`search/candidates/query.rs`).

/// What a text is made of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Part<'a> {
    Word(&'a str),
    /// The id of a record: a full one, or the start by which a query names it.
    Id(&'a str),
}

impl Part<'_> {
    /// The number of the decision it names, and none for an id, whatever it begins with.
    pub(crate) fn decision_number(self) -> Option<i64> {
        match self {
            Part::Word(word) => decision_number(word),
            Part::Id(_) => None,
        }
    }
}

/// How many characters a full id has: 32 bytes in base64.
const LENGTH_OF_AN_ID: usize = 43;

/// The words and the ids of `text`, in order.
pub(crate) fn parts(text: &str) -> impl Iterator<Item = Part<'_>> {
    runs(text).flat_map(|run| {
        let id = (run.len() == LENGTH_OF_AN_ID && run.chars().all(of_an_id)).then_some(run);
        let words = words(if id.is_some() { "" } else { run });
        id.map(Part::Id).into_iter().chain(words.map(Part::Word))
    })
}

/// The runs of `text` in which every character stands within a word or within an id, in order.
pub(crate) fn runs(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !in_a_word(c) && !of_an_id(c)).filter(|run| !run.is_empty())
}

/// Whether `c` is of the alphabet an id is written in, base64's for URLs.
pub(crate) fn of_an_id(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '-' || c == '_'
}

/// The words of `text`, in order: runs of letters and digits with their accents.
pub(crate) fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !in_a_word(c)).filter(|word| word.contains(char::is_alphanumeric))
}

/// Whether `c` stands within a word: a letter, a digit, or an accent that is combined with the
/// character before it.
fn in_a_word(c: char) -> bool {
    c.is_alphanumeric() || ('\u{300}'..='\u{36f}').contains(&c)
}

/// The number of the decision `word` names: `D12` or `d12` is decision 12, as fwd reads a
/// decision's number wherever one is typed (`fwd_core::rules::decision_number`).
fn decision_number(word: &str) -> Option<i64> {
    let digits = word.strip_prefix(['D', 'd'])?;
    if digits.is_empty() || digits.len() > 18 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_is_a_run_of_letters_and_digits() {
        let cut: Vec<&str> = words("Count the lanterns (D12, [[D7]]): done_when it's 9pm; naïve café").collect();
        assert_eq!(cut, ["Count", "the", "lanterns", "D12", "D7", "done", "when", "it", "s", "9pm", "naïve", "café"]);
        assert_eq!(words("nai\u{308}ve cafe\u{301}s").collect::<Vec<_>>(), ["nai\u{308}ve", "cafe\u{301}s"]);
        assert_eq!(words(" -- \u{301}").count(), 0);
    }

    #[test]
    fn an_id_is_forty_three_characters_of_its_alphabet_and_is_no_word() {
        let id = "D7-9_bQ7xK3aLm2Pq8Rt5Vw1Yc4Df6Gh0Jk3Nn7Ss2U";
        let text = format!("as [[{id}]] D7-based");
        assert_eq!(
            parts(&text).collect::<Vec<_>>(),
            [Part::Word("as"), Part::Id(id), Part::Word("D7"), Part::Word("based")]
        );
        for no_id in [&id[1..], &format!("{id}0"), &format!("é{}", &id[2..])] {
            assert!(parts(no_id).all(|part| matches!(part, Part::Word(_))), "{no_id}");
        }
    }

    #[test]
    fn a_decision_number_is_d_and_digits() {
        assert_eq!(decision_number("D12"), Some(12));
        assert_eq!(decision_number("d7"), Some(7));
        for not_one in ["D", "12", "D12a", "MD5", "Dx", "D-1", "D1000000000000000000"] {
            assert_eq!(decision_number(not_one), None, "{not_one}");
        }
    }
}
