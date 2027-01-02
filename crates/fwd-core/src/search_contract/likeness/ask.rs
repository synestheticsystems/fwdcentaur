//! What a search asks: which records are nearest to its query, by itself and as it leans.

use crate::search_contract::bounds::{CandidateBounds, SearchReach, SearchedKind, MOST_CANDIDATES};
use crate::search_contract::modules::embedded_text::MOST_CHARACTERS;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// How many ids [`LikenessAsk::left_out`] may hold.
pub const MOST_LEFT_OUT: usize = 100;

/// How many ids [`LikenessAsk::lean_toward`] may hold. The vector of each is read, and compared with that of
/// each record of the leaning list.
pub const MOST_LEANED_TOWARD: usize = 100;

/// How many ids [`LikenessAsk::left_out_of_the_leaning`] may hold. It is more than the others may, since a
/// thing that a session holds can have a long thread on it.
pub const MOST_LEFT_OUT_OF_THE_LEANING: usize = 1_000;

/// The one ask of a search for the records that are like its query. Whoever answers one calls
/// [`Self::check`] first.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LikenessAsk {
    /// The searcher's words, whole and as they were typed. This is the only text that anyone wrote in an ask
    /// or in a reply. It is there to be embedded, and whoever answers neither keeps it nor logs it.
    pub query: String,
    /// The project the search is asked from, by the id of its record.
    #[serde(with = "super::ids")]
    pub project: String,
    /// Whether the records of every project are in reach, and not those of `project` alone.
    pub every_project: bool,
    /// The kinds of record that may come back, one at the least and each once.
    pub kinds: Vec<SearchedKind>,
    /// How long each of the two lists may be, from 1 to [`MOST_CANDIDATES`].
    pub at_most: u32,
    /// The records that may be in neither list: those that the query names by their address, which the search
    /// has looked up.
    #[serde(with = "super::ids")]
    pub left_out: Vec<String>,
    /// How far the query moves toward what leans it, from 0, not at all, to 1, all the way.
    pub lean: f32,
    /// The records that the query leans toward, each once: the scopes and the active things of the searcher's
    /// session. Empty when `lean` is 0.
    #[serde(with = "super::ids")]
    pub lean_toward: Vec<String>,
    /// The records that may not be in the leaning list, beside `left_out`: what the session holds, and the
    /// messages on it. The query is moved toward those very records, so the list would fill with them. Empty
    /// when `lean_toward` is.
    #[serde(with = "super::ids")]
    pub left_out_of_the_leaning: Vec<String>,
}

/// Why an ask is not answered: it passes one of its limits. It names the field and tells its number, and quotes
/// nothing of what the field holds.
#[derive(Debug, Clone, Copy, PartialEq, thiserror::Error)]
pub enum AskError {
    #[error("`query` has {characters} characters, and may have {most}", most = MOST_CHARACTERS)]
    QueryTooLong { characters: usize },

    #[error("`kinds` names no kind of record, and must name one")]
    NoKinds,

    #[error("`kinds` names a kind of record twice, and may name each once")]
    KindNamedTwice,

    #[error("`at_most` is {at_most}, and must be from 1 to {most}", most = MOST_CANDIDATES)]
    AtMostOutOfRange { at_most: u32 },

    #[error("`lean` is {lean}, and must be from 0 to 1")]
    LeanOutOfRange { lean: f32 },

