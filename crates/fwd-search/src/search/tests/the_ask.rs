//! What a search asks of likeness, and what it does with a record it had no room to leave out.

use super::*;
use crate::search::candidates::NamedBy;
use crate::search::made_up::LEVEL;
use crate::search::searcher::ActiveThing;

/// The ask that a search makes. No one answers it.
fn ask_of(
    indexes: &Indexes,
    query: &str,
    searcher: &Searcher<'_>,
    options: &SearchOptions<'_>,
) -> Result<LikenessAsk, Box<dyn std::error::Error>> {
    let mut asked = None;
    search_by(&indexes.index, query, searcher, options, |ask| {
        asked = Some(ask.clone());
        Err(LikenessOff::NoEmbedder)
    })?;
    Ok(asked.ok_or("the search made no ask")?)
}

fn ids(records: &[&str]) -> Vec<String> {
    records.iter().map(|record| record.to_string()).collect()
}

#[test]
fn a_search_asks_by_its_query_its_bounds_and_the_work_of_its_searchers_session() -> Tested {
    let mut indexes = Indexes::with(&LANTERNS_AND)?;
    indexes.index.hand_in(&made_up::decision("decision-7", 7, "Lanterns"))?;
    // One on each thing, with an id that stands before those of what is held.
    for (comment, task) in [("a-on-hers", "work-sail"), ("a-on-mine", "work-rope"), ("a-on-the-awaited", "oil")] {
        indexes.index.hand_in(&made_up::comment_on_task(comment, "Trimmed", task))?;
    }
    let comes_by = |record, comes_by| ActiveThing { comes_by, ..holds(record) };
    let active = [
        comes_by("oil", ComesBy::WaitsOnThePerson),
        comes_by("work-sail", ComesBy::Agent("quay-builder")),
        holds("work-rope"),
    ];
    let searcher = crate::search::made_up::lead(&["scope-quay"], &active);
    let kinds = [SearchedKind::Task, SearchedKind::Decision];
    let options =
        SearchOptions { every_project: true, kinds: &kinds, candidates: 7, lean: 0.5, ..SearchOptions::default() };
    let query = "who trims the \"lantern\" of D7?";
    let expected = LikenessAsk {
        query: query.to_owned(),
        project: made_up::PROJECT.to_owned(),
        every_project: true,
        kinds: kinds.to_vec(),
        at_most: 7,
        left_out: ids(&["decision-7"]),
        lean: 0.5,
        lean_toward: ids(&["scope-quay", "work-rope", "work-sail", "oil"]),
        left_out_of_the_leaning: ids(&["scope-quay", "work-rope", "work-sail", "a-on-hers", "a-on-mine"]),
    };
    assert_eq!(ask_of(&indexes, query, &searcher, &options)?, expected);

    let does_not_lean =
        LikenessAsk { lean: 0.0, lean_toward: Vec::new(), left_out_of_the_leaning: Vec::new(), ..expected };
    assert_eq!(ask_of(&indexes, query, &searcher, &SearchOptions { lean: 0.0, ..options })?, does_not_lean);
    Ok(())
}

#[test]
fn a_search_by_a_former_id_asks_by_the_query_as_it_was_typed_and_leaves_out_the_record_that_it_names() -> Tested {
    let mut indexes = Indexes::with(&LANTERNS_AND)?;
    let (query, formerly) = ("what became of aZ-9_bQ7?", [("aZ-9_bQ7", "work-rope")]);
    let (kept, options) = (KeptWords { keeper: &made_up::keeper(), state: &LEVEL }, no_dial());
    let mut asked = None;
    let answer = indexes.index.search(query, &formerly, &kept, &unbound(&[]), &options, |ask| {
        asked = Some((ask.query.clone(), ask.left_out.clone()));
        Err(LikenessOff::NoEmbedder)
    })?;
    assert_eq!(asked, Some((query.to_owned(), ids(&["work-rope"]))));
    assert_eq!(answer.asked.query, query);
    assert_eq!(records(&answer.lines), ["work-rope"]);
    assert_eq!(answer.lines[0].asked_for, Some(NamedBy::Id));

    // Likeness brings others, behind it.
    indexes.embedder.gives_next = Some(Ok(vec![counted("lantern")]));
    let likeness = likeness_by(&mut indexes.embedder, &indexes.vectors, Some(0));
    let answer = indexes.index.search(query, &formerly, &kept, &unbound(&[]), &options, likeness)?;
    assert_eq!(records(&answer.lines)[..2], ["work-rope", "lantern"]);
    Ok(())
}

#[test]
fn a_search_that_is_refused_asks_nothing() -> Tested {
    let indexes = Indexes::with(&LANTERNS_AND)?;
    let too_long = "lantern ".repeat(300);
    let usual = SearchOptions::default;
    for (query, options, why) in [
        ("lantern", SearchOptions { candidates: 0, ..usual() }, "from 1 to 50 candidates"),
        ("lantern", SearchOptions { lean: 2.0, ..usual() }, "leans"),
        ("lantern", SearchOptions { kinds: &[], ..usual() }, "no kind of record"),
        ("?", usual(), "holds no word"),
        (too_long.as_str(), usual(), "2400 characters"),
    ] {
        let refused = search_by(&indexes.index, query, &unbound(&[]), &options, |ask| panic!("it asked: {ask:?}"));
        let sentence = refused.map(|_| ()).unwrap_err().to_string();
        assert!(sentence.contains(why), "{sentence}");
    }
    Ok(())
}

#[test]
fn a_record_that_was_looked_up_and_had_no_room_in_the_ask_takes_no_rank_by_likeness_from_another() -> Tested {
    let mut indexes = Indexes::with(&LANTERNS_AND)?;
    let decisions: Vec<String> = (1..=101).map(|number| format!("decision-{number:03}")).collect();
    for (number, decision) in (1..).zip(&decisions) {
        indexes.index.hand_in(&made_up::decision(decision, number, "Trim"))?;
    }
    let (last, others) = decisions.split_last().ok_or("a decision")?;
    // It is as like the query as the task called lantern, and stands before it by its id.
    indexes.vectors.hold(last, SearchedKind::Decision, counted("lantern"))?;
    let query = (1..=101).map(|number| format!("D{number}")).collect::<Vec<_>>().join(" ") + " lantern";
    let options = SearchOptions { limit: 200, ..no_dial() };

    assert_eq!(ask_of(&indexes, &query, &unbound(&[]), &options)?.left_out, others);
    let answer = indexes.search(&query, &unbound(&[]), &options)?;
    let placing = |record: &str| {
        let line = answer.lines.iter().find(|line| line.record == record);
        line.map(|line| line.placing.as_ref().and_then(|by| by.plain))
    };
    assert_eq!(placing(last), Some(None), "it has its line as one that was looked up");
    assert_eq!(placing("lantern"), Some(Some(1)));
    Ok(())
}
