//! The lines of comments, and of what comments are on.

use super::*;
use crate::search::made_up::search_by;
use fwd_core::search_contract::likeness::{LikenessAsk, NearestRecords};

#[test]
fn a_comment_has_the_ties_of_what_it_is_on_said_of_that() -> Tested {
    let mut quay = at_work()?;
    quay.task("both-cit", "Trim wicks")?;
    quay.relate("cites", "both-cit", "decision-12")?;
    quay.add(message("on-tied-comment", false, "A net", [Some("both-cit"), None, None]), "")?;
    quay.task("both-sub", "Trim wicks")?;
    quay.relate("subtask_of", "both-sub", "parent00-task")?;
    quay.add(message("on-part-comment", false, "A net", [Some("both-sub"), None, None]), "")?;
    let lines = quay.lines(&quay.answer("net", &lead(&[], &WORK), &options())?)?;
    assert_eq!(
        line_of(&lines, "on-tied-"),
        "on-tied- comment on task both-cit 2026-12-01 · in no scope; its task cites D12, as your task workMine does: Trim wicks · A net"
    );
    assert!(line_of(&lines, "on-part-").contains("its task is part of the same task as your task workMine:"));
    Ok(())
}

#[test]
fn a_comments_line_names_what_it_is_on_its_day_and_twelve_of_its_words_at_the_most() -> Tested {
    let mut quay = Quay::new()?;
    quay.scope("scope-lanterns", "Lanterns")?;
    quay.task("aZ-9_bQ7-count", "Count crates")?;
    quay.work_in("aZ-9_bQ7-count", "scope-lanterns")?;
    let long = "We went down to the quay at noon and looked at each one there. Two nets were torn, and the third net was not there at all when we came by.";
    quay.add(message("comment-a", false, long, [Some("aZ-9_bQ7-count"), None, None]), "")?;
    quay.decision("decision-12", 12, "Crates are counted")?;
    quay.add(message("comment-b", false, "No nets here", [None, Some("decision-12"), None]), "")?;
    quay.add(
        message(
            "question-a",
            true,
            "Which of all the many nets that hang there on the long wall by the gate are ours?",
            [None, None, None],
        ),
        "open",
    )?;
    let lines = quay.lines(&quay.answer("nets", &unbound(&[]), &options())?)?;
    assert_eq!(
        line_of(&lines, "comment- comment on task"),
        "comment- comment on task aZ-9_bQ7 2026-12-01 · scope Lanterns, not yours: Count crates · …Two nets were torn, and the third net was not there at…"
    );
    assert_eq!(
        line_of(&lines, "comment- comment on decision"),
        "comment- comment on decision D12 2026-12-01 · in no scope: Crates are counted · No nets here"
    );
    assert_eq!(
        line_of(&lines, "question"),
        "question question open · in no scope: Which of all the many nets that hang there on the long…"
    );
    Ok(())
}

/// Most records of the quay hold "clock", so it is not asked for where likeness brings records.
#[test]
fn a_record_that_likeness_brings_is_not_there_by_likeness_only_when_it_holds_a_common_word_of_the_query() -> Tested {
    let mut quay = Quay::new()?;
    let long = "We went down to the quay at noon and looked at each one there. The clock had stopped.";
    quay.add(message("c0mment1", false, long, [None, None, None]), "")?;
    quay.task("aZ-9_bQ7-ropes", "Coil the ropes")?;
    for query in ["clock", "clock zebra"] {
        let likeness = |_: &LikenessAsk| {
            Ok(NearestRecords {
                plain: vec!["c0mment1".to_owned(), "aZ-9_bQ7-ropes".to_owned()],
                leaning: Vec::new(),
                leaned_toward: Vec::new(),
                waiting: Some(0),
                plain_short_by: 0,
                leaning_short_by: 0,
            })
        };
        let answer = search_by(&quay.index, query, &unbound(&[]), &options(), likeness)?;
        assert_eq!(
            quay.lines(&answer)?[1..],
            [
                "c0mment1 comment 2026-12-01 · in no scope: …The clock had stopped.",
                "aZ-9_bQ7 task open · in no scope; likeness only: Coil the ropes",
            ],
            "{query}"
        );
    }
    Ok(())
}

