//! What of the records that come back a search may bring forward.

use crate::{SearchIndex, SearchIndexError};
use fwd_core::search_contract::bounds::{Candidate, CandidateBounds};
use std::collections::HashSet;

impl SearchIndex {
    /// Those of `nearest`, the best first, that the search index holds within `bounds` and that are not
    /// `left_out`, ranked anew from 1.
    ///
    /// They were found in an index that is written after this one. It may still have a record that is gone, or
    /// have one under a project it has left or a kind it no longer is.
    pub(super) fn within_reach(
        &self,
        nearest: impl IntoIterator<Item = String>,
        bounds: CandidateBounds<'_>,
        left_out: &HashSet<String>,
    ) -> Result<Vec<Candidate>, SearchIndexError> {
        self.reading_one_state(|| {
            let mut within = Vec::new();
            for record in nearest {
                if left_out.contains(&record) {
                    continue;
                }
                let indexed = self.indexed_record(&record)?;
                if indexed.is_some_and(|indexed| bounds.admit(indexed.kind, &indexed.project)) {
                    within.push(record);
                }
            }
            Ok((1..).zip(within).map(|(rank, record)| Candidate { record, rank }).collect())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keeping::search_index::handed_in::record::VersionedRecord;
    use crate::keeping::search_index::made_up::{self, Tested, PROJECT};
    use crate::search::made_up::ranked;
    use crate::{SearchReach, SearchedKind};

    fn ids(records: &[&str]) -> Vec<String> {
        records.iter().map(|record| record.to_string()).collect()
    }

    #[test]
    fn a_candidate_the_search_index_does_not_hold_is_dropped() -> Tested {
        let mut scratch = made_up::search_index()?;
        let nearest = || ids(&["task-gone", "task-a", "task-moved"]);
        let nothing = HashSet::new();
        scratch.hand_in(&made_up::task("task-a", "Count the lanterns"))?;
        let moved = made_up::task("task-moved", "Fill the lanterns");
        scratch.hand_in(&VersionedRecord { project: "project-b", ..moved })?;

        let here = CandidateBounds::of(SearchReach::of(PROJECT));
        let found = scratch.within_reach(nearest(), here, &nothing)?;
        assert_eq!(found, ranked(&["task-a"]), "ranks run from 1 without it");
        let widened = CandidateBounds { reach: here.reach.widened(), ..here };
        assert_eq!(scratch.within_reach(nearest(), widened, &nothing)?, ranked(&["task-a", "task-moved"]));
        let decisions = CandidateBounds { kinds: &[SearchedKind::Decision], ..widened };
        assert_eq!(scratch.within_reach(nearest(), decisions, &nothing)?, []);
        // It is a decision for the search index, and the other index has not heard of it.
        scratch.hand_in(&made_up::decision("task-gone", 7, "Lanterns"))?;
        let tasks = CandidateBounds { kinds: &[SearchedKind::Task], ..here };
        assert_eq!(scratch.within_reach(nearest(), tasks, &nothing)?, ranked(&["task-a"]));
        Ok(())
    }

    #[test]
    fn a_candidate_that_is_to_be_left_out_is_dropped_and_takes_no_rank() -> Tested {
        let mut scratch = made_up::search_index()?;
        for task in ["task-a", "task-b", "task-c"] {
            scratch.hand_in(&made_up::task(task, "Count the lanterns"))?;
        }
        let here = CandidateBounds::of(SearchReach::of(PROJECT));
        let left_out = ids(&["task-a", "not-near"]).into_iter().collect();
        let found = scratch.within_reach(ids(&["task-c", "task-a", "task-b"]), here, &left_out)?;
        assert_eq!(found, ranked(&["task-c", "task-b"]));
        Ok(())
    }

    #[test]
    fn a_candidate_of_a_kind_that_this_build_does_not_know_is_an_error_and_is_not_left_out_in_silence() -> Tested {
        let mut scratch = made_up::search_index()?;
        scratch.hand_in(&made_up::task("task-a", "Count the lanterns"))?;
        made_up::another_connection(&scratch)?.execute("UPDATE record SET kind = 'ledger'", [])?;
        let here = CandidateBounds::of(SearchReach::of(PROJECT));
        let unknown = scratch.within_reach(ids(&["task-a"]), here, &HashSet::new());
        assert!(
            matches!(&unknown, Err(error) if error.to_string().contains("`ledger` is no kind of record")),
            "{unknown:?}"
        );
        Ok(())
    }
}
