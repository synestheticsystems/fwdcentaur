//! The one ask that a search makes for the records that are like its query.

use crate::search::candidates::LookedUp;
use crate::search::searcher::Searcher;
use crate::search::SearchOptions;
use fwd_core::search_contract::likeness::ask::{MOST_LEANED_TOWARD, MOST_LEFT_OUT, MOST_LEFT_OUT_OF_THE_LEANING};
use fwd_core::search_contract::likeness::LikenessAsk;
use std::collections::HashSet;

/// The ask of a search for `query` by `searcher`. A list that is longer than an ask may hold is cut at its end,
/// so each stands in the order in which its records may be missed.
///
/// A search that does not lean names nothing to lean toward, and nothing to leave out of a list that it does
/// not ask for.
pub(super) fn of(
    query: &str,
    searcher: &Searcher<'_>,
    options: &SearchOptions<'_>,
    looked_up: &[LookedUp],
    held_and_on_it: &HashSet<String>,
) -> LikenessAsk {
    let lean_toward = if options.lean > 0.0 { searcher.leans_toward() } else { Vec::new() };
    let left_out_of_the_leaning =
        if lean_toward.is_empty() { Vec::new() } else { held_first(searcher, held_and_on_it) };
    LikenessAsk {
        query: query.to_owned(),
        project: searcher.project.to_owned(),
        every_project: options.every_project,
        kinds: options.kinds_each_once(),
        at_most: options.candidates,
        left_out: the_first(MOST_LEFT_OUT, looked_up.iter().map(|up| up.record.as_str())),
        lean: options.lean,
        lean_toward: the_first(MOST_LEANED_TOWARD, lean_toward),
        left_out_of_the_leaning: the_first(MOST_LEFT_OUT_OF_THE_LEANING, left_out_of_the_leaning),
    }
}

fn the_first<'a>(count: usize, records: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    records.into_iter().take(count).map(str::to_owned).collect()
}

/// `held_and_on_it` with what the session holds first and what is on it after, each by id. The query is moved
/// toward what is held, so of the two that is nearer to it.
fn held_first<'a>(searcher: &Searcher<'_>, held_and_on_it: &'a HashSet<String>) -> Vec<&'a str> {
    let held: HashSet<&str> = searcher.held().collect();
    let mut records: Vec<&str> = held_and_on_it.iter().map(String::as_str).collect();
    records.sort_by_key(|record| (!held.contains(record), *record));
    records
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::search::made_up::{by_number, holds, lead};
    use crate::search::searcher::{ActiveThing, ComesBy};
    use crate::SearchedKind;

    /// `count` ids that begin with `start`, in the order of the ids.
    fn ids(start: &str, count: usize) -> Vec<String> {
        (0..count).map(|n| format!("{start}-{n:04}")).collect()
    }

    fn texts(ids: &[String]) -> Vec<&str> {
        ids.iter().map(String::as_str).collect()
    }

    #[test]
    fn each_list_one_past_its_limit_is_cut_to_it_and_loses_what_can_be_missed_the_most() {
        let looked_up = ids("looked-up", 101);
        // Fifty of its own, and as many that it waits on the person for, whose ids stand first.
        let (mine, waited_for) = (ids("mine", 50), ids("awaited", 50));
        let waits = |record| ActiveThing { comes_by: ComesBy::WaitsOnThePerson, ..holds(record) };
        let active: Vec<ActiveThing<'_>> =
            texts(&waited_for).into_iter().map(waits).chain(texts(&mine).into_iter().map(holds)).collect();
        let searcher = lead(&["scope-quay"], &active);
        // What is on it has ids that stand before those of what is held.
        let on_it = ids("a-comment", 950);
        let held_and_on_it: HashSet<String> =
            on_it.iter().chain(&mine).cloned().chain(["scope-quay".to_owned()]).collect();
        assert_eq!((searcher.leans_toward().len(), held_and_on_it.len()), (101, 1_001));

        let options = SearchOptions::default();
        let ask = of("lantern", &searcher, &options, &by_number(&texts(&looked_up)), &held_and_on_it);
        assert_eq!(ask.check(), Ok(()));
        assert_eq!(ask.left_out, looked_up[..100], "in the query's order");
        assert_eq!(ask.lean_toward, [&["scope-quay".to_owned()][..], &mine, &waited_for[..49]].concat());
        let held_then_on_it = [&mine[..], &["scope-quay".to_owned()], &on_it[..949]].concat();
        assert_eq!(ask.left_out_of_the_leaning, held_then_on_it);
    }

    #[test]
    fn a_kind_that_a_caller_chose_twice_is_named_once() {
        let kinds = [SearchedKind::Scope, SearchedKind::Task, SearchedKind::Scope];
        let options = SearchOptions { kinds: &kinds, ..SearchOptions::default() };
        let ask = of("lantern", &lead(&[], &[]), &options, &[], &HashSet::new());
        assert_eq!(ask.kinds, [SearchedKind::Task, SearchedKind::Scope]);
        assert_eq!(ask.check(), Ok(()));
    }

    #[test]
    fn a_search_that_does_not_lean_names_nothing_for_the_leaning() {
        let active = [holds("mine")];
        let held_and_on_it: HashSet<String> = ["mine".to_owned()].into();
        let ask = |searcher: &Searcher<'_>, lean| {
            of("lantern", searcher, &SearchOptions { lean, ..SearchOptions::default() }, &[], &held_and_on_it)
        };
        let at_nothing = ask(&lead(&[], &active), 0.0);
        let toward_nothing = ask(&lead(&[], &[]), 0.5);
        for ask in [at_nothing, toward_nothing] {
            assert!(ask.lean_toward.is_empty() && ask.left_out_of_the_leaning.is_empty(), "{ask:?}");
        }
        let leaning = ask(&lead(&[], &active), 0.5);
        assert_eq!([leaning.lean_toward, leaning.left_out_of_the_leaning], [["mine"], ["mine"]]);
    }
}