#[test]
fn a_line_with_a_comment_folded_under_it_ends_with_a_few_of_its_words() -> Tested {
    let mut quay = Quay::new()?;
    quay.task("aZ-9_bQ7-count", "Mend the net")?;
    quay.add(message("c0mment1", false, "The net is mended", [Some("aZ-9_bQ7-count"), None, None]), "")?;
    let lines = quay.lines(&quay.answer("net", &unbound(&[]), &options())?)?;
    assert_eq!(lines[1..], ["aZ-9_bQ7 task open · in no scope: Mend the net · comment c0mment1: The net is mended"]);
    Ok(())
}

#[test]
fn a_comment_on_a_replaced_decision_says_that_it_was_replaced_and_by_which() -> Tested {
    let mut quay = Quay::new()?;
    quay.decision("decision-7", 7, "Crates are counted")?;
    quay.decision("decision-8", 8, "Crates are weighed")?;
    quay.relate("supersedes", "decision-8", "decision-7")?;
    quay.add(message("c0mment1", false, "Even with the net", [None, Some("decision-7"), None]), "")?;
    let lines = quay.lines(&quay.answer("net", &unbound(&[]), &options())?)?;
    assert_eq!(
        lines[1..],
        ["c0mment1 comment on decision D7 2026-12-01 · D7 was replaced by D8; in no scope: Crates are counted · Even with the net"]
    );
    Ok(())
}

#[test]
fn a_comment_prints_the_scope_it_names_whether_it_is_on_something_or_on_nothing() -> Tested {
    let mut quay = Quay::new()?;
    quay.scope("scope-lanterns", "Lanterns")?;
    quay.scope("scope-sails", "Sails")?;
    quay.task("sailTask", "Mend a sail")?;
    quay.work_in("sailTask", "scope-sails")?;
    quay.add(message("onSailTk", false, "Three net", [Some("sailTask"), None, Some("scope-lanterns")]), "")?;
    quay.add(message("inScope0", false, "One net", [None, None, Some("scope-lanterns")]), "")?;
    quay.add(message("onNothng", false, "Two net", [None, None, None]), "")?;
    let lines = quay.lines(&quay.answer("net", &unbound(&["scope-lanterns"]), &options())?)?;
    assert_eq!(line_of(&lines, "inScope0"), "inScope0 comment 2026-12-01 · your scope: One net");
    assert_eq!(
        line_of(&lines, "onSailTk"),
        "onSailTk comment on task sailTask 2026-12-01 · your scope: Mend a sail · Three net"
    );
    assert_eq!(
        line_of(&lines, "onNothng"),
        "onNothng comment 2026-12-01 · in no scope; shares nothing with your work: Two net"
    );
    Ok(())
}

#[test]
fn a_comment_on_a_message_gives_that_messages_opening_where_a_title_would_stand() -> Tested {
    let mut quay = Quay::new()?;
    let asks = "Which of all the many ropes that hang there on the long wall are ours?";
    quay.add(message("asks0000", true, asks, [None, None, None]), "open")?;
    let reply = About { thread: Some("asks0000"), ..About::default() };
    quay.add(made_up::about(made_up::comment("reply000", "Only the net"), reply), "")?;
    let lines = quay.lines(&quay.answer("net", &unbound(&[]), &options())?)?;
    assert_eq!(
        lines[1],
        "reply000 comment on question asks0000 2026-12-01 · in no scope: Which of all the many ropes that hang there on the long… · Only the net"
    );
    Ok(())
}

