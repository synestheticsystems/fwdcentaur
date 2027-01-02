//! What the session of a searcher does to the order: how far its work lifts a record, and which lines it does not move.

use super::*;

#[test]
fn two_searchers_in_two_scopes_get_two_orders_for_one_query() -> Tested {
    let mut scratch = with_tasks(&["task-a", "task-b", "task-quay", "task-mole"])?;
    scratch.relate("worked_in", "task-quay", "scope-quay")?;
    scratch.relate("worked_in", "task-mole", "scope-mole")?;
    let found = by_words(&["task-a", "task-b", "task-quay", "task-mole"]);
    let quay = order(&scratch, &found, &unbound(&["scope-quay"]), &everything())?;
    let mole = order(&scratch, &found, &unbound(&["scope-mole"]), &everything())?;
    assert_eq!(records(&quay.lines), ["task-quay", "task-a", "task-b", "task-mole"]);
    assert_eq!(records(&mole.lines), ["task-mole", "task-a", "task-b", "task-quay"]);
    assert_eq!(line(&quay, "task-quay").shares[0].standing, Standing::Scope);
    Ok(())
}

#[test]
fn two_sessions_in_one_scope_with_different_work_get_two_orders() -> Tested {
    let mut scratch = with_tasks(&["task-a", "part-one", "part-two", "work-one", "work-two"])?;
    for task in ["work-one", "work-two", "part-one", "part-two", "task-a"] {
        scratch.relate("worked_in", task, "scope-quay")?;
    }
    scratch.relate("depends_on", "part-one", "work-one")?;
    scratch.relate("depends_on", "part-two", "work-two")?;
    let found = by_words(&["task-a", "part-one", "part-two"]);
    let of_session = |active: &[ActiveThing<'_>]| {
        let searcher = lead(&["scope-quay"], active);
        order(&scratch, &found, &searcher, &everything())
    };
    let one = of_session(&[holds("work-one")])?;
    let two = of_session(&[holds("work-two")])?;
    assert_eq!(records(&one.lines), ["part-one", "task-a", "part-two"]);
    assert_eq!(records(&two.lines), ["part-two", "task-a", "part-one"]);
    Ok(())
}

#[test]
fn two_searchers_in_two_projects_get_two_orders_when_every_project_is_searched() -> Tested {
    let mut scratch = with_tasks(&["here-1", "here-2"])?;
    for id in ["there-1", "there-2"] {
        scratch.hand_in(&VersionedRecord { project: "project-b", ..made_up::task(id, id) })?;
    }
    let found = by_words(&["here-1", "there-1", "here-2", "there-2"]);
    let every = SearchOptions { every_project: true, ..everything() };
    let here = order(&scratch, &found, &unbound(&[]), &every)?;
    let there = order(&scratch, &found, &Searcher { project: "project-b", ..unbound(&[]) }, &every)?;
    assert_eq!(records(&here.lines), ["here-1", "here-2", "there-1", "there-2"]);
    assert_eq!(records(&there.lines), ["there-1", "there-2", "here-1", "here-2"]);
    let share = &line(&there, "there-1").shares[0];
    assert_eq!((share.thing.as_str(), share.carried_by, share.in_reach), ("project-b", 2, 4));
    assert_eq!(share.weight, 0.5);
    Ok(())
}

#[test]
fn no_result_rises_further_than_the_dial_times_its_lift() -> Tested {
    let (tasks, scratch) = numbered(30);
    let mut scratch = scratch?;
    for (n, task) in tasks.iter().enumerate() {
        for (every, scope) in [(2, "scope-common"), (7, "scope-rare"), (15, "scope-rarest")] {
            if n % every == every - 1 {
                scratch.relate("worked_in", task, scope)?;
            }
        }
    }
    let searcher = unbound(&["scope-common", "scope-rare", "scope-rarest"]);
    let found = by_words(&tasks.iter().map(String::as_str).collect::<Vec<_>>());
    for dial in [0.0, 3.0, 12.0, 40.0] {
        let mut stands_on = StandsOn::of(&scratch, &searcher, searcher.reach(false))?;
        let placed = scratch.placed_by_the_dial(&found.joined, &searcher, &HashSet::new(), &mut stands_on, dial)?;
        let mut rose = 0.0_f64;
        for (place, line) in (1..).zip(&placed) {
            let by = line.placing.as_ref().ok_or("placed")?;
            let risen = by.rank_by_text as f64 - f64::from(place);
            assert!(risen <= dial * by.lift + 1e-9, "{} rose {risen} by {} at {dial}", line.record, by.lift);
            rose = rose.max(risen);
        }
        assert_eq!(rose > 0.0, dial > 0.0, "at {dial}");
    }
    Ok(())
}

