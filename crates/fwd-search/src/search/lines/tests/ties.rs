//! How a line says that its record is tied to the session's work, or near it.

use super::*;

#[test]
fn a_line_says_how_a_record_is_tied_to_the_sessions_work() -> Tested {
    let mut quay = at_work()?;
    for (id, kind, to) in [
        ("tied-dep", "depends_on", "workMine-task"),
        ("tied-rel", "relates_to", "workHers-task"),
        ("tied-dis", "discovered_from", "workMine-task"),
        ("tied-mot", "motivated_by", "workMine-task"),
        ("tied-stp", "step_of", "workMine-task"),
        ("tied-men", "mention", "workMine-task"),
        ("tied-sub", "subtask_of", "workMine-task"),
        ("both-dep", "depends_on", "needed00-task"),
        ("both-sub", "subtask_of", "parent00-task"),
        ("both-cit", "cites", "decision-12"),
        ("else-cit", "relates_to", "needed00-task"),
    ] {
        quay.task(id, "A net")?;
        quay.relate(kind, id, to)?;
    }
    quay.add(message("on-tied-comment", false, "A net", [Some("both-cit"), None, None]), "")?;
    quay.add(message("on-work-comment", false, "A net", [Some("workMine-task"), None, None]), "")?;

    let lines = quay.lines(&quay.answer("net", &lead(&[], &WORK), &SearchOptions { limit: 50, ..options() })?)?;
    for (reference, why) in [
        ("tied-dep", "depends on your task workMine"),
        ("tied-rel", "related to your session's task workHers"),
        ("tied-dis", "discovered from your task workMine"),
        ("tied-mot", "motivated by your task workMine"),
        ("tied-stp", "a step of your task workMine"),
        ("tied-men", "mentions your task workMine"),
        ("tied-sub", "part of your task workMine"),
        ("both-dep", "depends on task needed00, as your task workMine does"),
        ("both-sub", "part of the same task as your task workMine"),
        ("both-cit", "cites D12, as your task workMine does"),
        ("else-cit", "related to task needed00, which your task workMine depends on"),
    ] {
        assert!(line_of(&lines, reference).contains(&format!("in no scope; {why}")), "{}", line_of(&lines, reference));
    }
    assert_eq!(
        line_of(&lines, "on-work-"),
        "on-work- comment on task workMine 2026-12-01 · in no scope; its task is part of task parent00, which your question k3Lm9QxT is about; on your task workMine: Wipe glass · A net"
    );

    let lines = quay.lines(&quay.answer("quay oil glass wipes", &lead(&[], &WORK), &options())?)?;
    assert_eq!(
        line_of(&lines, "D12"),
        "D12 decision accepted · governs the whole project; cited by your task workMine: Glass is wiped"
    );
    assert_eq!(
        line_of(&lines, "needed00"),
        "needed00 task open · in no scope; your task workMine depends on it: Buy oil"
    );
    assert_eq!(
        line_of(&lines, "parent00"),
        "parent00 task open · in no scope; your task workMine is part of it: Light the quay"
    );
    Ok(())
}

#[test]
fn a_line_says_how_the_sessions_work_is_tied_to_its_record_and_never_that_it_shares_nothing() -> Tested {
    let mut quay = at_work()?;
    for (kind, from, to) in [
        ("relates_to", "workMine-task", "related0"),
        ("discovered_from", "workMine-task", "surfaced"),
        ("motivated_by", "workMine-task", "motivate"),
        ("step_of", "workMine-task", "stepped0"),
        ("mention", "k3Lm9QxT-question", "mentiond"),
        ("cites", "k3Lm9QxT-question", "askedCit"),
        ("relates_to", "related2", "related0"),
        ("discovered_from", "surface2", "surfaced"),
        ("cites", "motivat2", "motivate"),
    ] {
        for id in [from, to] {
            if !id.contains('-') {
                quay.task(id, "A net")?;
            }
        }
        quay.relate(kind, from, to)?;
    }
    quay.add(message("onStep00", false, "A net of theirs", [Some("stepped0"), None, None]), "")?;
    let limit = SearchOptions { limit: 50, ..options() };
    let mut lines = quay.lines(&quay.answer("net", &lead(&[], &WORK), &limit)?)?;
    // The comment has a line of its own where the task that it is on is not found.
    lines.extend(quay.lines(&quay.answer("theirs", &lead(&[], &WORK), &limit)?)?);
    for (reference, why) in [
        ("related0", "your task workMine is related to it"),
        ("surfaced", "your task workMine was discovered from it"),
        ("motivate", "your task workMine is motivated by it"),
        ("stepped0", "your task workMine is a step of it"),
        ("mentiond", "your question k3Lm9QxT mentions it"),
        ("askedCit", "cited by your question k3Lm9QxT"),
        ("related2", "related to task related0, as your task workMine is"),
        ("surface2", "discovered from task surfaced, as your task workMine was"),
        ("motivat2", "cites task motivate, which your task workMine is motivated by"),
        ("onStep00", "on task stepped0, which your task workMine is a step of"),
    ] {
        let line = line_of(&lines, reference);
        assert!(line.contains(&format!(" · in no scope; {why}: ")), "{line}");
    }
    Ok(())
}

