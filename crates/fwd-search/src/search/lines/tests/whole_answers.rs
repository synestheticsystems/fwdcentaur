//! An answer as a whole: its first line and its last, and what is printed of a record that is not there any more.

use super::*;
use crate::keeping::search_index::made_up::PROJECT;
use crate::search::searcher::{Searcher, Session};

#[test]
fn an_answer_is_a_first_line_its_results_and_a_last_line() -> Tested {
    let mut quay = Quay::new()?;
    quay.scope("scope-lanterns", "Lanterns")?;
    quay.task("aZ-9_bQ7-count", "Count the lanterns")?;
    quay.work_in("aZ-9_bQ7-count", "scope-lanterns")?;
    quay.decision("decision-12", 12, "Lanterns are counted at dusk")?;
    quay.task("Zp41hWaa-sell", "Sell the old lanterns")?;
    let answer = quay.answer("lanterns", &unbound(&["scope-lanterns"]), &SearchOptions { limit: 2, ..options() })?;
    assert_eq!(
        printed(&answer, &quay, false)?,
        "2 of 4 in Harbour, for a searcher that is not known, in scope Lanterns\n\
         aZ-9_bQ7 task open · your scope: Count the lanterns\n\
         scope-la scope active · your scope: Lanterns\n\
         fwd: 2 more with --limit 4\n"
    );
    Ok(())
}

/// The start of a first line, up to where the search looked, and what follows who asked.
fn count_and_rest(first: &str) -> Option<(&str, &str)> {
    first.split_once(" in Harbour, for a searcher that is not known, in no scope")
}

const MORE_MATCH: &str =
    "; more records match than a search brings forward, so give rarer words or fewer kinds to find the others";

#[test]
fn the_first_line_says_that_more_records_match_than_a_search_brings_forward() -> Tested {
    let mut quay = Quay::new()?;
    // As many without the word as may hold it, so that it is not common.
    for n in 0..50 {
        quay.task(&format!("net-{n:02}"), "Mend a net")?;
        quay.task(&format!("rope-{n:02}"), "Coil ropes")?;
    }
    let first = |quay: &Quay, limit| -> Result<String, Box<dyn std::error::Error>> {
        Ok(quay.lines(&quay.answer("net", &unbound(&[]), &SearchOptions { limit, ..options() })?)?.remove(0))
    };
    assert_eq!(count_and_rest(&first(&quay, 6)?), Some(("6 of 50", "")), "the fifty are all there are");
    quay.task("net-50", "Mend a net")?;
    assert_eq!(count_and_rest(&first(&quay, 6)?), Some(("6 of at least 50", MORE_MATCH)));
    assert_eq!(count_and_rest(&first(&quay, 50)?), Some(("50 of at least 50", MORE_MATCH)));
    Ok(())
}

#[test]
fn the_first_line_says_that_more_records_match_where_comments_fold_under_what_they_are_on() -> Tested {
    let mut quay = Quay::new()?;
    quay.task("net-of-all", "Mend a net")?;
    for n in 0..50 {
        let id = format!("comment-{n:02}");
        quay.add(message(&id, false, "The net is mended", [Some("net-of-all"), None, None]), "")?;
        quay.task(&format!("rope-{n:02}"), "Coil ropes")?;
    }
    let lines = quay.lines(&quay.answer("net", &unbound(&[]), &options())?)?;
    assert_eq!(lines.len(), 2, "{lines:#?}");
    assert_eq!(count_and_rest(&lines[0]), Some(("1 of at least 1", MORE_MATCH)));
    Ok(())
}

