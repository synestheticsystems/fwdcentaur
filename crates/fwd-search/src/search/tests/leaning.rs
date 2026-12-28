//! What is active in the session leans the query, and which records that brings forward.

use super::*;
use crate::search::searcher::ActiveThing;
use fwd_core::search_contract::bounds::Candidate;

#[test]
fn a_record_near_the_sessions_work_and_the_query_is_brought_forward_though_the_query_alone_did_not_bring_it() -> Tested
{
    let mut indexes = Indexes::with(&LANTERNS_AND)?;
    // Likeness alone, and one candidate from each of its two queries.
    let narrow = SearchOptions { candidates: 1, ..no_dial() };
    let alone = indexes.search("lantern", &unbound(&[]), &narrow)?;
    assert_eq!(records(&alone.lines), ["lantern"]);

    for (work, brought) in [("work-sail", "lantern-sail"), ("work-rope", "lantern-rope")] {
        let active = [holds(work)];
        let leaning = SearchOptions { lean: 0.5, ..narrow };
        let answer = indexes.search("lantern", &with_active(&active), &leaning)?;
        assert!(records(&answer.lines).contains(&brought), "{work}: {:?}", records(&answer.lines));
        let line = answer.lines.iter().find(|line| line.record == brought).ok_or("a line")?;
        assert_eq!(line.near.as_deref(), Some(work));
        assert_eq!(answer.asked.leaned_toward.len(), 1);
    }
    Ok(())
}

#[test]
fn an_active_thing_joined_to_nothing_still_biases_a_search() -> Tested {
    let mut indexes = Indexes::with(&LANTERNS_AND)?;
    indexes.vectors.hold("intention-a", SearchedKind::Intention, counted("rope rope rope lantern"))?;
    let intention = ActiveThing { kind: SearchedKind::Intention, ..holds("intention-a") };
    let options = SearchOptions { limit: 100, lean: 0.9, ..SearchOptions::default() };
    // The model knows the word inside a longer one, which no record holds, so likeness orders alone.
    let query = "lanternfish";
    let position = |answer: &Answer, record: &str| records(&answer.lines).iter().position(|found| *found == record);

    let without = indexes.search(query, &unbound(&[]), &options)?;
    assert!(position(&without, "lantern-sail") > position(&without, "lantern-rope"));
    assert!(position(&without, "work-rope") > position(&without, "lantern-sail"));
    let with = indexes.search(query, &with_active(&[intention]), &options)?;
    assert!(position(&with, "work-rope") < position(&with, "lantern-sail"), "{:?}", records(&with.lines));
    assert!(with.lines.iter().all(|line| line.shares.is_empty()), "and no tie had a part in it");
    Ok(())
}

#[test]
fn what_the_session_waits_on_the_person_for_leans_the_query_and_is_not_held() -> Tested {
    let mut indexes = Indexes::with(&LANTERNS_AND)?;
    indexes.index.hand_in(&made_up::task("mine", "Nothing it knows"))?;
    indexes.relate("depends_on", "mine", "work-rope")?;
    let waited_for = ActiveThing { comes_by: ComesBy::WaitsOnThePerson, ..holds("work-rope") };
    let active = [holds("mine"), waited_for];
    let answer =
        indexes.search("lantern", &with_active(&active), &SearchOptions { limit: 100, ..Default::default() })?;
    assert_eq!(answer.asked.leaned_toward.iter().map(|(record, _)| record.as_str()).collect::<Vec<_>>(), ["work-rope"]);
    let line = answer.lines.iter().find(|line| line.record == "work-rope").ok_or("a line")?;
    assert_eq!(line.held_by, None);
    let placing = line.placing.as_ref().ok_or("placed")?;
    assert!(placing.leaning.is_some(), "it is not left out of the leaning list");
    assert!(placing.lift > 0.0);
    assert_eq!(answer.asked.active, [(SearchedKind::Task, 1)]);
    assert_eq!(answer.asked.waits_on_the_person_for, [(SearchedKind::Task, 1)]);
    Ok(())
}

