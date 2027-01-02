//! What a record shares with what its searcher stands on, and what is only tied to that.

use super::*;

#[test]
fn what_the_sessions_tasks_cite_is_one_link_out_can_be_shared_and_is_itself_lifted() -> Tested {
    let mut scratch = with_tasks(&["work", "task-a", "task-b", "parent", "needed", "related"])?;
    scratch.hand_in(&made_up::decision("decision-7", 7, "Lanterns are counted at dusk"))?;
    scratch.hand_in(&made_up::task("cites-it-too", "Trim the lanterns, by D7"))?;
    scratch.relate("cites", "work", "decision-7")?;
    scratch.relate("subtask_of", "work", "parent")?;
    scratch.relate("depends_on", "work", "needed")?;
    scratch.relate("relates_to", "work", "related")?;
    let found = by_words(&["task-a", "task-b", "related", "cites-it-too", "decision-7", "parent", "needed"]);
    let ordered = order(&scratch, &found, &with_active(&[holds("work")]), &everything())?;

    let one_link_out = |by| Standing::OneLinkOut { from: "work".into(), by };
    for (record, thing, tie, by) in [
        ("decision-7", "decision-7", None, TieKind::Cites),
        ("cites-it-too", "decision-7", Some(TieKind::Cites), TieKind::Cites),
        ("parent", "parent", None, TieKind::SubtaskOf),
        ("needed", "needed", None, TieKind::DependsOn),
        ("related", "related", None, TieKind::RelatesTo),
    ] {
        let shares = &line(&ordered, record).shares;
        assert_eq!(shares.len(), 1, "{record}: {shares:?}");
        assert_eq!((shares[0].thing.as_str(), shares[0].tie), (thing, tie), "{record}");
        assert_eq!(shares[0].standing, one_link_out(by), "{record}");
    }
    // Eight records are in reach. The decision is carried by the two that cite it and counts itself.
    let share = &line(&ordered, "decision-7").shares[0];
    assert_eq!((share.carried_by, share.in_reach), (3, 8));
    assert!((share.weight - (8.0_f64 / 3.0).ln() / 8.0_f64.ln()).abs() < 1e-12);
    assert_eq!(records(&ordered.lines)[5..], ["task-a", "task-b"], "all five stand above what shares nothing");
    Ok(())
}

#[test]
fn a_task_is_lifted_by_a_link_to_a_task_of_the_session_whichever_of_the_two_it_was_written_on() -> Tested {
    for kind in ["relates_to", "discovered_from", "motivated_by"] {
        for (from, to) in [("work", "task-b"), ("task-b", "work")] {
            let mut scratch = with_tasks(&["work", "task-a", "task-b"])?;
            with_others(&mut scratch, 20)?;
            scratch.relate(kind, from, to)?;
            let ordered =
                order(&scratch, &by_words(&["task-a", "task-b"]), &with_active(&[holds("work")]), &everything())?;
            assert_eq!(records(&ordered.lines), ["task-b", "task-a"], "{from} {kind} {to}");
        }
    }
    Ok(())
}

#[test]
fn an_active_things_tie_that_is_no_link_out_is_kept_and_lifts_nothing() -> Tested {
    let mut scratch = with_tasks(&["work", "task-a", "stepped", "farther"])?;
    with_others(&mut scratch, 20)?;
    scratch.hand_in(&made_up::comment_on_task("on-stepped", "Seven were dark", "stepped"))?;
    scratch.relate("step_of", "work", "stepped")?;
    scratch.relate("depends_on", "farther", "stepped")?;
    let of = |brought: &[&str], record: &str| -> Result<AnswerLine, Box<dyn std::error::Error>> {
        let ordered = order(&scratch, &by_words(brought), &with_active(&[holds("work")]), &everything())?;
        assert_eq!(records(&ordered.lines), brought);
        Ok(line(&ordered, record).clone())
    };
    let tied = Standing::Tied { from: "work".into(), by: TieKind::StepOf };
    for (record, tie) in [("stepped", None), ("on-stepped", Some(TieKind::Task))] {
        let line = of(&["task-a", record], record)?;
        let shares: Vec<_> = line.shares.iter().map(|share| (share.tie, &share.standing, share.weight)).collect();
        assert_eq!(shares, [(tie, &tied, 0.0)], "{record}");
        assert_eq!(line.placing.map(|by| by.lift), Some(0.0));
    }
    assert_eq!(of(&["task-a", "farther"], "farther")?.shares, [], "the session is not tied to it");

    // By the link out of another active thing it is lifted, though that one is named second.
    scratch.relate("relates_to", "another-1", "stepped")?;
    let active = [holds("work"), holds("another-1")];
    let ordered = order(&scratch, &by_words(&["task-a", "stepped"]), &with_active(&active), &everything())?;
    let from_the_other = Standing::OneLinkOut { from: "another-1".into(), by: TieKind::RelatesTo };
    assert_eq!(line(&ordered, "stepped").shares[0].standing, from_the_other);
    Ok(())
}