#[test]
fn the_first_line_names_the_searcher_and_says_what_is_degraded() -> Tested {
    let mut quay = Quay::new()?;
    quay.scope("scope-lanterns", "Lanterns")?;
    quay.scope("scope-sails", "Sails")?;
    let first = |quay: &Quay, answer: &Answer| -> Result<String, Box<dyn std::error::Error>> {
        Ok(quay.lines(answer)?.remove(0))
    };
    let searcher = lead(&["scope-lanterns"], &[]);
    let start = "0 of 0 in Harbour, for quay-lead in scope Lanterns, with nothing active in your session";
    let mut answer = quay.answer("nets", &searcher, &options())?;
    assert_eq!(first(&quay, &answer)?, start);
    answer.waiting = None;
    assert_eq!(first(&quay, &answer)?, format!("{start}; how many records likeness cannot find yet is not known"));
    answer.waiting = Some(212);
    assert_eq!(first(&quay, &answer)?, format!("{start}; likeness behind by 212 records"));
    answer.waiting = Some(1);
    answer.filled_whole = false;
    assert_eq!(
        first(&quay, &answer)?,
        format!("{start}; the search index is still being filled for the first time, so records may be missing; likeness behind by 1 record")
    );
    answer.filled_whole = true;

    for (off, why) in [
        (LikenessOff::NoEmbedder, "fwd was built without an embedding model"),
        (LikenessOff::NoVectorIndex, "fwd was built without a vector index"),
        (LikenessOff::NoModelFiles, "the embedding model's files are not in fwd's data folder"),
        (LikenessOff::EmbedderNotReady, "the embedding model is still being loaded"),
        (LikenessOff::VectorIndexNotReady, "the vector index is being brought level with the table"),
        (
            LikenessOff::AnotherModelsVectors,
            "the vector index still holds the vectors of another embedding model",
        ),
        (LikenessOff::NoVectorForTheQuery, "the embedding model made nothing of the query"),
        (LikenessOff::EmbedderBusy, "the embedding model was busy with other work"),
        (LikenessOff::EmbedderFailed, "the embedding model failed; the daemon's log says how"),
        (LikenessOff::VectorIndexFailed, "the vector index failed; the daemon's log says how"),
        (LikenessOff::DaemonGone, "the daemon stopped, or was started again, while this search ran"),
        (
            LikenessOff::NoSuchRoute,
            "the running daemon is of an older build; stop it with `fwd daemon stop`, and the next command starts this one",
        ),
        (LikenessOff::NoAnswerInTime, "the daemon did not answer in time"),
        (LikenessOff::Refused, "the daemon refused this process; its log says why"),
        (
            LikenessOff::NotUnderstood,
            "the daemon's answer could not be read; it may be of another build, so stop it with `fwd daemon stop`",
        ),
    ] {
        answer.likeness_off = Some(off);
        assert_eq!(first(&quay, &answer)?, format!("{start}; words only: likeness is off, since {why}"));
    }

    let two = quay.answer("nets", &lead(&["scope-lanterns", "scope-sails"], &[]), &options())?;
    assert!(first(&quay, &two)?.contains(", for quay-lead in scopes Lanterns and Sails, with"));
    let every = quay.answer("nets", &searcher, &SearchOptions { every_project: true, ..options() })?;
    assert!(first(&quay, &every)?.starts_with("0 of 0 in every project, asked from Harbour, for quay-lead"));
    Ok(())
}

#[test]
fn the_first_line_says_by_how_many_places_the_lists_of_likeness_came_back_short() -> Tested {
    let mut quay = Quay::new()?;
    quay.decision("decision-12", 12, "Lantern")?;
    quay.put_vector("decision-12", SearchedKind::Decision, "lantern")?;
    for (id, text) in [
        ("lant0000", "lantern"),
        ("lantrope", "lantern rope rope"),
        ("lantsail", "lantern sail sail"),
        ("workMine-task", "rope rope rope lantern"),
    ] {
        quay.task(id, text)?;
        quay.put_vector(id, SearchedKind::Task, text)?;
    }
    let mut said = |query: &str, lean, candidates, comes_back_short| -> Result<_, Box<dyn std::error::Error>> {
        quay.vectors.comes_back_short.set(comes_back_short);
        let options = SearchOptions { lean, candidates, ..options() };
        let answer = quay.answer_by_likeness(query, &lead(&[], &WORK[..1]), &options)?;
        let first = quay.lines(&answer)?.remove(0);
        Ok(first.split_once("; likeness brought fewer records than were in reach, by ").map(|(_, by)| by.to_owned()))
    };
    let by = |places: &str| Some(format!("{places} in its lists"));
    // The number leaves the decision out of both lists, and the lean leaves out what the session holds.
    for (query, lean, short_by) in
        [("D12 lantern", 0.0, "1 place"), ("lantern", 0.9, "1 place"), ("D12 lantern", 0.9, "2 places")]
    {
        assert_eq!(said(query, lean, 2, true)?, by(short_by), "{query} by {lean}");
        assert_eq!(said(query, lean, 2, false)?, None, "{query} by {lean}, whose lists are whole");
        assert_eq!(said(query, lean, 50, true)?, None, "{query} by {lean}, whose lists hold all there is");
    }
    Ok(())
}

