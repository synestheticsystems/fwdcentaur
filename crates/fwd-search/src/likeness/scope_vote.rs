//! The vote for a scope: where a sentence may belong, by the scopes that the tasks nearest to it are worked
//! in.
//!
//! The nearest tasks that are worked in a scope vote for it, and a nearer one counts for more. Which are
//! nearest is the caller's to find, by the sentence alone: the vote asks where a sentence belongs and not
//! what a session wants. So no searcher has a part in it, nor has what a search does for one: its lean, which
//! moves the query toward the session's work, and its dial, how many places a record can rise for what it
//! shares with that work (`search::SearchOptions`).
//!
//! The vote proposes and does not decide: whoever asked chooses among the scopes with most of it. So a
//! scope is not held back for its size, though one that many tasks are worked in gets votes for anything.

use crate::keeping::search_index::ties::TieKind;
use crate::{SearchIndex, SearchIndexError, SearchedKind};
use std::collections::BTreeMap;

/// How many tasks vote. With fewer, one or two that are near by chance settle the vote. With more, tasks
/// that are far from the sentence have a say in it. Ten is a starting value.
const VOTERS: usize = 10;

/// What is added to a voter's rank among the ten before it counts, so that the first does not outweigh
/// the others together: the voter at rank r gives 1/(10 + r). With ten added, the first of ten counts for not
/// quite twice the last. That is a starting value too: a smaller number gives the nearest more of the vote.
const RANKS_ADDED: f64 = 10.0;

/// What a scope got of the vote.
#[derive(Debug, Clone, PartialEq)]
pub struct ScopeVote {
    /// The scope, by its id.
    pub scope: String,
    /// Its share of all the weight that was given, from 0 to 1.
    pub of_the_vote: f64,
}

