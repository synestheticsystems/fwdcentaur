//! A query as it was typed, cut into what is asked of the search index.

use crate::word::{self, Part};
use fwd_core::ops;
use std::collections::HashSet;

/// A word of a query that may be a record's address.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Address<'a> {
    DecisionNumbered(i64),
    /// An id, or the start of one.
    StartOfAnId(&'a str),
}

/// Whether `query` holds a word, alone or in a phrase, so that there is something to search for. A
/// record's address always does, since no one names a record by dashes and underscores alone.
pub(crate) fn holds_a_word(query: &str) -> bool {
    word::parts(query).next().is_some()
}

/// The words of `query` that may be the start of an id, each once, in the query's order: those that a search
/// looks up as one. An ordinary word of six letters is among them, since an id has letters too, and a word in a
/// phrase is not.
///
/// A search looks a record up by the id it has. A store that keeps the ids its records had before is read by the
/// search's caller, who looks for these words there and hands the search what it found, as `formerly`
/// ([`SearchIndex::search`](crate::SearchIndex::search)).
pub fn starts_of_ids(query: &str) -> Vec<&str> {
    let mut starts = Vec::new();
    for address in Query::of(query).addresses() {
        match address {
            Address::StartOfAnId(start) if !starts.contains(&start) => starts.push(start),
            Address::StartOfAnId(_) | Address::DecisionNumbered(_) => {}
        }
    }
    starts
}

/// A query cut in two: what stands between double quotes is a phrase, and everything else is
/// plain words. A quote that nothing closes is no quote, so what follows it is plain.
pub(super) struct Query<'a> {
    plain: Vec<&'a str>,
    phrases: Vec<&'a str>,
}