#[test]
fn the_first_line_says_what_of_the_session_was_used() -> Tested {
    let quay = Quay::new()?;
    let task = |record| thing(record, SearchedKind::Task);
    let active = [
        task("one"),
        task("two"),
        ActiveThing { comes_by: ComesBy::Agent("quay-builder"), ..task("three") },
        thing("four", SearchedKind::Intention),
        thing("five", SearchedKind::Intention),
        thing("six", SearchedKind::Question),
        ActiveThing { comes_by: ComesBy::WaitsOnThePerson, ..task("seven") },
    ];
    let start = "0 of 0 in Harbour, for quay-lead in no scope, with ";
    let answer = quay.answer("nets", &lead(&[], &active), &options())?;
    assert_eq!(
        quay.lines(&answer)?,
        [format!(
            "{start}3 tasks, 1 question and 2 intentions active in your session, which waits on the person for 1 task"
        )]
    );
    let answer = quay.answer("nets", &lead(&[], &active[..1]), &options())?;
    assert_eq!(quay.lines(&answer)?, [format!("{start}1 task active in your session")]);
    Ok(())
}

#[test]
fn the_first_line_speaks_of_no_session_to_one_outside_every_session() -> Tested {
    let quay = Quay::new()?;
    let active = [thing("one", SearchedKind::Task)];
    for (active, what) in [(&active[..], "1 task"), (&[], "nothing")] {
        let session = Some(Session { searcher: Some("ines"), alone: true, active });
        let answer = quay.answer("nets", &Searcher { session, ..unbound(&[]) }, &options())?;
        assert_eq!(
            quay.lines(&answer)?,
            [format!("0 of 0 in Harbour, for ines in no scope, with {what} active for you")]
        );
    }
    Ok(())
}

/// An agent of a session, an agent outside every session, and the person, who waits on no person.
#[test]
fn whose_work_an_answer_speaks_of_is_the_sessions_or_the_searchers_own_by_who_asks() -> Tested {
    let mut quay = Quay::new()?;
    quay.scope("sails000-scope", "Sails")?;
    quay.task("workMine-task", "Wind the clock")?;
    quay.work_in("workMine-task", "sails000-scope")?;
    quay.task("beside00-task", "Dry a net")?;
    quay.work_in("beside00-task", "sails000-scope")?;
    quay.task("waited00-task", "Mend a net")?;
    let held = thing("workMine-task", SearchedKind::Task);
    let waited_for = ActiveThing { comes_by: ComesBy::WaitsOnThePerson, ..thing("waited00-task", SearchedKind::Task) };
    for (searcher, alone, active, with, has_a_task, waits) in [
        (
            "quay-lead",
            false,
            &[held, waited_for][..],
            "with 1 task active in your session, which waits on the person for 1 task",
            "your session has a task",
            Some("your session waits on the person for it"),
        ),
        (
            "quay-hand",
            true,
            &[held, waited_for],
            "with 1 task active for you, and you wait on the person for 1 task",
            "you have a task",
            Some("you wait on the person for it"),
        ),
        ("ines", true, &[held], "with 1 task active for you", "you have a task", None),
    ] {
        let session = Some(Session { searcher: Some(searcher), alone, active });
        let lines = quay.lines(&quay.answer("net sails", &Searcher { session, ..unbound(&[]) }, &options())?)?;
        assert_eq!(lines[0], format!("3 of 3 in Harbour, for {searcher} in no scope, {with}"));
        let said = |reference, says: &str| {
            let line = line_of(&lines, reference);
            assert!(line.contains(&format!(" · {says}; ")), "{says}: {line}");
        };
        said("beside00", &format!("scope Sails, where {has_a_task}"));
        said("sails000", &format!("{has_a_task} in it"));
        match waits {
            Some(waits) => said("waited00", waits),
            None => assert!(!line_of(&lines, "waited00").contains("on the person"), "{lines:?}"),
        }
    }
    Ok(())
}

#[test]
fn the_first_line_names_the_kinds_that_a_search_was_narrowed_to() -> Tested {
    use SearchedKind::*;
    let mut quay = Quay::new()?;
    quay.decision("decision-12", 12, "Nets hang")?;
    let first = |query: &str, kinds: &[SearchedKind]| -> Result<String, Box<dyn std::error::Error>> {
        let first = quay.lines(&quay.answer(query, &unbound(&[]), &SearchOptions { kinds, ..options() })?)?.remove(0);
        Ok(first.strip_suffix(", for a searcher that is not known, in no scope").ok_or("another end")?.to_owned())
    };
    assert_eq!(first("nets", &[Task])?, "0 of 0 in Harbour, narrowed to tasks");
    let several = [Scope, Comment, Question, Comment];
    assert_eq!(first("nets", &several)?, "0 of 0 in Harbour, narrowed to questions, comments and scopes");
    assert_eq!(first("D12", &[Task])?, "1 of 1 in Harbour, narrowed to tasks", "one that the query names is no task");
    assert_eq!(first("nets", &[Scope, Intention, Comment, Question, Decision, Task])?, "1 of 1 in Harbour");
    Ok(())
}

