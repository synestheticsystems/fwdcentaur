//! A searcher a test makes up, and lists of candidates for it to be handed.

use super::answer::{Answer, AnswerLine};
use super::candidates::joining::join;
use super::order::placing::BroughtForward;
use super::searcher::{ActiveThing, ComesBy, Searcher, Session};
use super::{SearchError, SearchOptions};
use crate::search::candidates::{LookedUp, NamedBy};
use crate::search_index::made_up::PROJECT;
use crate::{SearchIndex, SearchedKind};
use fwd_core::search_contract::bounds::Candidate;
use fwd_core::search_contract::likeness::{LikenessAsk, LikenessOff, NearestRecords};

/// Searches `index` as one does whose query names no former id.
pub(crate) fn search_by(
    index: &SearchIndex,
    query: &str,
    searcher: &Searcher<'_>,
    options: &SearchOptions<'_>,
    likeness: impl FnOnce(&LikenessAsk) -> Result<NearestRecords, LikenessOff>,
) -> Result<Answer, SearchError> {
    index.search(query, &[], searcher, options, likeness)
}

/// The searcher of the tests' project that no session is known for, in `scopes`.
pub(crate) fn unbound<'a>(scopes: &'a [&'a str]) -> Searcher<'a> {
    Searcher { project: PROJECT, scopes, session: None }
}

/// The searcher `quay-lead` of the tests' project, in `scopes`, with `active` in its session.
pub(crate) fn lead<'a>(scopes: &'a [&'a str], active: &'a [ActiveThing<'a>]) -> Searcher<'a> {
    Searcher { session: Some(Session { searcher: "quay-lead", active }), ..unbound(scopes) }
}

/// The searcher `quay-lead` in no scope.
pub(crate) fn with_active<'a>(active: &'a [ActiveThing<'a>]) -> Searcher<'a> {
    lead(&[], active)
}

/// A record the searcher itself holds.
pub(crate) fn thing(record: &str, kind: SearchedKind) -> ActiveThing<'_> {
    ActiveThing { record, kind, comes_by: ComesBy::Searcher }
}

/// A task the searcher itself holds.
pub(crate) fn holds(record: &str) -> ActiveThing<'_> {
    thing(record, SearchedKind::Task)
}

pub(super) fn ranked(records: &[&str]) -> Vec<Candidate> {
    records.iter().zip(1..).map(|(record, rank)| Candidate { record: record.to_string(), rank }).collect()
}

/// `records` as a query names them by their numbers.
pub(super) fn by_number(records: &[&str]) -> Vec<LookedUp> {
    records.iter().map(|record| LookedUp { record: record.to_string(), named_by: NamedBy::Number }).collect()
}

/// `records` as words alone would have brought them forward, the best first.
pub(super) fn by_words(records: &[&str]) -> BroughtForward {
    BroughtForward { looked_up: Vec::new(), joined: join(&ranked(records), &[], &[]) }
}

pub(super) fn records(lines: &[AnswerLine]) -> Vec<&str> {
    lines.iter().map(|line| line.record.as_str()).collect()
}
