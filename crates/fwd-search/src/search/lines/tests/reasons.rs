//! What a line says of where its record holds, what must be said of it, and which reasons it has room for.

use super::*;

#[test]
fn a_line_says_where_a_record_holds_before_what_it_says() -> Tested {
    let mut quay = Quay::new()?;
    quay.scope("scope-lanterns", "Lanterns")?;
    quay.scope("scope-sails", "Sails")?;
    quay.scope("scope-ropes", "Ropes")?;
    quay.task("task-one-is-elsewhere", "Mend\n  a net")?;
    quay.work_in("task-one-is-elsewhere", "scope-sails")?;
    quay.task("task-two-is-in-two", "Dry a net")?;
    quay.work_in("task-two-is-in-two", "scope-sails")?;
    quay.work_in("task-two-is-in-two", "scope-ropes")?;
    quay.task("task-3-is-in-none", "Sell a net")?;
    quay.decision("decision-12", 12, "A net is dried")?;
    quay.add(made_up::intention("intention-a", "Every net is dry"), "open")?;
    let answer = quay.answer("net", &unbound(&["scope-lanterns"]), &options())?;
    let lines = quay.lines(&answer)?;
    for expected in [
        "task-one task open · scope Sails, not yours; shares nothing with your work: Mend a net",
        "task-two task open · scope Sails and 1 more, not yours; shares nothing with your work: Dry a net",
        "task-3-i task open · in no scope; shares nothing with your work: Sell a net",
        "D12 decision accepted · governs the whole project; shares nothing with your work: A net is dried",
        "intentio intention open · shares nothing with your work: Every net is dry",
    ] {
        assert_eq!(line_of(&lines, expected.split(' ').next().unwrap_or_default()), expected);
    }
    // A searcher that stands on nothing but its project has nothing to share.
    let lines = quay.lines(&quay.answer("net", &unbound(&[]), &options())?)?;
    assert_eq!(line_of(&lines, "task-3-i"), "task-3-i task open · in no scope: Sell a net");
    Ok(())
}

#[test]
fn a_line_gives_two_reasons_at_the_most_the_rarest_first() -> Tested {
    let mut quay = at_work()?;
    quay.scope("scope-sails", "Sails")?;
    // It is tied to three things, and what fewer records carry comes first.
    for (id, scope) in [("three000", "scope-sails"), ("four0000", "scope-lanterns")] {
        quay.task(id, "A net")?;
        quay.work_in(id, scope)?;
        quay.relate("cites", id, "decision-12")?;
        quay.relate("depends_on", id, "needed00-task")?;
        quay.relate("relates_to", id, "workMine-task")?;
    }
    for id in ["also-cites-1", "also-cites-2"] {
        quay.task(id, "Wind up")?;
        quay.relate("cites", id, "decision-12")?;
    }
    quay.task("also-needs", "Wind up")?;
    quay.relate("depends_on", "also-needs", "needed00-task")?;
    let lines = quay.lines(&quay.answer("net", &lead(&["scope-lanterns"], &WORK), &options())?)?;
    assert_eq!(
        line_of(&lines, "three000"),
        "three000 task open · scope Sails, not yours; related to your task workMine; depends on task needed00, as your task workMine does: A net"
    );
    // That it holds in the searcher's scope is one of the two.
    assert_eq!(line_of(&lines, "four0000"), "four0000 task open · your scope; related to your task workMine: A net");
    Ok(())
}

#[test]
fn a_line_says_what_must_be_said_beside_its_two_reasons() -> Tested {
    let mut quay = at_work()?;
    quay.decision("decision-7", 7, "Glass is not wiped")?;
    quay.relate("supersedes", "decision-12", "decision-7")?;
    quay.relate("cites", "workHers-task", "decision-12")?;
    let searcher = lead(&[], &WORK);
    let lines = quay.lines(&quay.answer("D7 workMine", &searcher, &options())?)?;
    assert_eq!(
        lines[1..],
        [
            "D7 decision accepted · asked for by its number; governs the whole project; shares nothing with your work: Glass is not wiped",
            "D12 decision accepted · in place of D7, which it replaced; governs the whole project; cited by your task workMine: Glass is wiped",
            "workMine task open · asked for by its id; held by you; in no scope; cites D12, as your session's task workHers does; part of task parent00, which your question k3Lm9QxT is about: Wipe glass",
        ]
    );
    Ok(())
}

