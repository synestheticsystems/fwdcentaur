//! What likeness brings forward: the records that are like a query as a whole, whatever words they hold.
//!
//! What compares texts is not held by a search. A search makes one ask for all that it needs of it
//! (`likeness/ask.rs`), and its caller knows who answers. Where no one does, that ends no search: likeness is
//! then off, words answer alone, and the answer says why.
//!
//! A reply is ids in their order. What of them the search index holds within reach is seen here, by the state
//! that the whole answer rests on (`likeness/within_reach.rs`), and the ranks that are left say which records
//! the lean brought nearer (`likeness/brought_nearer.rs`).

mod ask;
mod brought_nearer;
mod within_reach;

use crate::search::candidates::LookedUp;
use crate::search::searcher::Searcher;
use crate::search::SearchOptions;
use crate::{SearchIndex, SearchIndexError};
use brought_nearer::brought_nearer;
use fwd_core::search_contract::bounds::Candidate;
use fwd_core::search_contract::likeness::{LikenessAsk, LikenessOff, NearestRecords};
use std::collections::{HashMap, HashSet};

/// What likeness brought forward for a query.
#[derive(Debug, Default)]
pub(crate) struct ByLikeness {
    /// The nearest to the query itself.
    pub plain: Vec<Candidate>,
    /// The nearest to the query as it leans toward the session's work, and nothing when it does not.
    pub leaning: Vec<Candidate>,
    /// What leaned it, by ids, the most like the query first.
    pub leaned_toward: Vec<String>,
    /// For each record that the lean brought nearer, which the plain query ranks behind or does not bring: what
    /// it is most like, of all that leaned the query. One that is like none of that is not here.
    pub near: HashMap<String, String>,
    /// How many records likeness cannot find yet, of every project, and none when that is not known.
    pub waiting: Option<usize>,
    /// How many places of each list stayed empty that a record in reach could have filled.
    pub plain_short_by: u32,
    pub leaning_short_by: u32,
}

impl ByLikeness {
    /// Whether it brought no record forward.
    pub(crate) fn is_empty(&self) -> bool {
        self.plain.is_empty() && self.leaning.is_empty()
    }
}

impl SearchIndex {
    /// Asks `likeness`, once, for the records nearest to `query` and for those nearest to it as it leans toward
    /// the session of `searcher`, and takes of them what the search index holds within reach. A reply that does
    /// not fit the ask is not taken, and likeness is off for it.
    ///
    /// Neither list holds what was `looked_up`. `held_and_on_it`, what the session holds and the messages on it
    /// ([`Self::held_and_on_it`]), is left out of the leaning list, or it would fill with them: the query is
    /// moved toward those very records. They keep the rank the plain query gave them.
    pub(crate) fn candidates_by_likeness(
        &self,
        query: &str,
        searcher: &Searcher<'_>,
        options: &SearchOptions<'_>,
        looked_up: &[LookedUp],
        held_and_on_it: &HashSet<String>,
        likeness: impl FnOnce(&LikenessAsk) -> Result<NearestRecords, LikenessOff>,
    ) -> Result<Result<ByLikeness, LikenessOff>, SearchIndexError> {
        let ask = ask::of(query, searcher, options, looked_up, held_and_on_it);
        let found = match likeness(&ask) {
            Ok(found) => found,
            Err(off) => return Ok(Err(off)),
        };
        if found.check(&ask).is_err() {
            return Ok(Err(LikenessOff::NotUnderstood));
        }
        self.reading_one_state(|| {
            // An ask names no more to leave out than it may hold, so the lists are held to all of it here.
            let mut left_out: HashSet<String> = looked_up.iter().map(|up| up.record.clone()).collect();
            let plain = self.within_reach(found.plain, ask.bounds(), &left_out)?;
            left_out.extend(held_and_on_it.iter().cloned());
            let leaning = found.leaning.iter().map(|near| near.record.clone());
            let leaning = self.within_reach(leaning, ask.bounds(), &left_out)?;

            let nearer = brought_nearer(&plain, &leaning, &left_out);
            let of_those = found.leaning.into_iter().filter(|near| nearer.contains(&near.record));
            let near = of_those.filter_map(|near| Some((near.record, near.nearest_to?))).collect();
            Ok(Ok(ByLikeness {
                plain,
                leaning,
                near,
                leaned_toward: found.leaned_toward,
                waiting: found.waiting,
                plain_short_by: found.plain_short_by,
                leaning_short_by: found.leaning_short_by,
            }))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keeping::search_index::made_up::{self, Tested};
    use crate::search::made_up::{by_number, holds, ranked, with_active};
    use fwd_core::search_contract::likeness::ask::{MOST_LEFT_OUT, MOST_LEFT_OUT_OF_THE_LEANING};
    use fwd_core::search_contract::likeness::LeaningRecord;

    #[test]
    fn what_an_ask_had_no_room_to_leave_out_is_dropped_from_the_list_that_comes_back() -> Tested {
        let mut scratch = made_up::search_index()?;
        for task in ["work", "task-a", "y-looked-up", "z-on-work"] {
            scratch.hand_in(&made_up::task(task, "Lantern"))?;
        }
        let ids = |start: &str, count: usize| (0..count).map(|n| format!("{start}-{n:04}")).collect::<Vec<_>>();
        let mut looked_up = ids("looked-up", MOST_LEFT_OUT);
        looked_up.push("y-looked-up".to_owned());
        let looked_up = by_number(&looked_up.iter().map(String::as_str).collect::<Vec<_>>());
        let mut held_and_on_it: HashSet<String> =
            ids("on-work", MOST_LEFT_OUT_OF_THE_LEANING - 1).into_iter().collect();
        held_and_on_it.extend(["work", "z-on-work"].map(str::to_owned));

        let near = |record: &str| LeaningRecord { record: record.to_owned(), nearest_to: Some("work".to_owned()) };
        let every_one_but_those_named = |ask: &LikenessAsk| {
            assert!(!ask.left_out.contains(&"y-looked-up".to_owned()), "the ask had no room for it");
            assert!(!ask.left_out_of_the_leaning.contains(&"z-on-work".to_owned()), "nor for this one");
            Ok(NearestRecords {
                plain: ["y-looked-up", "z-on-work", "task-a"].map(str::to_owned).into(),
                leaning: ["z-on-work", "y-looked-up", "task-a"].map(near).into(),
                leaned_toward: vec!["work".to_owned()],
                waiting: None,
                plain_short_by: 0,
                leaning_short_by: 0,
            })
        };
        let (active, options) = ([holds("work")], SearchOptions::default());
        let found = scratch.candidates_by_likeness(
            "lantern",
            &with_active(&active),
            &options,
            &looked_up,
            &held_and_on_it,
            every_one_but_those_named,
        )?;
        let found = found.map_err(|off| format!("{off:?}"))?;
        assert_eq!(found.plain, ranked(&["z-on-work", "task-a"]));
        assert_eq!(found.leaning, ranked(&["task-a"]));
        assert_eq!(found.near, HashMap::new(), "it only takes the place of what is on the work");
        Ok(())
    }
}
