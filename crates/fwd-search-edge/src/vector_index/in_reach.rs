//! The set in reach of an ask, and how the nearest of it are asked for: whether it is compared whole or its links are
//! walked, and by which facts the database narrows.
//!
//! **This module decides it, by a count, and the database never does.** For most sets the database knows only an
//! estimate of their size, and it reads what waits apart from what is in the graph. So the count comes from the list of
//! what is held, which takes in both and leaves out what the caller leaves out. What comes of it is a [`Question`], from
//! which alone the request to the database is made.

use crate::database::facts::project_and_kind;
use crate::database::question::{By, How, Question};
use crate::database::settings::{WALK_FOR_EVERY_KIND, WALK_FOR_SOME_KINDS};
use crate::vector_index::held::{Held, HeldRecord};
use fwd_core::search_contract::bounds::{CandidateBounds, SearchedKind, MOST_CANDIDATES};
use fwd_core::search_contract::modules::vector_index::COMPARED_WHOLE_BELOW;

#[cfg(test)]
mod tests;

/// The set in reach of an ask.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct InReach<'a> {
    /// How many records with a vector are within the bounds, less those that are left out.
    pub count: usize,
    /// The numbers of those within the bounds that are left out, each once and in their order.
    pub left_out: Vec<u64>,
    /// What the database is asked, and nothing where none is in reach.
    pub question: Option<Question<'a>>,
}

impl<'a> InReach<'a> {
    /// What an ask within `bounds` reaches of what is held, without `left_out`, and how it is asked for.
    pub fn of(held: &Held, bounds: &CandidateBounds<'a>, left_out: &[&str]) -> InReach<'a> {
        // Only what the count below takes in is taken off it: no id that is not held, that has no vector or that lies
        // outside the bounds, and none twice.
        let is_counted = |id: &&str| {
            let HeldRecord { facts, number } = held.get(id)?;
            number.filter(|_| bounds.admit(facts.kind, &facts.project))
        };
        let mut left_out: Vec<u64> = left_out.iter().filter_map(is_counted).collect();
        left_out.sort_unstable();
        left_out.dedup();

        let count = held.with_a_vector_within(bounds) - left_out.len();
        let question = (count > 0).then(|| Question::of(count, bounds, &left_out));
        InReach { count, left_out, question }
    }
}

impl<'a> Question<'a> {
    fn of(in_reach: usize, bounds: &CandidateBounds<'a>, left_out: &[u64]) -> Question<'a> {
        let is_compared_whole = in_reach < COMPARED_WHOLE_BELOW;
        let project = bounds.reach.only_project();
        let named: Vec<SearchedKind> =
            SearchedKind::ALL.into_iter().filter(|kind| bounds.kinds.contains(kind)).collect();
        let some_kinds = (named.len() < SearchedKind::ALL.len()).then_some(named);

        let how = match &some_kinds {
            _ if is_compared_whole => How::ComparedWhole,
            Some(_) => How::Walked(WALK_FOR_SOME_KINDS),
            None => How::Walked(WALK_FOR_EVERY_KIND),
        };
        let by = match (project, some_kinds) {
            (None, None) => By::Nothing,
            (Some(project), None) => By::Project(project),
            (None, Some(kinds)) => By::Kinds(kinds),
            // By two facts the database would go through all that have the one and check each for the other, so that
            // its work grew with the store. By the joined one it goes through this set alone.
            (Some(project), Some(kinds)) if is_compared_whole => {
                By::ProjectAndKind(kinds.into_iter().map(|kind| project_and_kind(project, kind)).collect())
            }
            // The links within a project are those of the fact that holds the project.
            (Some(project), Some(kinds)) => By::ProjectThenKinds(project, kinds),
        };
        // A set that is compared whole was counted without those that are left out, so the database has to pass them
        // over too, or it would compare more than were counted. In a walk it may not: a condition on ids would keep the
        // walk from going on through them. There they are dropped from what it finds.
        let without = if is_compared_whole { left_out.to_vec() } else { Vec::new() };
        Question { by, without, how, at_most: bounds.at_most.min(MOST_CANDIDATES) as usize }
    }
}