#[test]
fn a_decision_says_by_which_of_its_addresses_it_was_asked_for() -> Tested {
    let mut quay = Quay::new()?;
    quay.decision("hereD012", 12, "A net hangs")?;
    let there = VersionedRecord { project: "project-b", ..made_up::decision("thereD12-decision", 12, "A net dries") };
    quay.add(there, "accepted")?;
    let every = SearchOptions { every_project: true, ..options() };
    let lines = quay.lines(&quay.answer("D12 or thereD12", &unbound(&[]), &every)?)?;
    assert!(line_of(&lines, "D12").contains(" · asked for by its number; "));
    assert!(line_of(&lines, "thereD12").contains(" · asked for by its id; "));
    let lines = quay.lines(&quay.answer("hereD012 \"D12\"", &unbound(&[]), &options())?)?;
    assert!(line_of(&lines, "D12").contains(" · asked for by its id; "), "a phrase is no address: {lines:?}");
    Ok(())
}

#[test]
fn a_task_in_two_scopes_one_of_them_the_searchers_says_your_scope() -> Tested {
    let mut quay = Quay::new()?;
    quay.scope("scope-lanterns", "Lanterns")?;
    quay.scope("scope-sails", "Sails")?;
    quay.task("task-both-scopes", "Mend a net")?;
    quay.work_in("task-both-scopes", "scope-sails")?;
    quay.work_in("task-both-scopes", "scope-lanterns")?;
    let lines = quay.lines(&quay.answer("net", &unbound(&["scope-lanterns"]), &options())?)?;
    assert_eq!(lines[1], "task-bot task open · your scope: Mend a net");
    Ok(())
}

#[test]
fn a_searcher_in_several_scopes_is_told_which_of_them_a_line_means() -> Tested {
    let mut quay = Quay::new()?;
    for (id, title) in [("scope-lanterns", "Lanterns"), ("scope-sails", "Sails"), ("ropescope", "Ropes net")] {
        quay.scope(id, title)?;
    }
    for (id, worked_in, mentions) in [
        ("in-one00", &["scope-sails"][..], None),
        ("in-both0", &["scope-lanterns", "scope-sails"], None),
        ("mentions", &[], Some("scope-sails")),
        ("unreadof", &["ropescope"], None),
    ] {
        quay.task(id, "A net")?;
        for scope in worked_in {
            quay.work_in(id, scope)?;
        }
        if let Some(scope) = mentions {
            quay.relate("mention", id, scope)?;
        }
    }
    quay.add(made_up::governing(made_up::decision("decision-12", 12, "A net dries"), "scope-lanterns"), "accepted")?;
    let all = SearchOptions { limit: 50, ..options() };
    let of = |quay: &Quay, scopes: &[&str]| -> Result<Vec<String>, Box<dyn std::error::Error>> {
        quay.lines(&quay.answer("net", &unbound(scopes), &all)?)
    };
    let lines = of(&quay, &["scope-lanterns", "scope-sails", "ropescope"])?;
    for (reference, why) in [
        ("in-one00", "your scope Sails"),
        ("in-both0", "your scope Lanterns; worked in your scope Sails"),
        ("mentions", "in no scope; mentions your scope Sails"),
        ("D12", "governs your scope Lanterns"),
        // Its own title says which it is.
        ("ropescop", "your scope"),
    ] {
        let line = line_of(&lines, reference);
        assert!(line.contains(&format!(" · {why}: ")), "{why}\n{line}");
    }
    assert!(line_of(&of(&quay, &["scope-sails"])?, "in-one00").contains(" · your scope: "), "where it is the only one");

    quay.does_not_read.insert("ropescope".to_owned());
    let lines = of(&quay, &["scope-lanterns", "ropescope"])?;
    assert!(line_of(&lines, "unreadof").contains(" · your scope ropescop: "), "{lines:#?}");
    Ok(())
}

