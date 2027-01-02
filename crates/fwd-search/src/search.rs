//! A search from where its searcher stands: what is brought forward for it, and in what order.
//!
//! What is active in the searcher's session acts twice. It leans the query, so that records near the
//! session's work are brought forward which the query alone would not have brought
//! (`likeness/nearest_records/leaning.rs`). And it lifts the records that are tied to it (`order/lift.rs`). Two
//! agents who ask the same from different work get different answers, and each line can say why it is there.
//!
//! The steps are: a query's lookups and its candidates by words, its candidates by likeness, plain and
//! leaning, its common words where none of these found anything, joining the lists (`candidates/joining.rs`), and
//! ordering what they come to for the searcher (`order`). [`SearchIndex::search`] takes them in a row. Whoever
//! wants to find by words without a searcher takes [`SearchIndex::candidates_by_words`] and [`joining::join`] by
//! themselves. An answer is printed as lines (`lines`).
//!
//! Everything that is read of the search index is read here. What compares texts is somewhere else, and is
//! asked once (`candidates/likeness.rs`).
//!
//! No state of a record moves it. A rejected task and a decision that was repealed stand where their
//! text puts them, and what replaced a decision is a relation and no state.

pub mod answer;
pub mod candidates;
pub mod lines;
#[cfg(test)]
pub(crate) mod made_up;
pub mod order;
pub mod searcher;

use crate::{Keeper, SearchIndex, SearchIndexError, SearchedKind};
use answer::{Answer, AnswerLine, Asked, AskedBy};
use candidates::likeness::ByLikeness;
use candidates::{holds_a_word, joining, FoundByWords};
use fwd_core::search_contract::bounds::{CandidateBounds, MOST_CANDIDATES};
use fwd_core::search_contract::health::words_state::WordsState;
use fwd_core::search_contract::likeness::{LikenessAsk, LikenessOff, NearestRecords};
use fwd_core::search_contract::modules::embedded_text::MOST_CHARACTERS;
use order::placing::{BroughtForward, Ordered};
use searcher::{ComesBy, Searcher};
use std::collections::HashSet;

/// Why a search gave no answer.
#[derive(Debug, thiserror::Error)]
pub enum SearchError {
    #[error(transparent)]
    SearchIndex(#[from] SearchIndexError),

    #[error("the query holds no word, so there is nothing to search for: give a word, a phrase between double quotes, a decision's number or the start of an id")]
    NoWord,

    #[error("the query has {characters} characters, and a search takes {most} at the most: ask with fewer words", most = MOST_CHARACTERS)]
    QueryTooLong { characters: usize },

    #[error("words, and likeness for each of its two lists, bring from 1 to {most} candidates forward, and not {candidates}: give one of those, or none for the usual number", most = MOST_CANDIDATES)]
    CandidatesOutOfRange { candidates: u32 },

    #[error("a search leans toward the session's work by a number from 0, not at all, to 1, and not by {lean}: give one of those, or none for the usual lean")]
    LeanOutOfRange { lean: f32 },

    #[error("the dial of a search is a number of places, 0 or more, and not {dial}: give one of those, or none for the usual dial")]
    DialOutOfRange { dial: f64 },

    #[error("the search was asked for no kind of record at all, so it can find none: name one kind or more")]
    NoKinds,
}

impl SearchError {
    /// Whether the same search may be answered a little later: [`SearchIndexError::may_pass`]. What is wrong with the
    /// query or with a choice does not pass.
    pub fn may_pass(&self) -> bool {
        self.of_the_search_index().is_some_and(SearchIndexError::may_pass)
    }

    /// Whether what it met is a lock on the file: [`SearchIndexError::is_a_lock`].
    pub fn is_a_lock(&self) -> bool {
        self.of_the_search_index().is_some_and(SearchIndexError::is_a_lock)
    }

    fn of_the_search_index(&self) -> Option<&SearchIndexError> {
        match self {
            SearchError::SearchIndex(error) => Some(error),
            SearchError::NoWord
            | SearchError::QueryTooLong { .. }
            | SearchError::CandidatesOutOfRange { .. }
            | SearchError::LeanOutOfRange { .. }
            | SearchError::DialOutOfRange { .. }
            | SearchError::NoKinds => None,
        }
    }
}

/// Refuses a query that no search can go by: one that is too long, and one without a word. [`SearchIndex::search`]
/// refuses it alike. Whoever must wait for a search index, or read anything for the search, asks this first.
pub fn check_query(query: &str) -> Result<(), SearchError> {
    let characters = query.chars().count();
    if characters > MOST_CHARACTERS {
        return Err(SearchError::QueryTooLong { characters });
    }
    if !holds_a_word(query) {
        return Err(SearchError::NoWord);
    }
    Ok(())
}

/// By which daemon a search goes, and what that daemon says of the words it keeps.
#[derive(Debug, Clone, Copy)]
pub struct KeptWords<'a> {
    /// The daemon that must keep the search index.
    pub keeper: &'a Keeper,
    /// How the words stand. The answer says of it what its reader must know.
    pub state: &'a WordsState,
}

