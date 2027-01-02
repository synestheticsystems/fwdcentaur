//! What a record shares with what the searcher stands on, and how far that lifts it.
//!
//! A searcher stands on its project, its scopes and every active thing of its session, and on one link
//! out from each active thing: the decisions a task cites or names, the tasks it is part of, depends on or
//! is related to, what it was discovered from or is motivated by, and what a question is about. A record
//! shares the things of its own that are among these.
//!
//! A thing weighs the less the more records carry it: ln(N/n) / ln(N), with N the records in reach and
//! n those that carry the thing. One that all carry weighs nothing, as a project does when it alone is
//! in reach. The weights combine to a lift between 0 and 1, which is 1 less the product of what each
//! weight leaves.
//!
//! An active thing can also be tied to a record by a link that is none of these, as a task is that is a
//! step of another, or be worked in a scope that the record holds in and the searcher does not stand in.
//! That lifts nothing. It is kept all the same, or a line would say that a record which the session's own
//! work names, or that lies beside it in one scope, shares nothing with that work.

use crate::keeping::search_index::handed_in::record::IndexedRecord;
use crate::keeping::search_index::ties::TieKind;
use crate::search::searcher::Searcher;
use crate::{SearchIndex, SearchIndexError, SearchReach, SearchedKind};
use std::collections::HashMap;

/// A thing a record shares with what the searcher stands on, or how else an active thing is tied to it.
#[derive(Debug, Clone, PartialEq)]
pub struct Share {
    /// Its id.
    pub thing: String,
    /// How the record is tied to it, and none when the record is itself the thing.
    pub tie: Option<TieKind>,
    /// Whether the record has the tie from the record it is on, as a comment has its task's.
    pub is_carried: bool,
    pub standing: Standing,
    /// How far it lifts the record, by how few carry it, and 0 when it does not.
    pub weight: f64,
    /// How many of the records in reach carry the thing.
    pub carried_by: usize,
    /// How many records are in reach.
    pub in_reach: usize,
}

/// How the searcher comes to stand on a thing, or how else an active thing is tied to it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Standing {
    /// It is the searcher's project.
    Project,
    /// It is one of its scopes, or a scope that is attached to its session.
    Scope,
    /// It is active in its session, which holds it.
    Active,
    /// Its session waits on the person for it.
    WaitsOnThePerson,
    /// The active thing `from` points at it, by a tie of the kind `by`.
    OneLinkOut { from: String, by: TieKind },
    /// The active thing `from` is tied to it by a tie of the kind `by`, which is no link out: the searcher
    /// does not stand on it, and it lifts nothing. The scope that an active task is worked in is one such, where
    /// it is none of the searcher's.
    Tied { from: String, by: TieKind },
}

/// What a searcher stands on, and what each thing of it weighs.
pub(super) struct StandsOn<'a> {
    index: &'a SearchIndex,
    reach: SearchReach<'a>,
    in_reach: usize,
    /// The session's own things: its project, its scopes and what is active.
    own: HashMap<&'a str, Standing>,
    /// What the active things are tied to, with each link that leads there.
    pointed_at: HashMap<String, Vec<Link<'a>>>,
    /// The weight of each thing asked for so far, with how many records carry it.
    weights: HashMap<String, (f64, usize)>,
}

/// A tie of the kind `by` of the active thing `from`.
struct Link<'a> {
    from: &'a str,
    by: TieKind,
    /// Whether what it leads to is something the searcher stands on.
    is_out: bool,
}

/// Whether a tie of the kind `tie` from an active thing of the kind `from` leads to something the
/// searcher stands on.
fn is_a_link_out(from: SearchedKind, tie: TieKind) -> bool {
    match from {
        SearchedKind::Task => matches!(
            tie,
            TieKind::Cites
                | TieKind::SubtaskOf
                | TieKind::DependsOn
                | TieKind::RelatesTo
                | TieKind::DiscoveredFrom
                | TieKind::MotivatedBy
        ),
        SearchedKind::Question => {
            matches!(tie, TieKind::Task | TieKind::Decision | TieKind::Scope | TieKind::Thread | TieKind::Concerns)
        }
        SearchedKind::Decision | SearchedKind::Comment | SearchedKind::Intention | SearchedKind::Scope => false,
    }
}