#[test]
fn a_record_in_a_scope_that_a_task_of_the_session_is_worked_in_says_so_and_not_that_the_scope_is_not_yours() -> Tested {
    let mut quay = at_work()?;
    for (id, title) in [("scope-sails", "Sails net"), ("scope-ropes", "Ropes")] {
        quay.scope(id, title)?;
    }
    quay.work_in("workHers-task", "scope-sails")?;
    quay.work_in("workMine-task", "scope-lanterns")?;
    for (id, scopes) in [
        ("beside00", &["scope-sails"][..]),
        ("beside01", &["scope-ropes", "scope-sails"]),
        ("farther0", &["scope-ropes"]),
    ] {
        quay.task(id, "A net")?;
        for scope in scopes {
            quay.work_in(id, scope)?;
        }
    }
    quay.task("tiedtwo0", "A net")?;
    quay.work_in("tiedtwo0", "scope-sails")?;
    quay.relate("relates_to", "tiedtwo0", "workMine-task")?;
    quay.relate("depends_on", "tiedtwo0", "needed00-task")?;
    quay.task("commente", "Trim wicks")?;
    quay.work_in("commente", "scope-sails")?;
    quay.add(message("c0mment1", false, "Net", [Some("commente"), None, None]), "")?;
    quay.add(message("c0mment2", false, "Net", [None, None, Some("scope-sails")]), "")?;
    quay.add(made_up::governing(made_up::decision("decision-13", 13, "A net dries"), "scope-sails"), "accepted")?;
    let all = SearchOptions { limit: 50, ..options() };
    let lines = quay.lines(&quay.answer("net oil glass", &lead(&["scope-lanterns"], &WORK), &all)?)?;
    let hers = "your session's task workHers is";
    for (reference, why) in [
        ("beside00", format!("scope Sails net, where your session has a task; worked in scope Sails net, as {hers}")),
        (
            "beside01",
            format!("scope Sails net, where your session has a task, and 1 more; worked in scope Sails net, as {hers}"),
        ),
        // Unlike the searcher's own scope, this one is none of the two reasons.
        (
            "tiedtwo0",
            "scope Sails net, where your session has a task; related to your task workMine; depends on task needed00, as your task workMine does".to_owned(),
        ),
        (
            "c0mment1",
            format!("scope Sails net, where your session has a task; its task is worked in scope Sails net, as {hers}"),
        ),
        (
            "c0mment2",
            format!("scope Sails net, where your session has a task; about scope Sails net, which {hers} worked in"),
        ),
        (
            "D13",
            format!(
                "governs scope Sails net, where your session has a task; about scope Sails net, which {hers} worked in"
            ),
        ),
        ("scope-sa", format!("your session has a task in it; {hers} worked in it")),
        ("farther0", "scope Ropes, not yours; shares nothing with your work".to_owned()),
        ("workHers", "held in your session by quay-builder; scope Sails net, where your session has a task".to_owned()),
        (
            "workMine",
            "held by you; your scope; part of task parent00, which your question k3Lm9QxT is about".to_owned(),
        ),
    ] {
        let line = line_of(&lines, reference);
        assert!(line.contains(&format!(" · {why}: ")), "{why}\n{line}");
    }
    Ok(())
}

#[test]
fn the_scope_of_a_task_that_the_session_waits_on_the_person_for_is_not_called_the_sessions() -> Tested {
    let mut quay = at_work()?;
    quay.scope("scope-sails", "Sails")?;
    quay.work_in("needed00-task", "scope-sails")?;
    quay.task("beside00", "A net")?;
    quay.work_in("beside00", "scope-sails")?;
    let waits = ActiveThing { comes_by: ComesBy::WaitsOnThePerson, ..thing("needed00-task", SearchedKind::Task) };
    let of = |quay: &Quay| -> Result<String, Box<dyn std::error::Error>> {
        let lines = quay.lines(&quay.answer("net", &lead(&[], &[waits, WORK[1]]), &options())?)?;
        Ok(line_of(&lines, "beside00"))
    };
    assert_eq!(
        of(&quay)?,
        "beside00 task open · scope Sails, not yours; worked in scope Sails, as the person's task needed00 is: A net"
    );
    // Once one that the session holds is worked there too, that one is named.
    quay.work_in("workHers-task", "scope-sails")?;
    assert_eq!(
        of(&quay)?,
        "beside00 task open · scope Sails, where your session has a task; worked in scope Sails, as your session's task workHers is: A net"
    );
    Ok(())
}