#[test]
fn the_best_match_without_the_session_keeps_its_line() -> Tested {
    let (tasks, scratch) = numbered(12);
    let mut scratch = scratch?;
    for (n, task) in tasks.iter().enumerate().skip(4) {
        scratch.relate("worked_in", task, if n % 2 == 0 { "scope-quay" } else { "scope-mole" })?;
    }
    scratch.hand_in(&made_up::decision("decision-7", 7, "Lanterns"))?;
    scratch.hand_in(&made_up::decision("decision-8", 8, "Lanterns"))?;
    scratch.relate("supersedes", "decision-8", "decision-7")?;
    scratch.hand_in(&made_up::comment_on_task("comment-a", "Seven were dark", "task-00"))?;

    let searcher = unbound(&["scope-quay", "scope-mole"]);
    let options = SearchOptions { limit: 3, dial: 100.0, ..everything() };
    // The best match itself, one that folds under the task it is on, and one that was replaced.
    for (best, its_line) in [("task-00", "task-00"), ("comment-a", "task-00"), ("decision-7", "decision-8")] {
        let mut brought: Vec<&str> = vec![best];
        brought.extend(tasks.iter().map(String::as_str).filter(|task| *task != best));
        let ordered = order(&scratch, &by_words(&brought), &searcher, &options)?;
        assert_eq!(ordered.lines.len(), 3);
        assert_eq!(records(&ordered.lines[..2]), ["task-04", "task-05"], "the session's work stands above it");
        assert_eq!(ordered.lines[2].record, its_line, "{best}");
        assert!(ordered.lines[2].is_kept && !ordered.lines[0].is_kept);
    }
    // One that the cut would not have taken stands where it stands.
    let roomy = order(&scratch, &by_words(&["task-00", "task-01"]), &searcher, &options)?;
    assert!(!roomy.lines[0].is_kept);
    Ok(())
}

#[test]
fn a_record_that_any_agent_of_the_session_holds_takes_no_lift() -> Tested {
    let mut scratch = with_tasks(&["task-a", "mine", "anothers", "waited-for", "free"])?;
    with_others(&mut scratch, 20)?;
    for task in ["mine", "anothers", "waited-for", "free"] {
        scratch.relate("worked_in", task, "scope-quay")?;
    }
    scratch.relate("depends_on", "mine", "waited-for")?;
    let active = [
        holds("mine"),
        ActiveThing { comes_by: ComesBy::Agent("quay-builder"), ..holds("anothers") },
        ActiveThing { comes_by: ComesBy::WaitsOnThePerson, ..holds("waited-for") },
    ];
    let searcher = lead(&["scope-quay"], &active);
    let found = by_words(&["task-a", "mine", "anothers", "waited-for", "free"]);
    let ordered = order(&scratch, &found, &searcher, &everything())?;
    let of = |record: &str| {
        let line = line(&ordered, record);
        (line.held_by.clone(), line.placing.as_ref().is_some_and(|by| by.lift > 0.0))
    };
    assert_eq!(of("mine"), (Some(HeldBy::Searcher), false));
    assert_eq!(of("anothers"), (Some(HeldBy::Agent("quay-builder".into())), false));
    assert_eq!(of("waited-for"), (None, true), "what waits on the person is lifted and held by no one here");
    assert_eq!(of("free"), (None, true));
    assert_eq!(records(&ordered.lines)[..2], ["waited-for", "free"]);
    Ok(())
}