impl<'a> StandsOn<'a> {
    pub(super) fn of(
        index: &'a SearchIndex,
        searcher: &Searcher<'a>,
        reach: SearchReach<'a>,
    ) -> Result<StandsOn<'a>, SearchIndexError> {
        let mut own = HashMap::from([(searcher.project, Standing::Project)]);
        for scope in searcher.scopes {
            own.entry(scope).or_insert(Standing::Scope);
        }
        let mut pointed_at: HashMap<String, Vec<Link>> = HashMap::new();
        for thing in searcher.active() {
            let standing = match thing.kind {
                _ if searcher.waits_on_the_person_for(thing.record) => Standing::WaitsOnThePerson,
                SearchedKind::Scope => Standing::Scope,
                _ => Standing::Active,
            };
            own.entry(thing.record).or_insert(standing);
            for tie in index.own_ties_of(thing.record)? {
                let link = Link { from: thing.record, by: tie.kind, is_out: is_a_link_out(thing.kind, tie.kind) };
                pointed_at.entry(tie.thing).or_default().push(link);
            }
        }
        let in_reach = index.records_in(reach)?;
        Ok(StandsOn { index, reach, in_reach, own, pointed_at, weights: HashMap::new() })
    }

    /// What `record`, which the search index has as `indexed`, shares with the searcher, the rarest first,
    /// and last what lifts nothing. The project is left out where it lifts nothing: that a record is of it
    /// says nothing. So is what the record itself points at, or the record it is on, where one of those is
    /// active: that a task cites what it cites is no reason to show it. Another active thing that points at
    /// the same is one.
    pub(super) fn shares(&mut self, record: &str, indexed: &IndexedRecord) -> Result<Vec<Share>, SearchIndexError> {
        let own_ties = if indexed.on_record.is_some() { Some(self.index.own_ties_of(record)?) } else { None };
        let mut shares: Vec<Share> = Vec::new();
        // An active thing may point at the record itself.
        let itself = self.by_a_link(record, record, indexed).map(|standing| (record.to_owned(), None, false, standing));
        let tied = self.index.things_of(record)?.into_iter().filter_map(|tie| {
            let own = self.own.get(tie.thing.as_str()).cloned();
            let standing = own.or_else(|| self.by_a_link(&tie.thing, record, indexed))?;
            let is_own = tie.kind == TieKind::Project || own_ties.as_ref().is_none_or(|own| own.contains(&tie));
            Some((tie.thing, Some(tie.kind), !is_own, standing))
        });
        for (thing, tie, is_carried, standing) in itself.into_iter().chain(tied).collect::<Vec<_>>() {
            // A thing that a record is tied to in two ways is one thing shared.
            if shares.iter().any(|share| share.thing == thing) {
                continue;
            }
            let (weight, carried_by) = self.weight(&thing)?;
            let weight = if matches!(standing, Standing::Tied { .. }) { 0.0 } else { weight };
            if weight > 0.0 || standing != Standing::Project {
                shares.push(Share { thing, tie, is_carried, standing, weight, carried_by, in_reach: self.in_reach });
            }
        }
        shares.sort_by(|a, b| b.weight.total_cmp(&a.weight).then_with(|| a.thing.cmp(&b.thing)));
        Ok(shares)
    }

    /// The scopes that the tasks the session holds are worked in, by their ids.
    pub(super) fn scopes_of_its_tasks(&self) -> Vec<String> {
        let is_its_task =
            |link: &Link<'_>| link.by == TieKind::WorkedIn && self.own.get(link.from) == Some(&Standing::Active);
        let scopes = self.pointed_at.iter().filter(|(_, links)| links.iter().any(is_its_task));
        let mut scopes: Vec<String> = scopes.map(|(scope, _)| scope.clone()).collect();
        scopes.sort();
        scopes
    }

    /// How an active thing links the searcher to `thing`, one other than `record`, whose row is `indexed`, and
    /// other than what that one is on. A link that is none out is told only where it leads to one of
    /// these two, or to the scope that an active task is worked in. Of the links out, and of the others,
    /// one from what the session holds is named before one from what it waits on the person for: the reader
    /// has the first at hand.
    fn by_a_link(&self, thing: &str, record: &str, indexed: &IndexedRecord) -> Option<Standing> {
        let on = indexed.on_record.as_deref();
        let links = || self.pointed_at.get(thing).into_iter().flatten();
        let anothers = || links().filter(|link| link.from != record && Some(link.from) != on);
        let is_waited_for = |link: &&Link<'_>| self.own.get(link.from) == Some(&Standing::WaitsOnThePerson);
        if let Some(Link { from, by, .. }) = anothers().filter(|link| link.is_out).min_by_key(is_waited_for) {
            return Some(Standing::OneLinkOut { from: from.to_string(), by: *by });
        }
        let is_told = |link: &&Link<'_>| thing == record || Some(thing) == on || link.by == TieKind::WorkedIn;
        let Link { from, by, .. } = anothers().filter(is_told).min_by_key(is_waited_for)?;
        Some(Standing::Tied { from: from.to_string(), by: *by })
    }

    /// What `thing` weighs, and how many records carry it.
    fn weight(&mut self, thing: &str) -> Result<(f64, usize), SearchIndexError> {
        if let Some(weight) = self.weights.get(thing) {
            return Ok(*weight);
        }
        let mut carried_by = match (self.own.get(thing), self.reach.only_project()) {
            // Every record of the project carries it, so where it alone is in reach they need no counting.
            (Some(Standing::Project), Some(_)) => self.in_reach,
            (Some(Standing::Project), None) => self.index.records_in(SearchReach::of(thing))?,
            _ => self.index.records_carrying(thing, self.reach)?,
        };
        // What an active thing points at shares itself, so it counts among those that carry it.
        let is_pointed_at = self.pointed_at.get(thing).is_some_and(|links| links.iter().any(|link| link.is_out));
        if is_pointed_at && self.is_in_reach(thing)? {
            carried_by += 1;
        }
        let weight = (weight_of(carried_by, self.in_reach), carried_by);
        self.weights.insert(thing.to_owned(), weight);
        Ok(weight)
    }

    fn is_in_reach(&self, record: &str) -> Result<bool, SearchIndexError> {
        let indexed = self.index.indexed_record(record)?;
        Ok(indexed.is_some_and(|indexed| self.reach.holds(&indexed.project)))
    }
}