#[test]
fn a_scope_and_a_project_of_the_searcher_that_the_reader_does_not_have_are_named_by_their_ids() -> Tested {
    let mut quay = Quay::new()?;
    quay.scope("scope-lanterns", "Lanterns")?;
    quay.hide("scope-lanterns");
    let searcher = Searcher { project: "project-gone", ..unbound(&["scope-lanterns"]) };
    let answer = quay.answer("nets", &searcher, &options())?;
    assert_eq!(quay.lines(&answer)?, ["0 of 0 in project-, for a searcher that is not known, in scope scope-la"]);
    Ok(())
}

#[test]
fn an_unbound_searcher_is_told_on_the_first_line_that_it_is_not_known() -> Tested {
    let quay = Quay::new()?;
    let answer = quay.answer("nets", &unbound(&[]), &options())?;
    assert_eq!(quay.lines(&answer)?, ["0 of 0 in Harbour, for a searcher that is not known, in no scope"]);
    Ok(())
}

#[test]
fn a_searcher_whose_session_is_known_and_whose_name_is_not_is_answered_as_one_with_a_name_but_for_the_name() -> Tested {
    let quay = at_work()?;
    let answered = |searcher: &Searcher<'_>| quay.lines(&quay.answer("wipe", searcher, &options())?);
    let named = answered(&lead(&["scope-lanterns"], &WORK))?;
    let without_a_name = answered(&unnamed(&["scope-lanterns"], &WORK))?;
    let of_the_session = "in scope Lanterns, with 2 tasks and 1 question active in your session";
    assert!(named[0].ends_with(&format!(" in Harbour, for quay-lead {of_the_session}")), "{}", named[0]);
    let whom = "an agent of your session that is not known by name";
    assert!(
        without_a_name[0].ends_with(&format!(" in Harbour, for {whom}, {of_the_session}")),
        "{}",
        without_a_name[0]
    );
    assert!(line_of(&without_a_name, "workMine").contains("held by you"), "{without_a_name:#?}");
    assert_eq!(without_a_name[1..], named[1..]);

    let in_no_scope = answered(&unnamed(&[], &WORK))?.remove(0);
    assert!(in_no_scope.contains(&format!(", for {whom}, in no scope, with 2 tasks and ")), "{in_no_scope}");
    Ok(())
}

#[test]
fn a_rejected_task_keeps_the_position_its_text_gave_it() -> Tested {
    let mut quay = Quay::new()?;
    for (id, title) in [("task-001", "Net net net"), ("task-002", "Net net rope"), ("task-003", "Net rope rope")] {
        quay.task(id, title)?;
    }
    let lines_as = |quay: &mut Quay, state: &str| -> Result<Vec<String>, Box<dyn std::error::Error>> {
        quay.show_as("task-002", state);
        quay.lines(&quay.answer("net", &unbound(&[]), &options())?)
    };
    let (rejected, done) = (lines_as(&mut quay, "rejected")?, lines_as(&mut quay, "done")?);
    assert_eq!(rejected[2], "task-002 task rejected · in no scope: Net net rope");
    assert_eq!(done[2], "task-002 task done · in no scope: Net net rope");
    assert_eq!((&rejected[1], &rejected[3]), (&done[1], &done[3]));
    Ok(())
}

#[test]
fn the_last_line_is_there_only_when_there_is_something_to_say() -> Tested {
    let mut quay = Quay::new()?;
    for id in ["task-001", "task-002", "task-003"] {
        quay.task(id, "Mend a net")?;
    }
    let last = |quay: &Quay, limit| -> Result<String, Box<dyn std::error::Error>> {
        let answer = quay.answer("net", &unbound(&[]), &SearchOptions { limit, ..options() })?;
        Ok(quay.lines(&answer)?.pop().unwrap_or_default())
    };
    assert!(last(&quay, 3)?.starts_with("task-003"));
    assert_eq!(last(&quay, 1)?, "fwd: 2 more with --limit 3");
    quay.hide("task-002");
    assert_eq!(last(&quay, 3)?, "fwd: 1 record brought forward is no longer there");
    assert_eq!(last(&quay, 2)?, "fwd: 1 more with --limit 3; 1 record brought forward is no longer there");
    Ok(())
}