#[test]
fn a_searcher_whose_only_vector_is_on_its_scope_leans_toward_the_scope() -> Tested {
    let mut indexes = Indexes::with(&LANTERNS_AND)?;
    indexes.vectors.hold("scope-ropes", SearchedKind::Scope, counted("rope rope rope lantern"))?;
    let answer = indexes.search("lantern", &unbound(&["scope-ropes"]), &no_dial())?;
    assert_eq!(answer.asked.leaned_toward[0].0, "scope-ropes");
    let near: Vec<&str> =
        answer.lines.iter().filter(|line| line.near.is_some()).map(|line| line.record.as_str()).collect();
    assert_eq!(near, ["work-rope"], "it stood behind lantern-sail and stands before it");
    Ok(())
}

#[test]
fn the_vector_index_is_asked_twice_however_much_is_active() -> Tested {
    let mut indexes = Indexes::with(&LANTERNS_AND)?;
    let active = LANTERNS_AND.map(|(id, _)| holds(id));
    indexes.search("lantern", &with_active(&active), &SearchOptions::default())?;
    assert_eq!(indexes.vectors.asked.borrow().len(), 2);
    Ok(())
}

#[test]
fn with_the_lean_at_nothing_the_vector_index_is_asked_once_and_for_no_vector() -> Tested {
    let mut indexes = Indexes::with(&LANTERNS_AND)?;
    let active = [holds("work-rope")];
    // It gives its state and answers the one query, and would fail at any call more.
    indexes.vectors.breaks_after.set(Some(2));
    let answer =
        indexes.search("lantern", &with_active(&active), &SearchOptions { lean: 0.0, ..Default::default() })?;
    indexes.vectors.breaks_after.set(None);
    assert!(answer.likeness_off.is_none(), "{:?}", answer.likeness_off);
    assert_eq!(indexes.vectors.asked.borrow().len(), 1);
    assert_eq!(answer.asked.leaned_toward, []);

    indexes.vectors.asked.borrow_mut().clear();
    indexes.search("lantern", &unbound(&["a scope with no vector"]), &SearchOptions::default())?;
    assert_eq!(indexes.vectors.asked.borrow().len(), 1, "nor with nothing to lean toward");
    Ok(())
}

#[test]
fn a_record_that_only_takes_the_place_of_what_the_session_holds_is_not_said_to_be_near_its_work() -> Tested {
    let mut indexes =
        Indexes::with(&[("mine", "lantern rope"), ("second", "lantern lantern rope sail"), ("third", "net")])?;
    let active = [holds("mine")];
    let near = |answer: &Answer| -> Vec<(String, Option<String>)> {
        answer.lines.iter().map(|line| (line.record.clone(), line.near.clone())).collect()
    };
    for lean in [1e-6, 1.0 / 3.0] {
        let options = SearchOptions { lean, ..no_dial() };
        let answer = indexes.search("lantern rope", &with_active(&active), &options)?;
        let expected = ["mine", "second", "third"].map(|record| (record.to_owned(), None));
        assert_eq!(near(&answer), expected, "by {lean}");
        assert_eq!(answer.asked.leaned_toward.len(), 1);
    }
    // One that the lean does bring nearer is, though what the session holds stands above it.
    indexes.vectors.hold("third", SearchedKind::Task, counted("lantern rope rope"))?;
    let answer =
        indexes.search("lantern lantern rope", &with_active(&active), &SearchOptions { lean: 0.9, ..no_dial() })?;
    let nearer: Vec<_> = near(&answer).into_iter().filter(|(_, near)| near.is_some()).collect();
    assert_eq!(nearer, [("third".to_owned(), Some("mine".to_owned()))]);
    Ok(())
}

#[test]
fn a_line_that_a_comment_on_its_record_placed_says_what_the_comment_is_near() -> Tested {
    let mut indexes = Indexes::with(&LANTERNS_AND)?;
    // As like the query as two of the tasks, and behind them by its id until the query leans.
    indexes.index.hand_in(&made_up::comment_on_task("on-the-oil", "lantern rope rope", "oil"))?;
    indexes.vectors.hold("on-the-oil", SearchedKind::Comment, counted("lantern rope rope"))?;
    let active = [holds("work-rope")];
    let answer = indexes.search("lantern", &with_active(&active), &no_dial())?;
    let line = answer.lines.iter().find(|line| line.record == "oil").ok_or("a line")?;
    assert_eq!(line.placing.as_ref().map(|by| by.record.as_str()), Some("on-the-oil"));
    assert_eq!(line.near.as_deref(), Some("work-rope"));
    Ok(())
}