/// What a thing weighs that `carried_by` of `in_reach` records carry.
fn weight_of(carried_by: usize, in_reach: usize) -> f64 {
    if in_reach <= 1 || carried_by == 0 {
        return 0.0;
    }
    let (n, all) = (carried_by as f64, in_reach as f64);
    (all / n).ln() / all.ln()
}

/// How far `shares` lift a record, from 0 to 1.
pub(super) fn lift(shares: &[Share]) -> f64 {
    1.0 - shares.iter().map(|share| 1.0 - share.weight).product::<f64>()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn to_three_decimals(number: f64) -> f64 {
        (number * 1000.0).round() / 1000.0
    }

    #[test]
    fn a_things_weight_is_less_the_more_records_carry_it() {
        let weights: Vec<f64> =
            [1, 3, 12, 400, 2_000].iter().map(|n| to_three_decimals(weight_of(*n, 2_000))).collect();
        assert_eq!(weights, [1.0, 0.855, 0.673, 0.212, 0.0]);
    }

    #[test]
    fn every_weight_is_nothing_in_a_reach_of_one_record() {
        assert_eq!([weight_of(1, 1), weight_of(0, 1), weight_of(0, 0)], [0.0; 3]);
    }

    #[test]
    fn the_lift_grows_with_each_thing_shared_and_never_passes_one() {
        let share = |weight| Share {
            thing: String::new(),
            tie: None,
            is_carried: false,
            standing: Standing::Scope,
            weight,
            carried_by: 1,
            in_reach: 2,
        };
        assert_eq!(lift(&[]), 0.0);
        let mut last = 0.0;
        for shared in 1..=40 {
            let lifted = lift(&vec![share(0.24); shared]);
            assert!(lifted > last && lifted < 1.0, "{shared} shared: {lifted}");
            last = lifted;
        }
        assert_eq!(to_three_decimals(lift(&vec![share(0.24); 5])), 0.746);
        assert_eq!(lift(&[share(1.0), share(0.5)]), 1.0);
    }
}