#[test]
fn a_scope_that_is_attached_to_the_session_is_called_the_searchers_with_its_id() -> Tested {
    let mut quay = Quay::new()?;
    quay.scope("scope-sails", "Sails")?;
    quay.task("beside00", "A net")?;
    quay.work_in("beside00", "scope-sails")?;
    for (comes_by, whose_it_is, beside) in [
        (ComesBy::Searcher, "held by you; your scope", "your scope scope-sa"),
        (
            ComesBy::Agent("quay-builder"),
            "held in your session by quay-builder; your scope",
            "your session's scope scope-sa",
        ),
        // What the session waits on the person for it does not hold.
        (
            ComesBy::WaitsOnThePerson,
            "your session waits on the person for it; not your scope",
            "scope Sails, not yours; worked in the person's scope scope-sa",
        ),
    ] {
        let attached = [ActiveThing { comes_by, ..thing("scope-sails", SearchedKind::Scope) }];
        let lines = quay.lines(&quay.answer("net sails", &lead(&[], &attached), &options())?)?;
        assert_eq!(line_of(&lines, "scope-sa"), format!("scope-sa scope active · {whose_it_is}: Sails"));
        assert_eq!(line_of(&lines, "beside00"), format!("beside00 task open · {beside}: A net"));
    }
    Ok(())
}

#[test]
fn only_the_scope_the_searcher_stands_in_is_called_so_without_its_id() -> Tested {
    let mut quay = Quay::new()?;
    for (id, title) in [("scope-lanterns", "Lanterns"), ("scope-sails", "Sails"), ("ropescope", "Ropes")] {
        quay.scope(id, title)?;
    }
    for (id, worked_in, mentions) in [
        ("holds-in", &["scope-lanterns"][..], None),
        ("attached", &["scope-sails"], None),
        ("in-twoof", &["scope-sails", "ropescope"], None),
        ("in-bothh", &["scope-sails", "scope-lanterns"], None),
        ("mentions", &[], Some("scope-lanterns")),
        ("mentionz", &[], Some("scope-sails")),
        ("namesone", &["scope-sails"], Some("scope-lanterns")),
    ] {
        quay.task(id, "A net")?;
        for scope in worked_in {
            quay.work_in(id, scope)?;
        }
        if let Some(scope) = mentions {
            quay.relate("mention", id, scope)?;
        }
    }
    let attached = ["scope-sails", "ropescope"].map(|scope| thing(scope, SearchedKind::Scope));
    let all = SearchOptions { limit: 50, ..options() };
    let lines = quay.lines(&quay.answer("net", &lead(&["scope-lanterns"], &attached), &all)?)?;
    for (reference, why) in [
        ("holds-in", "your scope"),
        ("attached", "your scope scope-sa"),
        ("in-twoof", "your scope scope-sa; worked in your scope ropescop"),
        // The one that the searcher stands in is the nearest, whichever the record has first.
        ("in-bothh", "your scope; worked in your scope scope-sa"),
        ("mentions", "in no scope; mentions your scope"),
        ("mentionz", "in no scope; mentions your scope scope-sa"),
        ("namesone", "your scope scope-sa; mentions your scope"),
    ] {
        assert_eq!(line_of(&lines, reference), format!("{reference} task open · {why}: A net"));
    }
    Ok(())
}