#[test]
fn a_record_in_the_scope_of_a_task_of_the_session_is_tied_to_it_by_that_and_is_not_lifted() -> Tested {
    let mut scratch = with_tasks(&["work", "task-a", "beside"])?;
    with_others(&mut scratch, 20)?;
    scratch.hand_in(&made_up::comment_on_task("on-beside", "Seven were dark", "beside"))?;
    for task in ["work", "beside"] {
        scratch.relate("worked_in", task, "scope-mole")?;
    }
    scratch.relate("depends_on", "work", "another-2")?;
    let brought = ["task-a", "on-beside", "another-1"];
    let active = [holds("work")];
    let searcher = lead(&["scope-quay"], &active);
    let ordered = order(&scratch, &by_words(&brought), &searcher, &everything())?;
    assert_eq!(records(&ordered.lines), brought);
    assert_eq!(ordered.scopes_of_its_tasks, ["scope-mole"]);
    let ordered = order(&scratch, &by_words(&["task-a", "beside"]), &searcher, &everything())?;
    let beside = line(&ordered, "beside");
    let shares: Vec<_> = beside.shares.iter().map(|share| (share.tie, &share.standing, share.weight)).collect();
    let tied = Standing::Tied { from: "work".into(), by: TieKind::WorkedIn };
    assert_eq!(shares, [(Some(TieKind::WorkedIn), &tied, 0.0)]);
    assert_eq!(records(&ordered.lines), ["task-a", "beside"]);
    assert_eq!(beside.placing.as_ref().map(|by| by.lift), Some(0.0));
    Ok(())
}

#[test]
fn the_searcher_stands_on_a_scope_that_is_attached_to_its_session_as_on_one_it_is_in() -> Tested {
    let mut scratch = with_tasks(&["task-a", "beside"])?;
    with_others(&mut scratch, 20)?;
    scratch.hand_in(&made_up::scope("scope-quay", "Quay"))?;
    scratch.relate("worked_in", "beside", "scope-quay")?;
    let shares = |searcher: &Searcher<'_>| -> Result<Vec<Share>, Box<dyn std::error::Error>> {
        let ordered = order(&scratch, &by_words(&["task-a", "beside"]), searcher, &everything())?;
        assert_eq!(records(&ordered.lines), ["beside", "task-a"]);
        Ok(line(&ordered, "beside").shares.clone())
    };
    let in_it = shares(&unbound(&["scope-quay"]))?;
    assert_eq!(in_it.iter().map(|share| &share.standing).collect::<Vec<_>>(), [&Standing::Scope]);
    let attached = |comes_by| [ActiveThing { comes_by, ..thing("scope-quay", SearchedKind::Scope) }];
    for comes_by in [ComesBy::Searcher, ComesBy::Agent("quay-builder")] {
        assert_eq!(shares(&with_active(&attached(comes_by)))?, in_it, "{comes_by:?}");
    }
    // One that the session waits on the person for is none of its own.
    let waited_for = shares(&with_active(&attached(ComesBy::WaitsOnThePerson)))?;
    assert_eq!(waited_for[0].standing, Standing::WaitsOnThePerson);
    Ok(())
}

#[test]
fn a_scope_that_every_record_in_reach_holds_in_is_shared_and_lifts_nothing() -> Tested {
    let mut scratch = with_tasks(&["task-a", "task-b"])?;
    for task in ["task-a", "task-b"] {
        scratch.relate("worked_in", task, "scope-quay")?;
    }
    let ordered = order(&scratch, &by_words(&["task-a", "task-b"]), &unbound(&["scope-quay"]), &everything())?;
    for line in &ordered.lines {
        let shares: Vec<_> = line.shares.iter().map(|share| (share.thing.as_str(), share.weight)).collect();
        assert_eq!(shares, [("scope-quay", 0.0)], "and not the project, which says nothing");
    }
    Ok(())
}