#[test]
fn a_line_that_stands_where_another_records_ties_put_it_is_not_said_to_share_nothing() -> Tested {
    let mut quay = at_work()?;
    quay.decision("decision-7", 7, "Nets hang")?;
    quay.decision("decision-8", 8, "Lines hang")?;
    quay.relate("supersedes", "decision-8", "decision-7")?;
    quay.relate("cites", "workMine-task", "decision-7")?;
    quay.task("sellRope", "Sell a rope")?;
    quay.add(message("c0mment1", false, "Not the coiled rope", [Some("sellRope"), None, None]), "")?;
    quay.relate("concerns", "c0mment1", "decision-7")?;
    let of = |query: &str, reference: &str| -> Result<String, Box<dyn std::error::Error>> {
        Ok(line_of(&quay.lines(&quay.answer(query, &lead(&[], &WORK), &options())?)?, reference))
    };
    for query in ["nets", "D7"] {
        assert_eq!(
            of(query, "D8")?,
            "D8 decision accepted · in place of D7, which it replaced; governs the whole project: Lines hang"
        );
    }
    assert_eq!(
        of("sell coiled rope", "sellRope")?,
        "sellRope task open · in no scope: Sell a rope · comment c0mment1: Not the coiled rope"
    );
    Ok(())
}

#[test]
fn what_a_question_of_the_session_is_about_and_what_waits_on_the_person_are_called_so() -> Tested {
    let mut quay = at_work()?;
    quay.add(made_up::decision("decision-9", 9, "Nets are sold"), "proposed")?;
    quay.task("asks-9-too", "Sell a net")?;
    quay.relate("cites", "asks-9-too", "decision-9")?;
    quay.task("rel-to-parent", "Dry a net")?;
    quay.relate("relates_to", "rel-to-parent", "parent00-task")?;
    let waits = ActiveThing { record: "decision-9", kind: SearchedKind::Decision, comes_by: ComesBy::WaitsOnThePerson };
    let active = [WORK[2], waits];
    let lines = quay.lines(&quay.answer("net sold quay", &lead(&[], &active), &options())?)?;
    assert!(line_of(&lines, "parent00").contains("; your question k3Lm9QxT is about it: Light the quay"));
    assert!(line_of(&lines, "rel-to-p").contains("; related to task parent00, which your question k3Lm9QxT is about: "));
    assert!(line_of(&lines, "asks-9-t").contains("; cites the proposed decision D9: Sell a net"));
    assert_eq!(
        line_of(&lines, "D9"),
        "D9 decision proposed · your session waits on the person for it; governs the whole project: Nets are sold"
    );
    Ok(())
}

#[test]
fn a_link_out_of_what_the_session_holds_is_named_before_one_of_what_it_waits_on_the_person_for() -> Tested {
    let mut quay = at_work()?;
    quay.relate("cites", "needed00-task", "decision-12")?;
    quay.task("also-cit", "A net")?;
    quay.relate("cites", "also-cit", "decision-12")?;
    let waits = ActiveThing { comes_by: ComesBy::WaitsOnThePerson, ..thing("needed00-task", SearchedKind::Task) };
    for (active, whose) in [
        (&[waits, WORK[0]][..], "your task workMine"),
        (&[WORK[0], waits], "your task workMine"),
        (&[waits], "the person's task needed00"),
    ] {
        let lines = quay.lines(&quay.answer("net", &lead(&[], active), &options())?)?;
        assert_eq!(
            line_of(&lines, "also-cit"),
            format!("also-cit task open · in no scope; cites D12, as {whose} does: A net")
        );
    }
    Ok(())
}

#[test]
fn a_record_the_session_waits_on_the_person_for_says_so() -> Tested {
    let mut quay = at_work()?;
    quay.task("waited00", "A net")?;
    quay.relate("cites", "waited00", "decision-12")?;
    let waits = ActiveThing { comes_by: ComesBy::WaitsOnThePerson, ..thing("waited00", SearchedKind::Task) };
    let lines = quay.lines(&quay.answer("net", &lead(&[], &[waits]), &options())?)?;
    assert_eq!(lines[1], "waited00 task open · your session waits on the person for it; in no scope: A net");
    Ok(())
}

#[test]
fn a_result_near_an_active_thing_names_it() -> Tested {
    let mut quay = Quay::new()?;
    quay.scope("scope-lanterns", "Lanterns")?;
    quay.add(made_up::intention("intention-a", "Every rope is coiled"), "open")?;
    quay.task("workRope-task", "Nothing it knows")?;
    quay.add(message("k3Lm9QxT-question", true, "Who?", [None, None, None]), "open")?;
    for (id, text) in
        [("lant0000", "lantern"), ("lantsail", "lantern sail sail"), ("ropelant", "rope rope rope lantern")]
    {
        quay.task(id, text)?;
        quay.put_vector(id, SearchedKind::Task, text)?;
    }
    let near = "rope rope rope lantern";
    let waits = ActiveThing { comes_by: ComesBy::WaitsOnThePerson, ..thing("workRope-task", SearchedKind::Task) };
    for (active, scopes, said) in [
        (vec![thing("workRope-task", SearchedKind::Task)], &[][..], "near your task workRope"),
        (vec![thing("intention-a", SearchedKind::Intention)], &[], "near your intention \"Every rope is coiled\""),
        (vec![thing("k3Lm9QxT-question", SearchedKind::Question)], &[], "near your question k3Lm9QxT"),
        (vec![waits], &[], "near the person's task workRope"),
        (vec![], &["scope-lanterns"][..], "near your scope"),
    ] {
        let (leaner, kind) =
            active.first().map_or(("scope-lanterns", SearchedKind::Scope), |thing| (thing.record, thing.kind));
        quay.put_vector(leaner, kind, near)?;
        let leaning = SearchOptions { lean: 0.9, dial: 0.0, ..options() };
        let answer = quay.answer_by_likeness("lantern", &lead(scopes, &active), &leaning)?;
        let lines = quay.lines(&answer)?;
        assert_eq!(line_of(&lines, "ropelant"), format!("ropelant task open · in no scope; {said}: {near}"));
        quay.put_vector(leaner, kind, "")?;
    }
    Ok(())
}
