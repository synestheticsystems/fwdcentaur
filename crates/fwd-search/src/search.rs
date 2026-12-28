//! A search from where its searcher stands: what is brought forward for it, and in what order.
//!
//! What is active in the searcher's session acts twice. It leans the query, so that records near the
//! session's work are brought forward which the query alone would not have brought
//! (`candidates/likeness/leaning.rs`). And it lifts the records that are tied to it (`order/lift.rs`). Two
//! agents who ask the same from different work get different answers, and each line can say why it is there.
//!
//! The steps are: a query's lookups and its candidates by words, its candidates by likeness, plain and
//! leaning, joining the lists (`candidates/joining.rs`), and ordering what they come to for the searcher
//! (`order`). [`SearchIndex::search`] takes them in a row, and each can be taken by itself. Its answer is
//! printed as lines (`lines`).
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

use crate::{SearchIndex, SearchIndexError, SearchedKind};
use answer::{Answer, AnswerLine, Asked};
use candidates::likeness::leaning::{self, Leaner};
use candidates::likeness::two_points::ByLikeness;
use candidates::likeness::{Likeness, LikenessOff};
use candidates::{holds_a_word, joining, FoundByWords};
use fwd_core::search_contract::bounds::{CandidateBounds, MOST_CANDIDATES};
use fwd_core::search_contract::embedded_text::MOST_CHARACTERS;
use fwd_core::search_contract::embedder::Fingerprint;
use fwd_core::search_contract::vector_index::NearestVectors;
use order::placing::{BroughtForward, Ordered};
use searcher::{ComesBy, Searcher};
use std::collections::HashSet;

/// Why a search gave no answer.
#[derive(Debug, thiserror::Error)]
pub enum SearchError {
    #[error(transparent)]
    SearchIndex(#[from] SearchIndexError),

    #[error("the query {query:?} holds no word, so there is nothing to search for: give a word, a phrase between double quotes, a decision's number or the start of an id")]
    NoWord { query: String },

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

    /// What a list of candidates may hold in a search of `searcher`.
    fn bounds<'a>(&'a self, searcher: &Searcher<'a>) -> CandidateBounds<'a> {
        CandidateBounds { reach: searcher.reach(self.every_project), kinds: self.kinds, at_most: self.candidates }
    }
}

impl SearchIndex {
    /// Answers `query` for `searcher`. `likeness` is what finds records by likeness, or why nothing
    /// does. `waiting` is how many records wait for a vector, which neither index knows, and none when its
    /// caller does not know it either ([`Filling::waiting`](crate::filling::Filling::waiting)).
    ///
    /// When likeness is off, or a module of it fails on the way, words answer alone and the answer says
    /// why. `options` out of their range are refused before anything is read or asked, whether likeness is on or
    /// off. So is a query that is too long, and one without a word: a model gives numbers for any text, and the
    /// records nearest to those would say nothing.
    pub fn search(
        &self,
        query: &str,
        searcher: &Searcher<'_>,
        options: &SearchOptions<'_>,
        likeness: Likeness<'_>,
        waiting: Option<usize>,
    ) -> Result<Answer, SearchError> {
        options.check()?;
        let characters = query.chars().count();
        if characters > MOST_CHARACTERS {
            return Err(SearchError::QueryTooLong { characters });
        }
        if !holds_a_word(query) {
            return Err(SearchError::NoWord { query: query.to_owned() });
        }
        let near = likeness.and_then(|mut modules| Ok((modules.vector_of_query(query)?, modules.vector_index)));
        self.reading_one_state(|| {
            let held_and_on_it = self.held_and_on_it(searcher)?;
            let FoundByWords { looked_up, candidates, words_asked } =
                self.candidates_by_words(query, options.bounds(searcher))?;
            let by_likeness = match &near {
                Ok((vector, index)) => {
                    self.candidates_from_two_points(*index, vector, searcher, &held_and_on_it, options, &looked_up)?
                }
                Err(_) => Ok(ByLikeness::default()),
            };
            let order = |by_likeness: &ByLikeness| {
                let joined = joining::join(&candidates, &by_likeness.plain, &by_likeness.leaning);
                self.order(&BroughtForward { looked_up: looked_up.clone(), joined }, searcher, &held_and_on_it, options)
            };
            let ordered = match (near, by_likeness) {
                (Ok((vector, index)), Ok(found)) => {
                    let mut ordered = order(&found)?;
                    say_what_is_near(index, &vector.made_by, &found, &mut ordered.lines)
                        .map(|()| (ordered, found.leaners))
                }
                (Err(off), _) | (_, Err(off)) => Err(off),
            };
            let ((Ordered { mut lines, beyond, scopes_of_its_tasks }, leaners), likeness_off) = match ordered {
                Ok(ordered) => (ordered, None),
                Err(off) => ((order(&ByLikeness::default())?, Vec::new()), Some(off)),
            };
            if let Some(words_asked) = &words_asked {
                self.say_which_hold_a_word(words_asked, &mut lines)?;
            }
            let asked = asked(query, words_asked, searcher, options, scopes_of_its_tasks, &leaners);
            let filled_whole = self.was_filled_whole()?;
            Ok(Answer { lines, beyond, asked, likeness_off, waiting, filled_whole })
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

/// Says of each line whether the lean brought the record that placed it nearer, and which of the things that
/// leaned the query that record is nearest to. `made_by` made the vectors of these.
fn say_what_is_near(
    vector_index: &dyn NearestVectors,
    made_by: &Fingerprint,
    found: &ByLikeness,
    lines: &mut [AnswerLine],
) -> Result<(), LikenessOff> {
    for line in lines {
        let Some(placing) = &line.placing else { continue };
        if found.brought_nearer.contains(&placing.record) {
            if let Some(vector) = vector_index.vector_of(&placing.record, made_by)? {
                line.near = leaning::nearest_leaner(&found.leaners, &vector).map(str::to_owned);
            }
        }
    }
    Ok(())
}

fn asked(
    query: &str,
    words_asked: Option<String>,
    searcher: &Searcher<'_>,
    options: &SearchOptions<'_>,
    scopes_of_its_tasks: Vec<String>,
    leaners: &[Leaner],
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
        query: query.to_owned(),
        words_asked,
        project: searcher.project.to_owned(),
        every_project: options.every_project,
        scopes: searcher.scopes.iter().map(|scope| scope.to_string()).collect(),
        scopes_of_its_tasks,
        searcher: searcher.session.map(|session| session.searcher.to_owned()),
        held: searcher.held().filter_map(|held| Some((held.to_owned(), searcher.held_by(held)?))).collect(),
        active: counted(false),
        waits_on_the_person_for: counted(true),
        leaned_toward: leaners.iter().map(|leaner| (leaner.record.clone(), leaner.likeness)).collect(),
        lean: options.lean,
        dial: options.dial,
    }
}

#[cfg(test)]
mod tests;