/// What a caller may choose of a search.
#[derive(Debug, Clone, Copy)]
pub struct SearchOptions<'a> {
    /// Whether it looks in every project, or in the searcher's alone.
    pub every_project: bool,
    /// The kinds of record it brings forward, one at the least.
    pub kinds: &'a [SearchedKind],
    /// How many candidates words bring forward at the most, and likeness for each of its two lists: from 1 to
    /// [`MOST_CANDIDATES`].
    pub candidates: u32,
    /// How many lines are printed.
    pub limit: usize,
    /// How far the query leans toward the session's work, from 0, not at all, up to 1.
    pub lean: f32,
    /// How many places at the most what a record shares with the searcher can move it up, 0 or more.
    pub dial: f64,
}

/// The usual choice, whose numbers are starting values. 50 candidates reach well past the 6 lines that are
/// printed, so that there is something for the session's work to lift. A lean of a third leaves the query
/// nearer to what was asked than to that work. A dial of 12, twice the lines, lets a record that is tied to
/// the work come onto them from beyond the cut, but not from far beyond it.
impl Default for SearchOptions<'_> {
    fn default() -> Self {
        let (kinds, lean) = (&SearchedKind::ALL, 1.0 / 3.0);
        SearchOptions { every_project: false, kinds, candidates: MOST_CANDIDATES, limit: 6, lean, dial: 12.0 }
    }
}

impl SearchOptions<'_> {
    /// Refuses a choice that no search can go by. No list holds more than [`MOST_CANDIDATES`]. A lean above 1
    /// would move the query past the session's work, a dial below 0 would push that work down, and with one
    /// that is no number no order is left.
    fn check(&self) -> Result<(), SearchError> {
        if !(1..=MOST_CANDIDATES).contains(&self.candidates) {
            return Err(SearchError::CandidatesOutOfRange { candidates: self.candidates });
        }
        if !(0.0..=1.0).contains(&self.lean) {
            return Err(SearchError::LeanOutOfRange { lean: self.lean });
        }
        if !self.dial.is_finite() || self.dial < 0.0 {
            return Err(SearchError::DialOutOfRange { dial: self.dial });
        }
        if self.kinds.is_empty() {
            return Err(SearchError::NoKinds);
        }
        Ok(())
    }

    /// The kinds it asks for, each once. Its caller may have chosen one twice.
    fn kinds_each_once(&self) -> Vec<SearchedKind> {
        SearchedKind::ALL.into_iter().filter(|kind| self.kinds.contains(kind)).collect()
    }

    /// The kinds it is narrowed to, each once, and nothing when it asks for them all.
    fn narrowed_to(&self) -> Vec<SearchedKind> {
        let asked_for = self.kinds_each_once();
        if asked_for.len() == SearchedKind::ALL.len() {
            Vec::new()
        } else {
            asked_for
        }
    }

    /// What a list of candidates may hold in a search of `searcher`.
    fn bounds<'a>(&'a self, searcher: &Searcher<'a>) -> CandidateBounds<'a> {
        CandidateBounds { reach: searcher.reach(self.every_project), kinds: self.kinds, at_most: self.candidates }
    }
}