#[test]
fn what_a_question_of_the_session_is_about_is_one_link_out() -> Tested {
    let mut scratch = with_tasks(&["task-a", "asked-about", "concerned", "worked-beside"])?;
    let question = About { task: Some("asked-about"), scope: Some("scope-quay"), ..About::default() };
    scratch.hand_in(&made_up::about(made_up::question("question-a", "Which lanterns?"), question))?;
    scratch.relate("concerns", "question-a", "concerned")?;
    scratch.relate("worked_in", "asked-about", "scope-mole")?;
    scratch.relate("worked_in", "worked-beside", "scope-mole")?;
    scratch.hand_in(&made_up::task("in-its-scope", "Coil ropes"))?;
    scratch.relate("worked_in", "in-its-scope", "scope-quay")?;

    let asks = ActiveThing { kind: SearchedKind::Question, ..holds("question-a") };
    let found = by_words(&["task-a", "worked-beside", "in-its-scope", "asked-about", "concerned"]);
    let ordered = order(&scratch, &found, &with_active(&[asks]), &everything())?;
    let shares = |record: &str| -> Vec<String> {
        line(&ordered, record).shares.iter().map(|share| share.thing.clone()).collect()
    };
    assert_eq!(shares("asked-about"), ["asked-about"]);
    assert_eq!(shares("concerned"), ["concerned"]);
    assert_eq!(shares("in-its-scope"), ["scope-quay"]);
    assert_eq!(shares("worked-beside"), NONE, "what the task it is on is tied to is a second link");
    Ok(())
}

#[test]
fn an_active_things_own_links_give_it_no_share_and_what_another_points_at_too_does() -> Tested {
    let mut scratch = with_tasks(&["waited-for", "work"])?;
    with_others(&mut scratch, 20)?;
    scratch.hand_in(&made_up::decision("decision-7", 7, "Lanterns are counted at dusk"))?;
    scratch.relate("cites", "waited-for", "decision-7")?;
    scratch.hand_in(&made_up::comment_on_task("on-waited-for", "Seven were dark", "waited-for"))?;
    let waited_for = ActiveThing { comes_by: ComesBy::WaitsOnThePerson, ..holds("waited-for") };
    let found = by_words(&["another-1", "waited-for", "decision-7"]);
    let things = |line: &AnswerLine| line.shares.iter().map(|share| share.thing.clone()).collect::<Vec<_>>();

    let ordered = order(&scratch, &found, &with_active(&[waited_for]), &everything())?;
    let itself = line(&ordered, "waited-for");
    assert_eq!((things(itself), itself.placing.as_ref().map(|by| by.lift)), (vec![], Some(0.0)));
    assert!(itself.waits_on_the_person && !line(&ordered, "decision-7").waits_on_the_person);
    let cited = line(&ordered, "decision-7");
    assert_eq!(things(cited), ["decision-7"]);
    assert!(cited.shares[0].weight > 0.0, "and what it cites is lifted");

    // Whichever of the two is handed in first.
    scratch.relate("cites", "work", "decision-7")?;
    for active in [[waited_for, holds("work")], [holds("work"), waited_for]] {
        let ordered = order(&scratch, &found, &with_active(&active), &everything())?;
        let shares = &line(&ordered, "waited-for").shares;
        let from_work = Standing::OneLinkOut { from: "work".into(), by: TieKind::Cites };
        assert_eq!(shares.iter().map(|share| &share.standing).collect::<Vec<_>>(), [&from_work]);
    }
    let on_it = order(&scratch, &by_words(&["on-waited-for"]), &with_active(&[waited_for]), &everything())?;
    assert_eq!(things(&on_it.lines[0]), ["waited-for"], "a comment shares the task it is on, and not what that cites");
    Ok(())
}

#[test]
fn a_thing_a_comment_has_from_what_it_is_on_is_told_from_its_own() -> Tested {
    let mut scratch = with_tasks(&["task-a", "task-b"])?;
    scratch.hand_in(&made_up::comment_on_task("comment-a", "Seven were dark", "task-a"))?;
    scratch.relate("worked_in", "task-a", "scope-quay")?;
    let found = by_words(&["comment-a", "task-b"]);
    let ordered = order(&scratch, &found, &unbound(&["scope-quay"]), &everything())?;
    assert!(line(&ordered, "comment-a").shares[0].is_carried);
    let ordered = order(&scratch, &by_words(&["task-a", "task-b"]), &unbound(&["scope-quay"]), &everything())?;
    assert!(!line(&ordered, "task-a").shares[0].is_carried);
    Ok(())
}

#[test]
fn the_searchers_project_weighs_nothing_where_every_record_is_of_it_and_what_carries_it_is_not_gathered() -> Tested {
    let mut scratch = with_tasks(&["task-a", "task-b"])?;
    let found = by_words(&["task-a", "task-b"]);
    for every_project in [false, true] {
        let options = SearchOptions { every_project, ..everything() };
        let ordering = |index: &SearchIndex| order(index, &found, &unbound(&[]), &options);
        let (ordered, run) = made_up::statements_of(&mut scratch, ordering);
        assert!(ordered?.lines.iter().all(|line| line.shares.is_empty()), "what all are of gives no reason");
        let of_the_project: Vec<&String> = run.iter().filter(|statement| statement.contains("'project-a'")).collect();
        let counted = ["SELECT count(*) FROM record WHERE project = 'project-a'"];
        assert_eq!(of_the_project, counted, "once, by its index, in every project: {every_project}");
    }
    Ok(())
}