impl<'a> Query<'a> {
    pub(super) fn of(query: &'a str) -> Query<'a> {
        let pieces: Vec<&str> = query.split('"').collect();
        let (mut plain, mut phrases) = (Vec::new(), Vec::new());
        for (n, piece) in pieces.iter().enumerate() {
            let closed = n + 1 < pieces.len();
            if n % 2 == 1 && closed {
                phrases.push(*piece);
            } else {
                plain.push(*piece);
            }
        }
        Query { plain, phrases }
    }

    /// The query in the full-text index's own language: each word, each id and each phrase once, as
    /// alternatives. An id is asked as a phrase, which brings forward the texts that name it, and
    /// not those that hold a piece of it, and so is the start of one: any of `starts_that_name`, those by
    /// which the query names a record. None when the query holds no word at all.
    ///
    /// Every alternative is a string of words between quotes, which that language reads as text
    /// and never as syntax, so nothing in a query can be an operator or fail to parse.
    ///
    /// A word that `is_common`, asked with the word between its quotes, is left out, since it
    /// tells hardly one record from another. A query of such words alone keeps them, or it would
    /// find nothing. A phrase is never left out: whoever quoted it asked for it.
    ///
    /// A phrase goes as it was typed, so that the full-text index cuts it as it cuts a record's
    /// text.
    pub(super) fn as_alternatives<E>(
        &self,
        starts_that_name: &[&str],
        mut is_common: impl FnMut(&str) -> Result<bool, E>,
    ) -> Result<Option<String>, E> {
        let mut asked = HashSet::new();
        let (mut alternatives, mut common) = (Vec::new(), Vec::new());
        let runs = self.plain.iter().flat_map(|plain| word::runs(plain));
        let parts = runs.flat_map(|run| match starts_that_name.contains(&run) {
            true => vec![Part::Id(run)],
            false => word::parts(run).collect(),
        });
        for part in parts {
            let word = match part {
                Part::Word(word) => word,
                Part::Id(id) => {
                    if asked.insert(id.to_lowercase()) {
                        alternatives.push(as_text(id));
                    }
                    continue;
                }
            };
            let text = as_text(word);
            let word = word.to_lowercase();
            if asked.contains(&word) || common.iter().any(|(met, _)| *met == word) {
                continue;
            }
            if is_common(&text)? {
                common.push((word, text));
            } else {
                asked.insert(word);
                alternatives.push(text);
            }
        }
        for phrase in &self.phrases {
            let words = word::words(phrase).collect::<Vec<_>>().join(" ").to_lowercase();
            if !words.is_empty() && asked.insert(words) {
                alternatives.push(as_text(phrase));
            }
        }
        if alternatives.is_empty() {
            alternatives.extend(common.into_iter().map(|(_, text)| text));
        }
        Ok((!alternatives.is_empty()).then(|| alternatives.join(" OR ")))
    }

    /// What may be a record's address, in order. A decision's number is a word, cut as it is in a
    /// record's text. An id's alphabet has `-` and `_`, which end a word, so an id's start is cut
    /// at anything else, and `D7-based` may be either. A phrase holds no address: it asks for the
    /// texts that hold it.
    pub(super) fn addresses(&self) -> impl Iterator<Item = Address<'a>> + '_ {
        self.plain.iter().flat_map(|plain| word::runs(plain)).flat_map(|run| {
            let numbers = word::parts(run).filter_map(Part::decision_number);
            let starts = run.split(|c| !word::of_an_id(c)).filter(|start| ops::may_start_an_id(start));
            numbers.map(Address::DecisionNumbered).chain(starts.map(Address::StartOfAnId))
        })
    }
}

/// `words`, which hold no quote, as one string of the full-text index's language. A NUL would end
/// the whole query there, and parts words as a space does.
fn as_text(words: &str) -> String {
    format!("\"{}\"", words.replace('\0', " "))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::convert::Infallible;

    /// What `query` asks when `common` are the common words.
    fn asked(query: &str, common: &[&str]) -> Option<String> {
        let is_common =
            |word: &str| Ok::<_, Infallible>(common.contains(&word.trim_matches('"').to_lowercase().as_str()));
        let Ok(alternatives) = Query::of(query).as_alternatives(&[], is_common);
        alternatives
    }

    #[test]
    fn a_query_is_its_words_and_its_phrases_as_alternatives_each_once() {
        let asked = |query| asked(query, &[]);
        assert_eq!(asked("Count the lanterns, count!").as_deref(), Some(r#""Count" OR "the" OR "lanterns""#));
        assert_eq!(
            asked(r#"who "Counts, the lanterns" now"#).as_deref(),
            Some(r#""who" OR "now" OR "Counts, the lanterns""#),
            "a phrase goes as it was typed"
        );
        assert_eq!(
            asked(r#"the "lanterns" and "the quay"#).as_deref(),
            Some(r#""the" OR "and" OR "quay" OR "lanterns""#)
        );
        assert_eq!(
            asked(r#"lanterns "Lanterns" "the quay" "The, quay""#).as_deref(),
            Some(r#""lanterns" OR "the quay""#)
        );
        for no_word in ["", " ", "\"", "\"\"", "?! -- *"] {
            assert_eq!(asked(no_word), None, "{no_word:?}");
        }
    }

    #[test]
    fn a_common_word_is_no_alternative_unless_the_query_has_no_other() {
        let asked = |query| asked(query, &["the", "of"]);
        assert_eq!(asked("The lanterns of the quay").as_deref(), Some(r#""lanterns" OR "quay""#));
        assert_eq!(asked("of the").as_deref(), Some(r#""of" OR "the""#));
        assert_eq!(asked("of the OF").as_deref(), Some(r#""of" OR "the""#));
        assert_eq!(asked(r#"the "of the quay""#).as_deref(), Some(r#""of the quay""#), "a phrase is another");
        assert_eq!(asked(r#"the quay "The""#).as_deref(), Some(r#""quay" OR "The""#), "and one that is quoted stays");
    }

    #[test]
    fn an_address_keeps_the_dash_and_the_underscore_of_an_id() {
        let query = Query::of(r#"is [[a-b_c9XY]] what D7, (d8) and "D9" rule?"#);
        let addresses: Vec<Address<'_>> = query.addresses().collect();
        assert_eq!(
            addresses,
            [Address::StartOfAnId("a-b_c9XY"), Address::DecisionNumbered(7), Address::DecisionNumbered(8)]
        );
    }

    #[test]
    fn the_words_that_may_start_an_id_are_those_that_are_looked_up_as_one_each_once() {
        let query = r#"whose lanterns [[a-b_c9XY]] by D8-based D7 or "quoted9" lanterns, naïve12 a-b_c9XY?"#;
        assert_eq!(starts_of_ids(query), ["lanterns", "a-b_c9XY", "D8-based"], "an ordinary word among them");
        let mut looked_up = Vec::new();
        for address in Query::of(query).addresses() {
            if let Address::StartOfAnId(start) = address {
                looked_up.push(start);
            }
        }
        assert_eq!(looked_up, ["lanterns", "a-b_c9XY", "D8-based", "lanterns", "a-b_c9XY"]);
        assert_eq!(starts_of_ids("who trims D7?"), [""; 0]);
    }

    #[test]
    fn a_decisions_number_before_a_dash_is_an_address_and_one_that_begins_an_id_is_none() {
        let id = "D7-9_bQ7xK3aLm2Pq8Rt5Vw1Yc4Df6Gh0Jk3Nn7Ss2U";
        let query = format!("the D8-based rule of [[{id}]]");
        assert_eq!(
            Query::of(&query).addresses().collect::<Vec<_>>(),
            [Address::DecisionNumbered(8), Address::StartOfAnId("D8-based"), Address::StartOfAnId(id)]
        );
        assert_eq!(
            asked(&format!("{id}, {id}"), &[]),
            Some(format!("\"{id}\"")),
            "and the texts that name the id are asked for whole, once"
        );
    }
}