/// The search index is behind: it has each record where it held before.
#[test]
fn a_line_says_nothing_of_a_scope_that_its_record_has_left_nor_that_one_which_came_shares_nothing() -> Tested {
    let mut quay = at_work()?;
    quay.scope("scope-sails", "Sails")?;
    quay.scope("scope-ropes", "Ropes")?;
    quay.work_in("workHers-task", "scope-sails")?;
    for (id, held_in, holds_in) in [
        ("has-left", Some("scope-lanterns"), None),
        ("has-come", None, Some("scope-lanterns")),
        ("stays-in", Some("scope-lanterns"), Some("scope-lanterns")),
        ("leftHers", Some("scope-sails"), Some("scope-ropes")),
        ("cameHers", Some("scope-ropes"), Some("scope-sails")),
    ] {
        quay.task(id, "A net")?;
        if let Some(scope) = held_in {
            quay.work_in(id, scope)?;
        }
        quay.show_as_held_in(id, holds_in.as_slice());
    }
    quay.add(message("onLeft00", false, "Oakum", [Some("has-left"), None, None]), "")?;
    quay.add(made_up::governing(made_up::decision("decision-13", 13, "A net dries"), "scope-lanterns"), "accepted")?;
    quay.show_as_held_in("decision-13", &[]);

    let (searcher, all) = (lead(&["scope-lanterns"], &WORK), SearchOptions { limit: 50, ..options() });
    let mut lines = quay.lines(&quay.answer("net", &searcher, &all)?)?;
    // The comment has a line of its own where the task that it is on is not found.
    lines.extend(quay.lines(&quay.answer("oakum", &searcher, &all)?)?);
    for (reference, where_it_holds) in [
        ("has-left", "in no scope"),
        ("has-come", "your scope"),
        ("stays-in", "your scope"),
        ("leftHers", "scope Ropes, not yours"),
        ("cameHers", "scope Sails, where your session has a task"),
        ("onLeft00", "in no scope"),
        ("D13", "governs the whole project"),
    ] {
        let line = line_of(&lines, reference);
        assert!(line.contains(&format!(" · {where_it_holds}: ")), "{where_it_holds}\n{line}");
    }
    Ok(())
}

#[test]
fn a_decision_says_which_scope_it_governs() -> Tested {
    let mut quay = Quay::new()?;
    quay.scope("scope-lanterns", "Lanterns")?;
    let decision = made_up::decision("decision-12", 12, "Lanterns hang low");
    quay.add(made_up::governing(decision, "scope-lanterns"), "accepted")?;
    let lines = quay.lines(&quay.answer("low", &unbound(&["scope-lanterns"]), &options())?)?;
    assert_eq!(lines[1], "D12 decision accepted · governs your scope: Lanterns hang low");
    Ok(())
}

#[test]
fn a_result_another_agent_of_the_session_holds_says_whose_it_is() -> Tested {
    let quay = at_work()?;
    let lines = quay.lines(&quay.answer("fill wipe", &lead(&[], &WORK), &options())?)?;
    assert_eq!(
        line_of(&lines, "workHers"),
        "workHers task open · held in your session by quay-builder; in no scope: Fill oil"
    );
    assert!(line_of(&lines, "workMine").starts_with("workMine task open · held by you; in no scope"));
    Ok(())
}

#[test]
fn a_result_no_word_matched_says_likeness_only() -> Tested {
    let mut quay = Quay::new()?;
    quay.task("near-one", "Coil the rope")?;
    quay.put_vector("near-one", SearchedKind::Task, "rope")?;
    quay.decision("decision-7", 7, "Coil no rope")?;
    quay.put_vector("decision-7", SearchedKind::Decision, "rope")?;
    quay.decision("decision-8", 8, "Coil every line")?;
    quay.relate("supersedes", "decision-8", "decision-7")?;
    let answer = quay.answer_by_likeness("ropewalk", &unbound(&[]), &options())?;
    let lines = quay.lines(&answer)?;
    assert_eq!(line_of(&lines, "near-one"), "near-one task open · in no scope; likeness only: Coil the rope");
    assert_eq!(
        line_of(&lines, "D8"),
        "D8 decision accepted · in place of D7, which it replaced; governs the whole project: Coil every line",
        "never for one that took another's line"
    );
    let answer = quay.answer_by_likeness("rope", &unbound(&[]), &options())?;
    assert!(!quay.lines(&answer)?.join("\n").contains("likeness only"));
    Ok(())
}

#[test]
fn a_line_that_took_a_replaced_decisions_place_names_the_old_one() -> Tested {
    let mut quay = Quay::new()?;
    for (id, number, title) in
        [("decision-6", 6, "Nets dry"), ("decision-7", 7, "Nets hang"), ("decision-8", 8, "Lines hang")]
    {
        quay.decision(id, number, title)?;
    }
    quay.relate("supersedes", "decision-7", "decision-6")?;
    quay.relate("supersedes", "decision-8", "decision-7")?;
    let lines = quay.lines(&quay.answer("nets", &unbound(&[]), &options())?)?;
    assert_eq!(
        lines[1..],
        ["D8 decision accepted · in place of D6 and D7, which it replaced; governs the whole project: Lines hang"]
    );
    Ok(())
}