#[test]
fn every_active_thing_leans_the_query_by_its_likeness_to_it_and_one_unlike_it_not_at_all() -> Tested {
    let mut indexes = Indexes::with(&LANTERNS_AND)?;
    let active = [holds("work-rope"), holds("oil"), holds("lantern-sail"), holds("work-sail"), holds("lantern-sail")];
    let answer = indexes.search("lantern", &with_active(&active), &SearchOptions::default())?;
    let likeness = |others: f32| 1.0 / (1.0 + others * others).sqrt();
    let expected = [("work-rope", likeness(3.0)), ("lantern-sail", likeness(2.0)), ("work-sail", likeness(3.0))];
    assert_eq!(answer.asked.leaned_toward.len(), 3, "each once, and not the oil");
    for ((record, weight), (expected, likeness)) in answer.asked.leaned_toward.iter().zip(expected) {
        assert_eq!(record, expected);
        assert!((weight - likeness).abs() < 1e-6, "{record}: {weight}");
    }
    Ok(())
}

#[test]
fn what_the_session_holds_and_what_is_on_it_is_not_brought_forward_by_the_leaning_query() -> Tested {
    let mut indexes = Indexes::with(&LANTERNS_AND)?;
    indexes.index.hand_in(&made_up::comment_on_task("on-work", "rope lantern", "work-rope"))?;
    indexes.vectors.hold("on-work", SearchedKind::Comment, counted("rope lantern lantern"))?;
    indexes.index.hand_in(&made_up::comment("on-intention", "rope lantern"))?;
    indexes.relate("concerns", "on-intention", "intention-a")?;
    indexes.vectors.hold("on-intention", SearchedKind::Comment, counted("rope lantern lantern"))?;
    let intention = ActiveThing { kind: SearchedKind::Intention, ..holds("intention-a") };
    let active = [holds("work-rope"), intention];
    let searcher = with_active(&active);
    let held = indexes.index.held_and_on_it(&searcher)?;
    let options = SearchOptions { candidates: 3, lean: 0.9, ..SearchOptions::default() };
    let mut modules = LikenessModules { embedder: &mut indexes.embedder, vector_index: &indexes.vectors };
    let vector = modules.vector_of_query("lantern").map_err(|off| format!("{off:?}"))?;
    let found = indexes.index.candidates_from_two_points(&indexes.vectors, &vector, &searcher, &held, &options, &[])?;
    let found = found.map_err(|off| format!("{off:?}"))?;
    let of = |list: &[Candidate]| list.iter().map(|candidate| candidate.record.clone()).collect::<Vec<_>>();
    assert_eq!(of(&found.leaning), ["lantern-rope", "lantern", "lantern-sail"], "and the list is whole");
    assert_eq!(of(&found.plain), ["lantern", "on-intention", "on-work"], "the plain query brings them");
    Ok(())
}

#[test]
fn a_search_neither_lifts_what_is_on_a_thing_the_session_holds_nor_brings_it_forward_by_the_lean() -> Tested {
    let mut indexes = Indexes::with(&LANTERNS_AND)?;
    indexes.index.hand_in(&made_up::comment("on-intention", "rope lantern"))?;
    indexes.relate("concerns", "on-intention", "intention-a")?;
    indexes.vectors.hold("on-intention", SearchedKind::Comment, counted("rope lantern"))?;
    indexes.vectors.hold("intention-a", SearchedKind::Intention, counted("rope rope lantern"))?;
    let active = [ActiveThing { kind: SearchedKind::Intention, ..holds("intention-a") }];
    let options = SearchOptions { limit: 100, ..SearchOptions::default() };
    let answer = indexes.search("lantern", &with_active(&active), &options)?;
    let line = answer.lines.iter().find(|line| line.record == "on-intention").ok_or("a line")?;
    assert!(!line.shares.is_empty(), "it is tied to what is held");
    let by = line.placing.as_ref().ok_or("placed")?;
    assert_eq!((by.plain.is_some(), by.leaning, by.lift), (true, None, 0.0));
    Ok(())
}