#[test]
fn a_record_the_reader_does_not_have_is_counted_and_no_other_line_takes_its_place() -> Tested {
    let mut quay = Quay::new()?;
    for id in ["task-001", "task-002", "task-003"] {
        quay.task(id, "Mend a net")?;
    }
    quay.hide("task-002");
    let answer = quay.answer("net", &unbound(&[]), &SearchOptions { limit: 2, ..options() })?;
    assert_eq!(
        quay.lines(&answer)?,
        [
            "1 of 3 in Harbour, for a searcher that is not known, in no scope",
            "task-001 task open · in no scope: Mend a net",
            "fwd: 1 more with --limit 3; 1 record brought forward is no longer there",
        ]
    );
    Ok(())
}

#[test]
fn a_record_is_printed_by_the_project_and_the_kind_that_the_reader_has() -> Tested {
    let mut quay = Quay::new()?;
    quay.task("moved000", "Mend a net")?;
    quay.add(message("asks0000", false, "Whose net?", [None, None, None]), "open")?;
    quay.add(VersionedRecord { project: "project-b", ..made_up::task("elsewhere", "Coil a rope") }, "open")?;
    quay.show_in("moved000", "project-b", SearchedKind::Task);
    quay.show_in("asks0000", PROJECT, SearchedKind::Question);
    let every = SearchOptions { every_project: true, ..options() };
    let lines = quay.lines(&quay.answer("net", &unbound(&[]), &every)?)?;
    assert_eq!(
        line_of(&lines, "moved000"),
        "moved000 task open · project Shipyard, not yours; in no scope: Mend a net"
    );
    assert_eq!(line_of(&lines, "asks0000"), "asks0000 question open · in no scope; your project: Whose net?");

    // Of a search in one project it is no result, though the search index has it there.
    assert_eq!(
        quay.lines(&quay.answer("mend", &unbound(&[]), &options())?)?,
        [
            "0 of 1 in Harbour, for a searcher that is not known, in no scope",
            "fwd: 1 record brought forward is no longer there",
        ]
    );
    Ok(())
}

#[test]
fn a_folded_comment_that_has_left_the_project_searched_is_not_printed() -> Tested {
    let mut quay = Quay::new()?;
    quay.task("task-001", "Mend a net")?;
    quay.add(message("c0mment1", false, "The net is mended", [Some("task-001"), None, None]), "")?;
    quay.show_in("c0mment1", "project-b", SearchedKind::Comment);
    let lines = quay.lines(&quay.answer("net", &unbound(&[]), &options())?)?;
    assert_eq!(lines[1..], ["task-001 task open · in no scope: Mend a net"]);
    Ok(())
}

#[test]
fn a_reader_that_fails_ends_the_answer_with_its_error() -> Tested {
    let mut quay = Quay::new()?;
    quay.task("task-001", "Mend a net")?;
    let answer = quay.answer("net", &unbound(&[]), &options())?;
    quay.unreadable = Some("task-001".to_owned());
    match printed(&answer, &quay, false) {
        Err(LinesError::Read { record, source }) => {
            assert_eq!((record.as_str(), source.to_string().as_str()), ("task-001", "the store is gone"))
        }
        other => panic!("{other:?}"),
    }
    Ok(())
}

#[test]
fn no_line_says_that_projects_out_of_reach_hold_matches() -> Tested {
    let mut quay = Quay::new()?;
    quay.add(VersionedRecord { project: "project-b", ..made_up::task("elsewhere", "Mend a net") }, "open")?;
    let answer = quay.answer("net", &unbound(&[]), &options())?;
    assert_eq!(quay.lines(&answer)?, ["0 of 0 in Harbour, for a searcher that is not known, in no scope"]);
    Ok(())
}

#[test]
fn a_project_that_the_reader_does_not_have_is_named_by_its_id_on_a_line_of_it() -> Tested {
    let mut quay = Quay::new()?;
    quay.add(VersionedRecord { project: "gone-project", ..made_up::task("elsewhere", "Mend a net") }, "open")?;
    let every = SearchOptions { every_project: true, ..options() };
    let lines = quay.lines(&quay.answer("net", &unbound(&[]), &every)?)?;
    assert_eq!(lines[1], "elsewher task open · project gone-pro, not yours; in no scope: Mend a net");
    Ok(())
}