#[test]
fn where_replacements_go_round_the_line_of_each_decision_and_of_a_comment_on_one_says_so() -> Tested {
    let mut quay = Quay::new()?;
    for (id, number, title) in [("decision-7", 7, "Nets hang"), ("decision-8", 8, "Nets lie")] {
        quay.decision(id, number, title)?;
    }
    quay.relate("supersedes", "decision-8", "decision-7")?;
    quay.relate("supersedes", "decision-7", "decision-8")?;
    quay.add(message("c0mment1", false, "Even with the rope", [None, Some("decision-7"), None]), "")?;
    let lines = quay.lines(&quay.answer("nets", &unbound(&[]), &options())?)?;
    assert_eq!(
        lines[1..],
        [
            "D7 decision accepted · its replacements go round, so no decision stands in its place; governs the whole project: Nets hang",
            "D8 decision accepted · its replacements go round, so no decision stands in its place; governs the whole project: Nets lie",
        ]
    );
    let lines = quay.lines(&quay.answer("rope", &unbound(&[]), &options())?)?;
    assert!(line_of(&lines, "c0mment1")
        .contains(" · the replacements of D7 go round, so no decision stands in its place; in no scope: "));
    Ok(())
}

#[test]
fn a_reason_that_names_what_the_reader_does_not_have_gives_way_to_the_next() -> Tested {
    let mut quay = at_work()?;
    quay.task("two-ties", "A net")?;
    quay.relate("relates_to", "two-ties", "workHers-task")?;
    quay.relate("cites", "two-ties", "decision-12")?;
    quay.task("also-cites", "Wind up")?;
    quay.relate("cites", "also-cites", "decision-12")?;
    quay.hide("workHers-task");
    let lines = quay.lines(&quay.answer("net", &lead(&[], &WORK), &options())?)?;
    assert_eq!(lines[1], "two-ties task open · in no scope; cites D12, as your task workMine does: A net");
    Ok(())
}

#[test]
fn with_every_project_in_reach_a_line_of_another_project_names_it_and_gives_its_decision_by_id() -> Tested {
    let mut quay = Quay::new()?;
    quay.decision("hereD012", 12, "A net hangs")?;
    let there = VersionedRecord { project: "project-b", ..made_up::decision("thereD12-decision", 12, "A net dries") };
    quay.add(there, "accepted")?;
    let every = SearchOptions { every_project: true, ..options() };
    let lines = quay.lines(&quay.answer("net", &lead(&[], &[]), &every)?)?;
    assert_eq!(
        line_of(&lines, "thereD12"),
        "thereD12 decision accepted · project Shipyard, not yours; governs the whole project; shares nothing with your work: A net dries"
    );
    assert_eq!(line_of(&lines, "D12"), "D12 decision accepted · governs the whole project; your project: A net hangs");
    Ok(())
}

#[test]
fn a_scope_of_another_project_is_named_by_its_reference_alone_unless_every_project_is_searched() -> Tested {
    let mut quay = Quay::new()?;
    quay.add(VersionedRecord { project: "project-b", ..made_up::scope("aNch0r5-scope", "Anchors") }, "active")?;
    quay.task("workMine-task", "Wind the clock")?;
    quay.relate("relates_to", "workMine-task", "aNch0r5-scope")?;
    quay.task("net-task", "Mend a net")?;
    quay.work_in("net-task", "aNch0r5-scope")?;
    quay.task("aboutIt0-task", "Dry a net")?;
    quay.relate("relates_to", "aboutIt0-task", "aNch0r5-scope")?;
    let active = [thing("workMine-task", SearchedKind::Task)];
    for (every_project, scope) in [(false, "scope aNch0r5- of another project"), (true, "scope Anchors")] {
        let options = SearchOptions { every_project, ..options() };
        let lines = quay.lines(&quay.answer("net", &lead(&[], &active), &options)?)?;
        assert_eq!(lines.iter().any(|line| line.contains("Anchors")), every_project, "{lines:?}");
        assert!(line_of(&lines, "net-task").contains(&format!(" · {scope}, not yours; ")), "{lines:?}");
        let shares = format!("; related to {scope}, as your task workMine is");
        assert!(line_of(&lines, "aboutIt0").contains(&shares), "{lines:?}");
    }
    Ok(())
}