#[test]
fn a_comment_on_a_scope_of_the_session_is_lifted_and_brought_forward_as_any_record_of_that_scope() -> Tested {
    let mut indexes = Indexes::with(&LANTERNS_AND)?;
    let names_it = About { scope: Some("scope-ropes"), ..About::default() };
    indexes.index.hand_in(&made_up::about(made_up::comment("names-it", "rope lantern"), names_it))?;
    indexes.index.hand_in(&made_up::comment("concerns-it", "rope lantern"))?;
    indexes.relate("concerns", "concerns-it", "scope-ropes")?;
    for comment in ["names-it", "concerns-it"] {
        indexes.vectors.hold(comment, SearchedKind::Comment, counted("rope lantern"))?;
    }
    indexes.relate("worked_in", "lantern-rope", "scope-ropes")?;
    indexes.index.hand_in(&made_up::scope("scope-ropes", "Ropes"))?;
    indexes.vectors.hold("scope-ropes", SearchedKind::Scope, counted("rope rope lantern"))?;
    let options = SearchOptions { limit: 100, ..SearchOptions::default() };
    // One that the searcher stands in, and one that is attached to its session.
    let attached = [thing("scope-ropes", SearchedKind::Scope)];
    for searcher in [unbound(&["scope-ropes"]), with_active(&attached)] {
        let answer = indexes.search("lantern", &searcher, &options)?;
        let placed = |record: &str| {
            let line = answer.lines.iter().find(|line| line.record == record);
            line.and_then(|line| line.placing.as_ref()).map(|by| (by.leaning.is_some(), by.lift))
        };
        let task = placed("lantern-rope");
        assert!(matches!(task, Some((true, lift)) if lift > 0.0), "{task:?}");
        assert_eq!([placed("names-it"), placed("concerns-it")], [task, task], "{searcher:?}");
        assert_eq!(placed("scope-ropes"), Some((false, 0.0)), "the scope itself the session holds");
    }
    Ok(())
}

#[test]
fn a_search_reads_once_what_is_on_each_thing_the_session_holds_wherever_likeness_fails_in_it() -> Tested {
    let mut indexes = Indexes::with(&LANTERNS_AND)?;
    let active = [holds("work-rope"), holds("work-sail")];
    let mut failed = 0;
    // Whole, and with a vector index that breaks at one call after another.
    for breaks_after in [None].into_iter().chain((0..12).map(Some)) {
        indexes.vectors.is_broken.set(false);
        indexes.vectors.breaks_after.set(breaks_after);
        let modules = LikenessModules { embedder: &mut indexes.embedder, vector_index: &indexes.vectors };
        let search = |index: &SearchIndex| {
            index.search("lantern", &with_active(&active), &SearchOptions::default(), Ok(modules), Some(0))
        };
        let (answer, run) = made_up::statements_of(&mut indexes.index, search);
        let answer = answer?;
        failed += usize::from(answer.likeness_off.is_some());
        assert!(answer.likeness_off.is_some() || !answer.asked.leaned_toward.is_empty());
        for held in ["work-rope", "work-sail"] {
            let on_it = format!("SELECT DISTINCT record FROM tie WHERE thing = '{held}'");
            let read = run.iter().filter(|statement| statement.starts_with(&on_it)).count();
            assert_eq!(read, 1, "{held}, with a vector index that breaks after {breaks_after:?}");
        }
    }
    assert!((1..12).contains(&failed), "it failed at each call in turn, and then at none: {failed}");
    Ok(())
}

#[test]
fn with_the_dial_and_the_lean_at_nothing_the_order_is_the_order_by_text() -> Tested {
    let mut indexes = Indexes::with(&LANTERNS_AND)?;
    indexes.relate("depends_on", "oil", "work-rope")?;
    indexes.relate("depends_on", "lantern-rope", "work-rope")?;
    let active = [holds("work-rope")];
    let nothing = SearchOptions { lean: 0.0, ..no_dial() };
    let of_session = indexes.search("lantern sail", &with_active(&active), &nothing)?;
    let of_no_one = indexes.search("lantern sail", &unbound(&[]), &nothing)?;
    assert_eq!(records(&of_session.lines), records(&of_no_one.lines));
    let ranks: Vec<usize> = of_session.lines.iter().flat_map(|line| &line.placing).map(|by| by.rank_by_text).collect();
    assert_eq!(ranks, (1..=ranks.len()).collect::<Vec<_>>());
    assert!(of_session.lines.iter().all(|line| line.near.is_none()));
    Ok(())
}