impl SearchIndex {
    /// Answers `query` for `searcher`. `formerly` pairs a word of the query that starts an id which a record had
    /// before ([`starts_of_ids`](candidates::starts_of_ids)) with the id that the record has now. The search
    /// index does not know the former ids, so its caller reads them in the store.
    ///
    /// `kept` says which daemon the search goes by. A search index that another one keeps, that no one keeps yet
    /// or that was laid out anew since it was opened is an error, and `likeness` is not asked then.
    ///
    /// `likeness` is asked for the records that are like the query, once, and gives them or the word that says
    /// why it cannot. Whoever holds an embedding model and a vector index answers it by
    /// [`nearest_records`](crate::likeness::nearest_records).
    ///
    /// When likeness is off, words answer alone and the answer says why. `options` out of their range are
    /// refused before anything is read or asked, whether likeness is on or off. So is a query that is too long,
    /// and one without a word ([`check_query`]): a model gives numbers for any text, and the records nearest to
    /// those would say nothing.
    ///
    /// All that is read of the search index is of one state, so that read stays open while `likeness` answers.
    pub fn search(
        &self,
        query: &str,
        formerly: &[(&str, &str)],
        kept: &KeptWords<'_>,
        searcher: &Searcher<'_>,
        options: &SearchOptions<'_>,
        likeness: impl FnOnce(&LikenessAsk) -> Result<NearestRecords, LikenessOff>,
    ) -> Result<Answer, SearchError> {
        options.check()?;
        check_query(query)?;
        self.reading_one_state(|| {
            self.refuse_unless_kept_by(kept.keeper)?;
            let held_and_on_it = self.held_and_on_it(searcher)?;
            let bounds = options.bounds(searcher);
            let by_rarer_words = self.candidates_by_rarer_words(query, formerly, bounds)?;
            let looked_up = &by_rarer_words.found.looked_up;
            let by_likeness =
                self.candidates_by_likeness(query, searcher, options, looked_up, &held_and_on_it, likeness)?;
            let (by_likeness, likeness_off) = match by_likeness {
                Ok(found) => (found, None),
                Err(off) => (ByLikeness::default(), Some(off)),
            };
            // What likeness brought is found as well, and whatever holds a common word would be noise beside it.
            // Whether what it brought holds one is still said.
            let by_words = match by_likeness.is_empty() {
                true => self.or_by_common_words(by_rarer_words, bounds)?,
                false => by_rarer_words.with_common_words_unasked(),
            };
            let FoundByWords { looked_up, candidates, more_match, words_asked } = by_words;
            let joined = joining::join(&candidates, &by_likeness.plain, &by_likeness.leaning);
            let Ordered { mut lines, beyond, scopes_of_its_tasks } =
                self.order(&BroughtForward { looked_up, joined }, searcher, &held_and_on_it, options)?;
            for line in &mut lines {
                let placed_by = line.placing.as_ref().map(|by| &by.record);
                line.near = placed_by.and_then(|record| by_likeness.near.get(record)).cloned();
            }
            if let Some(words_asked) = &words_asked {
                self.say_which_hold_a_word(words_asked, &mut lines)?;
            }
            let ByLikeness { leaned_toward, waiting, plain_short_by, leaning_short_by, .. } = by_likeness;
            Ok(Answer {
                lines,
                beyond,
                more_match,
                asked: asked(words_asked, searcher, options, scopes_of_its_tasks, leaned_toward),
                likeness_off,
                waiting,
                plain_short_by,
                leaning_short_by,
                filled_whole: self.was_filled_whole()?,
                words_state: *kept.state,
            })
        })
    }

    /// Says of each line whether one of `words_asked` is in its record or in one it covers, whatever
    /// brought it forward: one that likeness brought may hold a word and stand far down by words.
    fn say_which_hold_a_word(&self, words_asked: &str, lines: &mut [AnswerLine]) -> Result<(), SearchIndexError> {
        let records = |line: &AnswerLine| [&line.record].into_iter().chain(&line.covers).cloned().collect::<Vec<_>>();
        let asked: Vec<String> = lines.iter().flat_map(records).collect();
        let holding = self.which_hold_one_of(words_asked, &asked.iter().map(String::as_str).collect::<Vec<_>>())?;
        for line in lines {
            line.holds_a_word = records(line).iter().any(|record| holding.contains(record));
        }
        Ok(())
    }
}

fn asked(
    words_asked: Option<String>,
    searcher: &Searcher<'_>,
    options: &SearchOptions<'_>,
    scopes_of_its_tasks: Vec<String>,
    leaned_toward: Vec<String>,
) -> Asked {
    let counted = |waits: bool| {
        let of_kind = |kind: SearchedKind| {
            let is_one = |thing: &&searcher::ActiveThing<'_>| {
                thing.kind == kind && (thing.comes_by == ComesBy::WaitsOnThePerson) == waits
            };
            searcher.active().iter().filter(is_one).map(|thing| thing.record).collect::<HashSet<_>>().len()
        };
        SearchedKind::ALL.into_iter().map(|kind| (kind, of_kind(kind))).filter(|(_, count)| *count > 0).collect()
    };
    Asked {
        words_asked,
        project: searcher.project.to_owned(),
        every_project: options.every_project,
        narrowed_to: options.narrowed_to(),
        scopes: searcher.scopes.iter().map(|scope| scope.to_string()).collect(),
        scopes_of_its_tasks,
        by: match searcher.session {
            None => AskedBy::NotKnown,
            Some(session) => match session.searcher {
                None => AskedBy::SomeAgentOfASession,
                Some(name) if session.alone => AskedBy::Alone(name.to_owned()),
                Some(name) => AskedBy::Agent(name.to_owned()),
            },
        },
        held: searcher.held().filter_map(|held| Some((held.to_owned(), searcher.held_by(held)?))).collect(),
        active: counted(false),
        waits_on_the_person_for: counted(true),
        leaned_toward,
        lean: options.lean,
        dial: options.dial,
    }
}

#[cfg(test)]
mod tests;