#[test]
fn a_comment_on_a_record_the_session_holds_does_not_raise_it() -> Tested {
    let mut scratch = with_tasks(&["task-a", "mine", "other"])?;
    with_others(&mut scratch, 20)?;
    scratch.hand_in(&made_up::comment_on_task("on-mine", "Seven were dark", "mine"))?;
    scratch.hand_in(&made_up::comment_on_task("on-other", "Eight were dark", "other"))?;
    for task in ["mine", "other"] {
        scratch.relate("worked_in", task, "scope-quay")?;
    }
    let active = [holds("mine")];
    let searcher = lead(&["scope-quay"], &active);
    let found = by_words(&["task-a", "on-mine", "on-other", "mine", "other"]);
    let ordered = order(&scratch, &found, &searcher, &everything())?;
    assert_eq!(records(&ordered.lines), ["other", "task-a", "mine"]);
    assert_eq!(line(&ordered, "mine").placing.as_ref().map(|by| by.position), Some(2.0), "its comment's rank by text");
    Ok(())
}

#[test]
fn a_comment_on_an_intention_and_a_reply_in_a_question_of_the_session_take_no_lift() -> Tested {
    let mut scratch = with_tasks(&["task-a", "task-b", "anothers"])?;
    with_others(&mut scratch, 20)?;
    scratch.hand_in(&made_up::comment("on-the-intention", "Seven were dark"))?;
    scratch.relate("concerns", "on-the-intention", "intention-a")?;
    let reply = |id: &'static str, thread| {
        let on = About { task: Some("anothers"), thread: Some(thread), ..About::default() };
        made_up::about(made_up::comment(id, "Eight were dark"), on)
    };
    scratch.hand_in(&reply("in-its-question", "question-a"))?;
    let active = [thing("intention-a", SearchedKind::Intention), thing("question-a", SearchedKind::Question)];
    let searcher = with_active(&active);
    let brought = ["task-a", "on-the-intention", "task-b", "in-its-question"];
    let ordered = order(&scratch, &by_words(&brought), &searcher, &everything())?;
    assert_eq!(records(&ordered.lines), brought);
    for record in ["on-the-intention", "in-its-question"] {
        assert!(!line(&ordered, record).shares.is_empty(), "{record} is tied to what is held, and its line says so");
    }

    // A reply in a question that is not the session's is lifted by what it shares.
    scratch.hand_in(&reply("in-anothers-question", "question-b"))?;
    scratch.relate("relates_to", "anothers", "intention-a")?;
    let ordered = order(&scratch, &by_words(&["task-a", "in-anothers-question"]), &searcher, &everything())?;
    assert_eq!(records(&ordered.lines), ["in-anothers-question", "task-a"]);
    Ok(())
}

#[test]
fn a_result_that_shares_nothing_is_still_in_the_answer() -> Tested {
    let mut scratch = with_tasks(&["shares", "shares-nothing", "nor-this"])?;
    scratch.relate("worked_in", "shares", "scope-quay")?;
    let found = by_words(&["shares-nothing", "nor-this", "shares"]);
    let ordered = order(&scratch, &found, &unbound(&["scope-quay"]), &SearchOptions { dial: 100.0, ..everything() })?;
    assert_eq!(records(&ordered.lines), ["shares", "shares-nothing", "nor-this"]);
    assert_eq!(line(&ordered, "nor-this").shares, []);
    Ok(())
}

#[test]
fn the_leaning_query_pushes_no_best_match_out_of_the_printed_lines() -> Tested {
    let scratch = with_tasks(&["leaned-1", "leaned-2", "leaned-3", "best"])?;
    // By words and by the leaning query each of three stands above the best match by the plain one.
    let leaned = ranked(&["leaned-1", "leaned-2", "leaned-3"]);
    let words = [Candidate { record: "leaned-1".into(), rank: 2 }, Candidate { record: "leaned-2".into(), rank: 3 }];
    let joined = crate::search::candidates::joining::join(&words, &ranked(&["best"]), &leaned);
    let found = BroughtForward { looked_up: Vec::new(), joined };
    let ordered = order(&scratch, &found, &unbound(&[]), &SearchOptions { limit: 2, ..everything() })?;
    assert_eq!(records(&ordered.lines), ["leaned-1", "best"]);
    assert!(ordered.lines[1].is_kept);
    Ok(())
}
