//! What is printed where the value of a record does not read: that record has no line, and every other line stands.

use super::*;
use fwd_core::search_contract::health::words_state::WordsLevel;

/// The lines of an answer for a searcher at [`WORK`].
fn at_work_by(quay: &Quay, query: &str) -> Result<Vec<String>, Box<dyn std::error::Error>> {
    quay.lines(&quay.answer(query, &lead(&[], &WORK), &options())?)
}

#[test]
fn a_record_that_does_not_read_has_no_line_and_is_named_apart_from_one_that_is_gone() -> Tested {
    let mut quay = Quay::new()?;
    for id in ["task-001", "task-002", "task-003-of-the-quay", "task-004-of-the-quay"] {
        quay.task(id, "Mend a net")?;
    }
    quay.hide("task-001");
    quay.does_not_read.insert("task-003-of-the-quay".to_owned());
    let lines =
        |quay: &Quay, limit| quay.lines(&quay.answer("net", &unbound(&[]), &SearchOptions { limit, ..options() })?);
    let gone = "1 record brought forward is no longer there";
    assert_eq!(
        lines(&quay, 3)?,
        [
            "1 of 4 in Harbour, for a searcher that is not known, in no scope",
            "task-002 task open · in no scope: Mend a net",
            &format!("fwd: 1 more with --limit 4; {gone}; task-003 was brought forward and could not be read"),
        ],
        "none moves up in its place"
    );
    quay.does_not_read.insert("task-004-of-the-quay".to_owned());
    let several = format!("fwd: {gone}; task-003 and task-004 were brought forward and could not be read");
    assert_eq!(lines(&quay, 6)?[2..], [several]);
    Ok(())
}

#[test]
fn an_answer_whose_every_record_does_not_read_is_not_taken_for_there_being_nothing() -> Tested {
    let mut quay = Quay::new()?;
    quay.task("task-001", "Mend a net")?;
    quay.does_not_read.insert("task-001".to_owned());
    let mut answer = quay.answer("net", &unbound(&[]), &options())?;
    let named = "fwd: task-001 was brought forward and could not be read";
    let none_reads = "fwd: none of what was found could be read";
    let not_nothing = "so do not take it that there is nothing";
    assert_eq!(quay.lines(&answer)?[1..], [named, &format!("{none_reads}, {not_nothing}")]);

    answer.words_state.unreadable = 1;
    assert_eq!(quay.lines(&answer)?[2], format!("{none_reads}, {not_nothing}"), "the first line counts the other");
    answer.words_state.level = WordsLevel::Behind;
    assert_eq!(
        quay.lines(&answer)?[2],
        format!("{none_reads}, and the search index is not level with the store, {not_nothing}; search again later")
    );
    Ok(())
}

#[test]
fn what_a_line_names_and_does_not_read_is_named_by_its_reference_alone() -> Tested {
    let mut quay = at_work()?;
    quay.scope("sails000-scope", "Sails")?;
    quay.add(
        made_up::governing(made_up::decision("masts000-decision", 13, "Masts stand"), "sails000-scope"),
        "accepted",
    )?;
    quay.add(message("mastTalk-comment", false, "Masts lean", [None, Some("masts000-decision"), None]), "active")?;
    quay.task("sailTask-task", "Hoist a flag")?;
    quay.work_in("sailTask-task", "sails000-scope")?;
    quay.task("gullTask-task", "Feed the gulls")?;
    quay.decision("gulls000-decision", 14, "Birds are fed")?;
    quay.relate("cites", "workMine-task", "gulls000-decision")?;
    quay.relate("cites", "gullTask-task", "gulls000-decision")?;
    quay.task("bell0000-task", "Ring the bell")?;
    quay.relate("depends_on", "bell0000-task", "workMine-task")?;

    for unread in ["sails000-scope", "masts000-decision", "gulls000-decision", "workMine-task"] {
        quay.does_not_read.insert(unread.to_owned());
    }
    for (query, reference, line) in [
        (
            "hoist",
            "sailTask",
            "sailTask task open · scope sails000, not yours; shares nothing with your work: Hoist a flag",
        ),
        (
            "lean",
            "mastTalk",
            "mastTalk comment on masts000 2026-12-01 · where it holds could not be read; shares nothing with your \
             work: Masts lean",
        ),
        (
            "gulls",
            "gullTask",
            "gullTask task open · in no scope; cites gulls000, as your record workMine does: Feed the gulls",
        ),
        ("bell", "bell0000", "bell0000 task open · in no scope; depends on your record workMine: Ring the bell"),
    ] {
        assert_eq!(line_of(&at_work_by(&quay, query)?, reference), line);
    }
    let in_sails = quay.answer("bell", &unbound(&["sails000-scope"]), &options())?;
    assert!(quay.lines(&in_sails)?[0].ends_with(", in scope sails000"), "the searcher's own scope too");
    Ok(())
}

#[test]
fn a_comment_that_does_not_read_is_named_on_the_line_it_is_folded_under() -> Tested {
    let mut quay = Quay::new()?;
    quay.task("task-001", "Mend a net")?;
    quay.add(message("c0mment1-net", false, "The net is mended", [Some("task-001"), None, None]), "active")?;
    quay.does_not_read.insert("c0mment1-net".to_owned());
    let lines = quay.lines(&quay.answer("net", &unbound(&[]), &options())?)?;
    assert_eq!(
        lines[1..],
        ["task-001 task open · in no scope: Mend a net · comment c0mment1, which could not be read"]
    );
    Ok(())
}