    #[error("`{field}` holds {holds} ids, and may hold {most}")]
    TooManyIds { field: &'static str, holds: usize, most: usize },

    #[error("`lean_toward` names a record twice, and may name each once")]
    LeanTowardNamedTwice,

    #[error("`lean` is 0, and `lean_toward` must be empty then")]
    LeanTowardWithoutALean,

    #[error("`lean_toward` is empty, and `left_out_of_the_leaning` must be empty then")]
    LeftOutOfNoLeaning,
}

impl LikenessAsk {
    /// Refuses an ask that passes one of its limits. A search keeps to them by itself, so one that does not
    /// was made by something else, or by a build that has others.
    pub fn check(&self) -> Result<(), AskError> {
        let characters = self.query.chars().count();
        if characters > MOST_CHARACTERS {
            return Err(AskError::QueryTooLong { characters });
        }
        if self.kinds.is_empty() {
            return Err(AskError::NoKinds);
        }
        // The first repeat stands no further than one place past the number of kinds there are, so a long list is not
        // read to its end.
        if self.kinds.iter().enumerate().any(|(nth, kind)| self.kinds[..nth].contains(kind)) {
            return Err(AskError::KindNamedTwice);
        }
        if !(1..=MOST_CANDIDATES).contains(&self.at_most) {
            return Err(AskError::AtMostOutOfRange { at_most: self.at_most });
        }
        // An infinite number is outside of the range, and so is one that is none.
        if !(0.0..=1.0).contains(&self.lean) {
            return Err(AskError::LeanOutOfRange { lean: self.lean });
        }
        for (field, ids, most) in [
            ("left_out", &self.left_out, MOST_LEFT_OUT),
            ("lean_toward", &self.lean_toward, MOST_LEANED_TOWARD),
            ("left_out_of_the_leaning", &self.left_out_of_the_leaning, MOST_LEFT_OUT_OF_THE_LEANING),
        ] {
            if ids.len() > most {
                return Err(AskError::TooManyIds { field, holds: ids.len(), most });
            }
        }
        if self.lean == 0.0 && !self.lean_toward.is_empty() {
            return Err(AskError::LeanTowardWithoutALean);
        }
        let mut named = HashSet::new();
        if !self.lean_toward.iter().all(|record| named.insert(record)) {
            return Err(AskError::LeanTowardNamedTwice);
        }
        if self.lean_toward.is_empty() && !self.left_out_of_the_leaning.is_empty() {
            return Err(AskError::LeftOutOfNoLeaning);
        }
        Ok(())
    }

    /// What each of the two lists may hold.
    pub fn bounds(&self) -> CandidateBounds<'_> {
        let here = SearchReach::of(&self.project);
        let reach = if self.every_project { here.widened() } else { here };
        CandidateBounds { reach, kinds: &self.kinds, at_most: self.at_most }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{an_ask, id};
    use super::*;
    use ankurah::EntityId;

    fn asked(query: String) -> LikenessAsk {
        LikenessAsk { query, ..an_ask() }
    }

    /// An id, another for each `n`, of which there are more than [`id`] has.
    fn another_id(n: usize) -> String {
        let mut bytes = [0; EntityId::BYTE_LEN];
        bytes[..8].copy_from_slice(&(n as u64).to_le_bytes());
        EntityId::from_bytes(bytes).to_base64()
    }

    fn does_not_lean() -> LikenessAsk {
        LikenessAsk { lean: 0.0, lean_toward: Vec::new(), left_out_of_the_leaning: Vec::new(), ..an_ask() }
    }

    #[test]
    fn a_query_may_have_two_thousand_characters_however_many_bytes_they_are() {
        assert_eq!(asked("é".repeat(2_000)).check(), Ok(()));
        let too_long = asked("é".repeat(2_001)).check().unwrap_err();
        assert_eq!(too_long, AskError::QueryTooLong { characters: 2_001 });
        assert_eq!(too_long.to_string(), "`query` has 2001 characters, and may have 2000");
    }

    #[test]
    fn each_list_may_have_from_one_record_to_fifty() {
        let at_most = |at_most| LikenessAsk { at_most, ..an_ask() }.check();
        assert_eq!([at_most(1), at_most(50)], [Ok(()), Ok(())]);
        for out_of_range in [0, 51, u32::MAX] {
            assert_eq!(at_most(out_of_range), Err(AskError::AtMostOutOfRange { at_most: out_of_range }));
        }
        assert_eq!(at_most(51).unwrap_err().to_string(), "`at_most` is 51, and must be from 1 to 50");
    }

    #[test]
    fn a_query_leans_by_a_number_from_0_to_1() {
        let lean = |lean| LikenessAsk { lean, ..an_ask() }.check();
        assert_eq!([does_not_lean().check(), lean(1.0)], [Ok(()), Ok(())]);
        for out_of_range in [-0.001, 1.001, f32::INFINITY, f32::NEG_INFINITY] {
            assert_eq!(lean(out_of_range), Err(AskError::LeanOutOfRange { lean: out_of_range }));
        }
        assert!(matches!(lean(f32::NAN), Err(AskError::LeanOutOfRange { .. })));
    }

