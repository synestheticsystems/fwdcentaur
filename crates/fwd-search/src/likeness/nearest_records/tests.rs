//! What an ask is answered with, over the made-up model and vector index.

mod came_back_short;
mod failures;

use super::*;
use crate::keeping::search_index::made_up::{Tested, PROJECT};
use crate::made_up_modules::{counted, ComparesAll, CountsWords, LANTERNS_AND};
use fwd_core::search_contract::bounds::SearchedKind;

/// An ask for the records nearest to lanterns, in the tests' project, that leans toward nothing.
fn an_ask() -> LikenessAsk {
    LikenessAsk {
        query: "lantern".to_owned(),
        project: PROJECT.to_owned(),
        every_project: false,
        kinds: SearchedKind::ALL.to_vec(),
        at_most: 50,
        left_out: Vec::new(),
        lean: 0.0,
        lean_toward: Vec::new(),
        left_out_of_the_leaning: Vec::new(),
    }
}

fn ids(records: &[&str]) -> Vec<String> {
    records.iter().map(|record| record.to_string()).collect()
}

/// Answers `ask` as whoever holds the two modules does.
fn answer(ask: &LikenessAsk, vector_index: &dyn NearestVectors) -> Result<NearestRecords, LikenessFailure> {
    let query = vector_of_query(&ask.query, &mut CountsWords::new("counts"), vector_index)?;
    nearest_records(ask, &query, vector_index)
}

/// The records of a leaning list.
fn of(leaning: &[LeaningRecord]) -> Vec<&str> {
    leaning.iter().map(|near| near.record.as_str()).collect()
}

#[test]
fn what_is_left_out_is_in_neither_list_and_what_is_left_out_of_the_leaning_is_in_the_plain_one() -> Tested {
    let vectors = ComparesAll::holding(&LANTERNS_AND)?;
    for (comment, text) in [("on-work", "rope lantern lantern"), ("on-intention", "rope lantern lantern")] {
        vectors.hold(comment, SearchedKind::Comment, counted(text))?;
    }
    let ask = LikenessAsk {
        at_most: 3,
        lean: 0.9,
        lean_toward: ids(&["work-rope", "intention-a"]),
        left_out_of_the_leaning: ids(&["intention-a", "work-rope", "on-intention", "on-work"]),
        ..an_ask()
    };
    let found = answer(&ask, &vectors)?;
    assert_eq!(of(&found.leaning), ["lantern-rope", "lantern", "lantern-sail"], "and the list is whole");
    assert_eq!(found.plain, ["lantern", "on-intention", "on-work"], "the plain query brings them");

    let found = answer(&LikenessAsk { left_out: ids(&["lantern"]), ..ask }, &vectors)?;
    assert_eq!(found.plain, ["on-intention", "on-work", "lantern-rope"]);
    assert_eq!(of(&found.leaning), ["lantern-rope", "lantern-sail", "work-sail"]);
    Ok(())
}

#[test]
fn the_vector_index_is_asked_for_as_many_as_the_ask_says_however_many_are_left_out() -> Tested {
    let vectors = ComparesAll::holding(&LANTERNS_AND)?;
    let ask = LikenessAsk {
        at_most: 2,
        left_out: ids(&["lantern", "lantern-rope"]),
        lean: 0.5,
        lean_toward: ids(&["work-rope"]),
        left_out_of_the_leaning: ids(&["work-rope", "work-sail"]),
        ..an_ask()
    };
    answer(&ask, &vectors)?;
    assert_eq!(*vectors.asked.borrow(), [2, 2]);
    Ok(())
}

#[test]
fn each_record_of_the_leaning_list_says_which_of_what_leaned_the_query_it_is_most_like() -> Tested {
    let vectors = ComparesAll::holding(&LANTERNS_AND)?;
    let lean_toward = ids(&["work-sail", "oil", "work-rope", "lantern-sail"]);
    let ask = LikenessAsk { lean: 0.5, lean_toward, ..an_ask() };
    let found = answer(&ask, &vectors)?;
    assert_eq!(found.leaned_toward, ["lantern-sail", "work-rope", "work-sail"], "the most like the query first");
    let mut nearest_to: Vec<(&str, Option<&str>)> =
        found.leaning.iter().map(|near| (near.record.as_str(), near.nearest_to.as_deref())).collect();
    nearest_to.sort();
    assert_eq!(
        nearest_to,
        [
            ("lantern", Some("lantern-sail")),
            ("lantern-rope", Some("work-rope")),
            ("lantern-sail", Some("lantern-sail")),
            ("oil", None),
            ("work-rope", Some("work-rope")),
            ("work-sail", Some("work-sail")),
        ]
    );
    Ok(())
}

#[test]
fn the_order_in_which_an_ask_names_what_it_leans_toward_changes_nothing_in_the_reply() -> Tested {
    let vectors = ComparesAll::holding(&LANTERNS_AND)?;
    let lean_toward = ids(&["work-sail", "work-rope", "lantern-sail"]);
    let mut turned = lean_toward.clone();
    turned.reverse();
    let answered = |lean_toward| answer(&LikenessAsk { lean: 1.0 / 3.0, lean_toward, ..an_ask() }, &vectors);
    let found = answered(lean_toward)?;
    assert_eq!(found.leaned_toward.len(), 3);
    assert_eq!(answered(turned)?, found);
    Ok(())
}

#[test]
fn a_query_that_nothing_moves_has_no_leaning_list_and_says_nothing_of_what_waits() -> Tested {
    let vectors = ComparesAll::holding(&LANTERNS_AND)?;
    let toward = |lean, records: &[&str]| LikenessAsk { lean, lean_toward: ids(records), ..an_ask() };
    // No lean, nothing to lean toward, and one that has no vector and one that is not like the query.
    for ask in [toward(0.0, &["work-rope"]), toward(0.5, &[]), toward(0.5, &["not-held", "oil"])] {
        let found = answer(&ask, &vectors)?;
        assert_eq!(found.plain.len(), 6);
        assert_eq!((found.leaning, found.leaned_toward, found.waiting), (vec![], vec![], None));
    }
    // With no lean it gives its state and answers the one query, and would fail at any call more.
    vectors.breaks_after.set(Some(2));
    assert_eq!(answer(&toward(0.0, &["work-rope"]), &vectors)?.plain.len(), 6);
    Ok(())
}