#[test]
fn a_folded_comment_that_the_reader_does_not_have_is_not_printed() -> Tested {
    let mut quay = Quay::new()?;
    quay.task("task-001", "Mend a net")?;
    quay.add(message("c0mment1", false, "The rope is mended", [Some("task-001"), None, None]), "")?;
    let answer = quay.answer("net rope", &unbound(&[]), &options())?;
    let with_it = "task-001 task open · in no scope: Mend a net · comment c0mment1: The rope is mended";
    assert_eq!(quay.lines(&answer)?[1], with_it);
    quay.hide("c0mment1");
    assert_eq!(quay.lines(&answer)?[1], "task-001 task open · in no scope: Mend a net");
    Ok(())
}

#[test]
fn a_comment_on_what_has_moved_to_another_project_names_it_by_its_reference_alone_unless_every_project_is_searched(
) -> Tested {
    let mut quay = Quay::new()?;
    quay.task("aZ-9_bQ7-count", "Count crates")?;
    quay.add(message("c0mment1", false, "The net is mended", [Some("aZ-9_bQ7-count"), None, None]), "")?;
    quay.show_in("aZ-9_bQ7-count", "project-b", SearchedKind::Task);
    for (every_project, line) in [
        (false, "c0mment1 comment on aZ-9_bQ7 2026-12-01 · in no scope: The net is mended"),
        (true, "c0mment1 comment on task aZ-9_bQ7 2026-12-01 · in no scope: Count crates · The net is mended"),
    ] {
        let options = SearchOptions { every_project, ..options() };
        assert_eq!(quay.lines(&quay.answer("net", &unbound(&[]), &options)?)?[1], line);
    }
    Ok(())
}

#[test]
fn a_comment_on_a_task_that_moved_names_a_scope_of_the_other_project_by_its_reference_alone() -> Tested {
    let mut quay = Quay::new()?;
    quay.scope("aNch0r5-scope", "Anchors")?;
    quay.task("aZ-9_bQ7-count", "Count crates")?;
    quay.add(message("c0mment1", false, "The net is mended", [Some("aZ-9_bQ7-count"), None, None]), "")?;
    quay.show_in("aNch0r5-scope", "project-b", SearchedKind::Scope);
    quay.show_in("aZ-9_bQ7-count", "project-b", SearchedKind::Task);
    quay.show_as_held_in("aZ-9_bQ7-count", &["aNch0r5-scope"]);
    for (every_project, starts) in [
        (false, "c0mment1 comment on aZ-9_bQ7 2026-12-01 · scope aNch0r5- of another project, not yours: "),
        (true, "c0mment1 comment on task aZ-9_bQ7 2026-12-01 · scope Anchors, not yours: Count crates · "),
    ] {
        let options = SearchOptions { every_project, ..options() };
        let line = &quay.lines(&quay.answer("net", &unbound(&[]), &options)?)?[1];
        assert_eq!(line, &format!("{starts}The net is mended"));
    }
    Ok(())
}

#[test]
fn a_comment_whose_task_the_reader_does_not_have_names_neither_the_task_nor_its_ties() -> Tested {
    let mut quay = Quay::new()?;
    quay.scope("scope-lanterns", "Lanterns")?;
    quay.task("task-001", "Mend a net")?;
    quay.relate("mention", "task-001", "scope-lanterns")?;
    quay.add(message("c0mment1", false, "The rope is mended", [Some("task-001"), None, None]), "")?;
    let answer = quay.answer("rope", &unbound(&["scope-lanterns"]), &options())?;
    assert_eq!(
        quay.lines(&answer)?[1],
        "c0mment1 comment on task task-001 2026-12-01 · in no scope; its task mentions your scope: Mend a net · The rope is mended"
    );
    quay.hide("task-001");
    assert_eq!(quay.lines(&answer)?[1], "c0mment1 comment 2026-12-01 · in no scope: The rope is mended");
    Ok(())
}