#[test]
fn the_decision_a_question_is_about_and_the_message_that_opens_its_thread_are_one_link_out() -> Tested {
    let mut scratch = with_tasks(&["task-a"])?;
    with_others(&mut scratch, 20)?;
    scratch.hand_in(&made_up::decision("decision-7", 7, "Lanterns"))?;
    scratch.hand_in(&made_up::question("opens", "Who counts them?"))?;
    let about = About { decision: Some("decision-7"), thread: Some("opens"), ..About::default() };
    scratch.hand_in(&made_up::about(made_up::question("question-a", "And at dawn?"), about))?;
    let active = [thing("question-a", SearchedKind::Question)];
    let brought = by_words(&["task-a", "decision-7", "opens"]);
    let ordered = order(&scratch, &brought, &with_active(&active), &everything())?;
    for (record, by) in [("decision-7", TieKind::Decision), ("opens", TieKind::Thread)] {
        let shares = &line(&ordered, record).shares;
        assert_eq!(shares.len(), 1, "{record}: {shares:?}");
        assert_eq!(shares[0].standing, Standing::OneLinkOut { from: "question-a".into(), by });
        assert!(shares[0].weight > 0.0);
    }
    Ok(())
}

#[test]
fn only_a_task_and_a_question_of_the_session_link_out() -> Tested {
    let mut scratch = with_tasks(&["task-a", "pointed-at", "active-task"])?;
    with_others(&mut scratch, 20)?;
    scratch.hand_in(&made_up::decision("active-decision", 7, "Lanterns"))?;
    scratch.hand_in(&made_up::comment("active-comment", "Seven were dark"))?;
    scratch.hand_in(&made_up::intention("active-intention", "Every lantern is lit"))?;
    scratch.hand_in(&made_up::scope("active-scope", "Lanterns"))?;
    for (record, kind) in [
        ("active-decision", SearchedKind::Decision),
        ("active-comment", SearchedKind::Comment),
        ("active-intention", SearchedKind::Intention),
        ("active-scope", SearchedKind::Scope),
        ("active-task", SearchedKind::Task),
    ] {
        scratch.relate("cites", record, "pointed-at")?;
        let active = [thing(record, kind)];
        let ordered = order(&scratch, &by_words(&["task-a", "pointed-at"]), &with_active(&active), &everything())?;
        let share = &line(&ordered, "pointed-at").shares[0];
        let is_out = matches!(share.standing, Standing::OneLinkOut { .. });
        assert_eq!((is_out, share.weight > 0.0), (kind == SearchedKind::Task, kind == SearchedKind::Task), "{record}");
    }
    Ok(())
}

#[test]
fn a_thing_that_the_session_holds_and_another_of_its_tasks_points_at_is_shared_as_the_sessions_own() -> Tested {
    let mut scratch = with_tasks(&["mine", "work", "task-a"])?;
    scratch.relate("depends_on", "work", "mine")?;
    scratch.relate("depends_on", "task-a", "mine")?;
    let ordered =
        order(&scratch, &by_words(&["task-a"]), &with_active(&[holds("work"), holds("mine")]), &everything())?;
    let shares: Vec<_> = ordered.lines[0].shares.iter().map(|share| (share.thing.as_str(), &share.standing)).collect();
    assert_eq!(shares, [("mine", &Standing::Active)]);
    Ok(())
}

#[test]
fn a_thing_and_the_records_that_carry_it_are_counted_only_where_they_are_in_reach() -> Tested {
    let mut scratch = with_tasks(&["work", "task-a"])?;
    let there = |record| VersionedRecord { project: "project-b", ..record };
    scratch.hand_in(&there(made_up::task("needed-there", "Buy oil")))?;
    scratch.hand_in(&there(made_up::task("needs-it-there", "Fill oil")))?;
    for task in ["work", "task-a", "needs-it-there"] {
        scratch.relate("depends_on", task, "needed-there")?;
    }
    for (every_project, carried_by, in_reach) in [(false, 2, 2), (true, 4, 4)] {
        let options = SearchOptions { every_project, ..everything() };
        let ordered = order(&scratch, &by_words(&["task-a"]), &with_active(&[holds("work")]), &options)?;
        let needed = ordered.lines[0].shares.iter().find(|share| share.thing == "needed-there").ok_or("shared")?;
        assert_eq!((needed.carried_by, needed.in_reach), (carried_by, in_reach), "in every project: {every_project}");
    }
    Ok(())
}
