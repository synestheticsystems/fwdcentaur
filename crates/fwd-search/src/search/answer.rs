//! What a search answers: its lines in their order, why each is there, and what the search went by.

use super::order::lift::Share;
use super::order::placing::replaced::Replaced;
use super::searcher::{reach_from, HeldBy};
use crate::search::candidates::NamedBy;
use crate::{SearchReach, SearchedKind};
use fwd_core::search_contract::health::words_state::WordsState;
use fwd_core::search_contract::likeness::LikenessOff;

/// The answer to one search.
#[derive(Debug)]
pub struct Answer {
    /// The lines printed, in their order.
    pub lines: Vec<AnswerLine>,
    /// How many lines there are beyond the cut.
    pub beyond: usize,
    /// Whether more records hold the query's words than words bring forward, so that there are others than those of
    /// the lines and beyond the cut.
    pub more_match: bool,
    pub asked: Asked,
    /// Why likeness brought nothing forward, and none when it was asked and answered.
    pub likeness_off: Option<LikenessOff>,
    /// How many records likeness cannot find yet, of every project. None when that is not known, and when
    /// likeness is off.
    pub waiting: Option<usize>,
    /// How many places stayed empty that a record in reach could have filled, in the list of the records
    /// nearest to the query itself.
    pub plain_short_by: u32,
    /// The same, in the list of those nearest to the query as it leans.
    pub leaning_short_by: u32,
    /// Whether the search index was ever filled whole. While it was not, records may be missing that
    /// the store has.
    pub filled_whole: bool,
    /// How the words of the search index stood, as the search was told.
    pub words_state: WordsState,
}

/// What was asked, by whom, and what of the session the search went by.
#[derive(Debug, Clone, PartialEq)]
pub struct Asked {
    /// The query's words, in the full-text index's own language. A line says by them whether its record holds one, and
    /// an excerpt is cut around them. The common ones are among them only where the others found nothing.
    pub(crate) words_asked: Option<String>,
    /// The searcher's project, by its id.
    pub project: String,
    pub every_project: bool,
    /// The kinds of record the search was narrowed to, each once, and nothing when it looked for every kind.
    pub narrowed_to: Vec<SearchedKind>,
    /// Its scopes, by their ids.
    pub scopes: Vec<String>,
    /// The scopes that the tasks its session holds are worked in, by their ids. They need not be among
    /// `scopes`: another agent of the session may work in a scope of its own.
    pub(crate) scopes_of_its_tasks: Vec<String>,
    /// Whom the search took the searcher to be.
    pub by: AskedBy,
    /// Who of the session holds each of its scopes and its active things, by the thing's id. What it waits on
    /// the person for is not among them.
    pub(crate) held: Vec<(String, HeldBy)>,
    /// How many things of each kind the session holds that are active.
    pub active: Vec<(SearchedKind, usize)>,
    /// How many of each kind it waits on the person for.
    pub waits_on_the_person_for: Vec<(SearchedKind, usize)>,
    /// What the query leaned toward, by its id, the most like it first.
    pub leaned_toward: Vec<String>,
    pub lean: f32,
    pub dial: f64,
}

/// Whom a search took its searcher to be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AskedBy {
    /// An agent of a session, by its name.
    Agent(String),
    /// One outside every session, by its name.
    Alone(String),
    /// An agent of a session, and it is not known which. The search leaned on that session all the same.
    SomeAgentOfASession,
    /// No session is known for it, so the search leaned on none.
    NotKnown,
}

impl AskedBy {
    /// Whether the search knew what is active for the searcher, in its session or for it alone.
    pub(crate) fn what_is_active_is_known(&self) -> bool {
        match self {
            AskedBy::Agent(_) | AskedBy::Alone(_) | AskedBy::SomeAgentOfASession => true,
            AskedBy::NotKnown => false,
        }
    }
}

impl Asked {
    /// Where the search looked.
    pub(crate) fn reach(&self) -> SearchReach<'_> {
        reach_from(&self.project, self.every_project)
    }

    /// Who of the session holds the scope or the active thing `record`, and none for one it waits on the person
    /// for.
    pub(crate) fn held_by(&self, record: &str) -> Option<&HeldBy> {
        self.held.iter().find(|(held, _)| held == record).map(|(_, by)| by)
    }

    /// Whose the scope `scope` is, as far as the search knows.
    pub(crate) fn whose_scope(&self, scope: &str) -> WhoseScope {
        if self.scopes.iter().any(|one| one == scope) {
            WhoseScope::Searchers
        } else if self.held_by(scope).is_some() {
            WhoseScope::Attached
        } else if self.scopes_of_its_tasks.iter().any(|one| one == scope) {
            WhoseScope::OfATask
        } else {
            WhoseScope::Others
        }
    }
}

/// Whose a scope is that a record holds in, the nearest to the searcher first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum WhoseScope {
    /// The searcher stands in it.
    Searchers,
    /// It is attached to the session, which can have several so, and is the searcher's as well.
    Attached,
    /// It is none of those, and a task that the session holds is worked in it.
    OfATask,
    /// Nothing the session holds is worked in it.
    Others,
}

/// One line of an answer.
#[derive(Debug, Clone, PartialEq)]
pub struct AnswerLine {
    /// The record whose line it is.
    pub record: String,
    /// Its kind as the search index has it.
    pub kind: SearchedKind,
    /// The record a message is on.
    pub on_record: Option<String>,
    /// What became of the decision a message is on, when that one was replaced.
    pub what_became_of_its_decision: Option<Replaced>,
    /// By which kind of address the query named it, and none when it did not.
    pub asked_for: Option<NamedBy>,
    /// The decisions it replaced that were brought forward or looked up, and in whose place it stands.
    pub replaces: Vec<String>,
    /// Whether it is a decision whose replacements go round, so that none is in force in its place.
    pub replacements_go_round: bool,
    /// The best comment that is folded under it.
    pub comment: Option<String>,
    /// The records it covers: those that were brought forward and have no line of their own because of this
    /// one, the comments folded under it and the decisions it replaced.
    pub covers: Vec<String>,
    /// Who of the session holds it.
    pub held_by: Option<HeldBy>,
    /// Whether the session waits on the person for it.
    pub waits_on_the_person: bool,
    /// What it shares with what the searcher stands on, the rarest first, and last how else an active thing
    /// is tied to it.
    pub shares: Vec<Share>,
    /// Whether a word of the query is in it, or in a record it covers. A common word counts only where the others
    /// found nothing.
    pub holds_a_word: bool,
    /// What the record that placed it is near, of all that leaned the query, when the lean brought that one
    /// nearer than the query alone has it.
    pub near: Option<String>,
    /// Whether it is there only because it is the best match without the session: the cut would have taken it.
    /// A best match that has its place without that is not marked.
    pub is_kept: bool,
    /// What placed it, and none for a record that was looked up and for the decision in force that
    /// stands below one it replaced, which no ranking placed.
    pub placing: Option<Placing>,
}

/// The numbers that placed a line.
#[derive(Debug, Clone, PartialEq)]
pub struct Placing {
    /// Whose numbers they are: the line's own record, or one it covers that stood higher.
    pub record: String,
    pub by_words: Option<u32>,
    pub plain: Option<u32>,
    pub leaning: Option<u32>,
    /// What those ranks come to.
    pub score: f64,
    /// Its rank in the order of those sums, before anything of the session moved it.
    pub rank_by_text: usize,
    pub shares: Vec<Share>,
    pub lift: f64,
    /// Its rank by text less the dial times its lift.
    pub position: f64,
}