#[test]
fn what_a_record_is_near_is_a_second_reason_and_never_a_third() -> Tested {
    let mut quay = at_work()?;
    let near = "rope rope rope lantern";
    for (id, text) in [("lant0000", "lantern"), ("lantsail", "lantern sail sail"), ("ropelant", near)] {
        quay.task(id, text)?;
        quay.put_vector(id, SearchedKind::Task, text)?;
    }
    quay.put_vector("workMine-task", SearchedKind::Task, near)?;
    let leaning = SearchOptions { lean: 0.9, dial: 0.0, ..options() };
    for (kind, thing, reasons) in [
        ("cites", "decision-12", "cites D12, as your task workMine does; near your task workMine"),
        (
            "depends_on",
            "needed00-task",
            "cites D12, as your task workMine does; depends on task needed00, as your task workMine does",
        ),
    ] {
        quay.relate(kind, "ropelant", thing)?;
        let answer = quay.answer_by_likeness("lantern", &lead(&[], &WORK[..1]), &leaning)?;
        let line = answer.lines.iter().find(|line| line.record == "ropelant").ok_or("a line")?;
        assert_eq!(line.near.as_deref(), Some("workMine-task"));
        let lines = quay.lines(&answer)?;
        assert_eq!(line_of(&lines, "ropelant"), format!("ropelant task open · in no scope; {reasons}: {near}"));
    }
    Ok(())
}

#[test]
fn the_tie_to_a_scope_that_the_line_has_said_the_session_has_a_task_in_comes_after_what_the_record_is_near() -> Tested {
    let mut quay = at_work()?;
    let near = "rope rope rope lantern";
    for (id, text) in [("lant0000", "lantern"), ("lantsail", "lantern sail sail"), ("ropelant", near)] {
        quay.task(id, text)?;
        quay.put_vector(id, SearchedKind::Task, text)?;
    }
    quay.put_vector("workMine-task", SearchedKind::Task, near)?;
    quay.scope("scope-sails", "Sails")?;
    for task in ["workMine-task", "ropelant"] {
        quay.work_in(task, "scope-sails")?;
    }
    let leaning = SearchOptions { lean: 0.9, dial: 0.0, ..options() };
    let of = |quay: &mut Quay| -> Result<String, Box<dyn std::error::Error>> {
        let answer = quay.answer_by_likeness("lantern", &lead(&[], &WORK[..1]), &leaning)?;
        Ok(line_of(&quay.lines(&answer)?, "ropelant"))
    };
    let place = "ropelant task open · scope Sails, where your session has a task";
    assert_eq!(
        of(&mut quay)?,
        format!("{place}; near your task workMine; worked in scope Sails, as your task workMine is: {near}")
    );
    // What the record shares comes before both, and what it is near takes the room that is left.
    quay.relate("cites", "ropelant", "decision-12")?;
    assert_eq!(
        of(&mut quay)?,
        format!("{place}; cites D12, as your task workMine does; near your task workMine: {near}")
    );
    Ok(())
}

#[test]
fn a_record_tied_to_the_searchers_scope_that_does_not_hold_in_it_says_how_it_is_tied() -> Tested {
    let mut quay = Quay::new()?;
    quay.scope("scope-lanterns", "Lanterns")?;
    quay.scope("scope-sails", "Sails")?;
    quay.task("mentions", "A net")?;
    quay.work_in("mentions", "scope-sails")?;
    quay.relate("mention", "mentions", "scope-lanterns")?;
    let lines = quay.lines(&quay.answer("net", &unbound(&["scope-lanterns"]), &options())?)?;
    assert_eq!(lines[1], "mentions task open · scope Sails, not yours; mentions your scope: A net");
    Ok(())
}