    #[test]
    fn an_ask_names_a_kind() {
        let kinds = |kinds: &[SearchedKind]| LikenessAsk { kinds: kinds.to_vec(), ..an_ask() }.check();
        assert_eq!(kinds(&[SearchedKind::Scope]), Ok(()));
        assert_eq!(kinds(&[]), Err(AskError::NoKinds));
    }

    #[test]
    fn an_ask_names_each_kind_once_so_no_more_than_there_are() {
        let kinds = |kinds: Vec<SearchedKind>| LikenessAsk { kinds, ..an_ask() }.check();
        assert_eq!(kinds(SearchedKind::ALL.to_vec()), Ok(()));
        let one_twice = vec![SearchedKind::Task, SearchedKind::Scope, SearchedKind::Task];
        let one_too_many = [&SearchedKind::ALL[..], &[SearchedKind::Decision]].concat();
        for repeated in [one_twice, one_too_many, vec![SearchedKind::Comment; 100_000]] {
            let refused = kinds(repeated).unwrap_err();
            assert_eq!(refused, AskError::KindNamedTwice);
            assert_eq!(refused.to_string(), "`kinds` names a kind of record twice, and may name each once");
        }
    }

    #[test]
    fn an_ask_bounds_its_lists_by_its_project_its_kinds_and_its_number() {
        for every_project in [false, true] {
            let ask = LikenessAsk { every_project, kinds: vec![SearchedKind::Task], at_most: 7, ..an_ask() };
            let bounds = ask.bounds();
            assert_eq!(bounds.at_most, 7);
            assert!(bounds.admit(SearchedKind::Task, &ask.project));
            assert!(!bounds.admit(SearchedKind::Decision, &ask.project));
            assert_eq!(bounds.admit(SearchedKind::Task, &id(9)), every_project);
        }
    }

    #[test]
    fn an_ask_names_each_record_that_it_leans_toward_once() {
        let twice = LikenessAsk { lean_toward: vec![id(3), id(4), id(3)], ..an_ask() };
        let refused = twice.check().unwrap_err();
        assert_eq!(refused, AskError::LeanTowardNamedTwice);
        assert_eq!(refused.to_string(), "`lean_toward` names a record twice, and may name each once");
    }

    #[test]
    fn an_ask_that_does_not_lean_names_nothing_to_lean_toward_and_nothing_to_leave_out_of_the_leaning() {
        let with_a_record = LikenessAsk { lean_toward: vec![id(3)], ..does_not_lean() };
        let refused = with_a_record.check().unwrap_err();
        assert_eq!(refused, AskError::LeanTowardWithoutALean);
        assert_eq!(refused.to_string(), "`lean` is 0, and `lean_toward` must be empty then");
        for lean in [0.0, 0.5] {
            let of_no_leaning = LikenessAsk { lean, left_out_of_the_leaning: vec![id(3), id(5)], ..does_not_lean() };
            let refused = of_no_leaning.check().unwrap_err();
            assert_eq!(refused, AskError::LeftOutOfNoLeaning, "a lean of {lean}");
            let sentence = "`lean_toward` is empty, and `left_out_of_the_leaning` must be empty then";
            assert_eq!(refused.to_string(), sentence);
        }
        assert_eq!(LikenessAsk { lean: 0.5, ..does_not_lean() }.check(), Ok(()), "nothing is active to lean toward");
    }

    #[test]
    fn each_list_of_ids_has_its_own_most_and_the_error_names_it() {
        type List = fn(&mut LikenessAsk) -> &mut Vec<String>;
        let lists: [(&'static str, List, usize); 3] = [
            ("left_out", |ask| &mut ask.left_out, 100),
            ("lean_toward", |ask| &mut ask.lean_toward, 100),
            ("left_out_of_the_leaning", |ask| &mut ask.left_out_of_the_leaning, 1_000),
        ];
        for (field, list, most) in lists {
            let mut ask = an_ask();
            *list(&mut ask) = (0..most).map(another_id).collect();
            assert_eq!(ask.check(), Ok(()), "{field}");
            list(&mut ask).push(another_id(most));
            let too_many = ask.check().unwrap_err();
            assert_eq!(too_many, AskError::TooManyIds { field, holds: most + 1, most });
            assert!(too_many.to_string().contains(field), "{too_many}");
        }
    }
}