impl SearchIndex {
    /// Has the first ten of `nearest` that are tasks worked in a scope vote for it, and gives every scope that
    /// got a vote, the one with most of it first. `nearest` are records, the nearest to a sentence first. One
    /// that is no task, or is worked in no scope, has no vote and uses up none of the ten, so a caller that
    /// brings tasks alone forward gets the most of them. One that is worked in several scopes gives each its
    /// whole weight.
    pub fn vote_for_scopes<'a>(
        &self,
        nearest: impl IntoIterator<Item = &'a str>,
    ) -> Result<Vec<ScopeVote>, SearchIndexError> {
        self.reading_one_state(|| {
            let mut given: BTreeMap<String, f64> = BTreeMap::new();
            let mut voters = 0;
            for record in nearest {
                let scopes = self.scopes_worked_in(record)?;
                if scopes.is_empty() {
                    continue;
                }
                voters += 1;
                for scope in scopes {
                    *given.entry(scope).or_default() += 1.0 / (RANKS_ADDED + voters as f64);
                }
                if voters == VOTERS {
                    break;
                }
            }
            let all: f64 = given.values().sum();
            let share = |(scope, weight)| ScopeVote { scope, of_the_vote: weight / all };
            let mut votes: Vec<ScopeVote> = given.into_iter().map(share).collect();
            // Those that are level stay in the order of their ids.
            votes.sort_by(|a, b| b.of_the_vote.total_cmp(&a.of_the_vote));
            Ok(votes)
        })
    }

    /// The scopes the task `record` is worked in, each once, and none for any other record.
    fn scopes_worked_in(&self, record: &str) -> Result<Vec<String>, SearchIndexError> {
        if self.indexed_record(record)?.is_none_or(|indexed| indexed.kind != SearchedKind::Task) {
            return Ok(Vec::new());
        }
        let worked_in = self.own_ties_of(record)?.into_iter().filter(|tie| tie.kind == TieKind::WorkedIn);
        Ok(worked_in.map(|tie| tie.thing).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keeping::search_index::made_up::{self, Scratch, Tested};

    /// A search index with the scopes Lanterns and Sails, and `lanterns` and `sails` tasks worked in each.
    fn with_two_scopes(lanterns: usize, sails: usize) -> Result<Scratch, Box<dyn std::error::Error>> {
        let mut scratch = made_up::search_index()?;
        for scope in ["scope-lanterns", "scope-sails"] {
            scratch.hand_in(&made_up::scope(scope, scope))?;
        }
        for (scope, count) in [("lanterns", lanterns), ("sails", sails)] {
            for n in 0..count {
                let task = format!("{scope}-{n:02}");
                scratch.hand_in(&made_up::task(&task, "Count"))?;
                scratch.relate("worked_in", &task, &format!("scope-{scope}"))?;
            }
        }
        Ok(scratch)
    }

    fn near(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-12
    }

    #[test]
    fn the_ten_nearest_tasks_that_are_worked_in_a_scope_vote_and_a_nearer_one_counts_for_more() -> Tested {
        let scratch = with_two_scopes(11, 11)?;
        // One vote for lanterns, nine for sails, and an eleventh that comes too late.
        let mut nearest = vec!["lanterns-00".to_owned()];
        nearest.extend((0..9).map(|n| format!("sails-{n:02}")));
        nearest.push("lanterns-01".to_owned());
        let votes = scratch.vote_for_scopes(nearest.iter().map(String::as_str))?;
        let all: f64 = (1..=10).map(|rank| 1.0 / (10.0 + f64::from(rank))).sum();
        assert_eq!(votes.iter().map(|vote| vote.scope.as_str()).collect::<Vec<_>>(), ["scope-sails", "scope-lanterns"]);
        assert!(near(votes[1].of_the_vote, 1.0 / 11.0 / all), "{votes:?}");
        assert!(near(votes[0].of_the_vote + votes[1].of_the_vote, 1.0));

        let two = |first, second| scratch.vote_for_scopes([first, second]);
        assert_eq!(two("lanterns-00", "sails-00")?[0].scope, "scope-lanterns");
        assert_eq!(two("sails-00", "lanterns-00")?[0].scope, "scope-sails");
        Ok(())
    }

    #[test]
    fn a_task_that_is_worked_in_no_scope_has_no_vote_and_uses_none_up() -> Tested {
        let mut scratch = with_two_scopes(1, 1)?;
        let tasks: Vec<String> = (0..20).map(|n| format!("task-{n}")).collect();
        for task in &tasks {
            scratch.hand_in(&made_up::task(task, "Coil"))?;
        }
        let nearest = tasks.iter().map(String::as_str).chain(["sails-00"]);
        let votes = scratch.vote_for_scopes(nearest)?;
        assert_eq!(votes.len(), 1);
        assert_eq!((votes[0].scope.as_str(), votes[0].of_the_vote), ("scope-sails", 1.0));
        assert_eq!(scratch.vote_for_scopes(["task-1"])?, []);
        Ok(())
    }

    #[test]
    fn only_a_task_votes_and_what_is_none_uses_none_of_the_ten_up() -> Tested {
        let mut scratch = with_two_scopes(1, 1)?;
        scratch.hand_in(&made_up::comment_on_task("comment-a", "Seven were dark", "sails-00"))?;
        scratch.hand_in(&made_up::governing(made_up::decision("decision-7", 7, "Sails are mended"), "scope-sails"))?;
        // fwd has only tasks worked in a scope, and the vote does not rest on that.
        scratch.relate("worked_in", "decision-7", "scope-sails")?;
        let others = ["comment-a", "decision-7", "scope-sails", "gone"];
        assert_eq!(scratch.vote_for_scopes(others)?, []);
        let votes = scratch.vote_for_scopes(others.into_iter().cycle().take(20).chain(["lanterns-00"]))?;
        assert_eq!(votes, [ScopeVote { scope: "scope-lanterns".into(), of_the_vote: 1.0 }]);
        Ok(())
    }

    #[test]
    fn a_vote_is_counted_from_one_state_of_the_file_whatever_is_written_meanwhile() -> Tested {
        let mut scratch = with_two_scopes(1, 1)?;
        let another = made_up::another_connection(&scratch)?;
        // The read of the first voter's ties, once its kind was read.
        made_up::just_before("tie.thing", &mut scratch, move || another.execute_batch("DELETE FROM tie"));
        let votes = scratch.vote_for_scopes(["lanterns-00", "sails-00"])?;
        made_up::it_happened()?;
        assert_eq!(votes.len(), 2, "{votes:?}");
        Ok(())
    }

    #[test]
    fn a_task_in_two_scopes_gives_each_its_whole_weight() -> Tested {
        let mut scratch = with_two_scopes(1, 1)?;
        scratch.relate("worked_in", "lanterns-00", "scope-sails")?;
        let votes = scratch.vote_for_scopes(["lanterns-00"])?;
        let of: Vec<(&str, f64)> = votes.iter().map(|vote| (vote.scope.as_str(), vote.of_the_vote)).collect();
        assert_eq!(of, [("scope-lanterns", 0.5), ("scope-sails", 0.5)], "level, so in the order of their ids");

        // Beside a second voter it shows that neither scope got half of a weight: 1/11 stands against 1/11 and 1/12.
        let votes = scratch.vote_for_scopes(["lanterns-00", "sails-00"])?;
        assert_eq!(votes.iter().map(|vote| vote.scope.as_str()).collect::<Vec<_>>(), ["scope-sails", "scope-lanterns"]);
        assert!(near(votes[0].of_the_vote, 23.0 / 35.0) && near(votes[1].of_the_vote, 12.0 / 35.0), "{votes:?}");
        Ok(())
    }
}
