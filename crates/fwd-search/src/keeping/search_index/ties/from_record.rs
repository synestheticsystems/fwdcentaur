//! What a record itself gives: the record it is on, the ties of its fields, and the decisions its
//! text names by their numbers.

use super::TieKind;
use crate::keeping::search_index::handed_in::record::{RecordFields, VersionedRecord};
use crate::word::{self, Part};
use rusqlite::{params, Transaction};
use std::collections::BTreeSet;

/// The record a message is on: its task if it names one, else its decision, else, for a reply,
/// the message that opens its thread. A record of any other kind is on nothing.
pub(in crate::keeping::search_index) fn record_it_is_on<'a>(record: &VersionedRecord<'a>) -> Option<&'a str> {
    match record.fields {
        RecordFields::Message { task, decision, thread, .. } => {
            task.or(decision).or(thread).filter(|on| *on != record.id)
        }
        _ => None,
    }
}

/// The ties the fields of a record give it.
fn from_fields<'a>(fields: &RecordFields<'a>) -> impl Iterator<Item = (&'a str, TieKind)> {
    let (task, decision, scope, thread) = match *fields {
        RecordFields::Message { task, decision, scope, thread, .. } => (task, decision, scope, thread),
        RecordFields::Decision { scope, .. } => (None, None, scope, None),
        _ => (None, None, None, None),
    };
    [(task, TieKind::Task), (decision, TieKind::Decision), (scope, TieKind::Scope), (thread, TieKind::Thread)]
        .into_iter()
        .filter_map(|(thing, kind)| Some((thing?, kind)))
}

/// Writes the ties the fields of `record` give it, in place of those they gave it before.
pub(in crate::keeping::search_index) fn write_from_fields(
    tx: &Transaction<'_>,
    record: &VersionedRecord<'_>,
) -> rusqlite::Result<()> {
    forget_from_fields(tx, record.id)?;
    let mut write = tx.prepare_cached("INSERT INTO tie (record, thing, kind) VALUES (?1, ?2, ?3)")?;
    for (thing, kind) in from_fields(&record.fields) {
        write.execute(params![record.id, thing, kind.word()])?;
    }
    Ok(())
}

/// Writes the numbers of the decisions that the title and the body `record` is searched by
/// name, in place of those they named before.
pub(in crate::keeping::search_index) fn write_named(
    tx: &Transaction<'_>,
    record: &VersionedRecord<'_>,
    title: &str,
    body: &str,
) -> rusqlite::Result<()> {
    forget_named(tx, record.id)?;
    let mut numbers: BTreeSet<i64> =
        word::parts(title).chain(word::parts(body)).filter_map(Part::decision_number).collect();
    // A decision is searched by its own number too, and a record is not tied to itself.
    if let Some(own) = record.fields.number() {
        numbers.remove(&own);
    }
    let mut write = tx.prepare_cached("INSERT INTO named_decision (record, number) VALUES (?1, ?2)")?;
    for number in numbers {
        write.execute(params![record.id, number])?;
    }
    Ok(())
}

/// Forgets the ties `record` has from its fields and its text. A tie that a relation gives it
/// stays: it is the relation's, and goes when the relation does.
pub(in crate::keeping::search_index) fn forget_own(tx: &Transaction<'_>, record: &str) -> rusqlite::Result<()> {
    forget_from_fields(tx, record)?;
    forget_named(tx, record)
}

fn forget_from_fields(tx: &Transaction<'_>, record: &str) -> rusqlite::Result<()> {
    tx.prepare_cached("DELETE FROM tie WHERE record = ?1 AND relation IS NULL")?.execute([record])?;
    Ok(())
}

fn forget_named(tx: &Transaction<'_>, record: &str) -> rusqlite::Result<()> {
    tx.prepare_cached("DELETE FROM named_decision WHERE record = ?1")?.execute([record])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keeping::search_index::made_up::{self, About, Tested, PROJECT};
    use crate::keeping::search_index::ties::Tie;
    use crate::SearchReach;

    const NONE: [Tie; 0] = [];

    fn tie(thing: &str, kind: TieKind) -> Tie {
        Tie { thing: thing.to_owned(), kind }
    }

    #[test]
    fn a_comment_that_moves_from_task_to_task_carries_the_ties_of_the_one_it_is_on() -> Tested {
        let mut scratch = made_up::search_index()?;
        scratch.hand_in_relation(&made_up::relation("relation-a", "worked_in", "task-a", "scope-quay"))?;
        scratch.hand_in_relation(&made_up::relation("relation-b", "worked_in", "task-b", "scope-mole"))?;
        scratch.hand_in_relation(&made_up::relation("relation-c", "concerns", "comment-a", "intention-a"))?;
        // Its text is the same throughout, and the tie that a relation gives it stays.
        let on = |task| made_up::comment_on_task("comment-a", "Seven were dark", task);
        let concerns = || tie("intention-a", TieKind::Concerns);

        scratch.hand_in(&on("task-a"))?;
        assert_eq!(
            made_up::ties_of(&scratch, "comment-a")?,
            [concerns(), tie("scope-quay", TieKind::WorkedIn), tie("task-a", TieKind::Task)]
        );
        scratch.hand_in(&VersionedRecord { version: b"2", ..on("task-b") })?;
        assert_eq!(made_up::on(&scratch, "comment-a")?.as_deref(), Some("task-b"));
        assert_eq!(
            made_up::ties_of(&scratch, "comment-a")?,
            [concerns(), tie("scope-mole", TieKind::WorkedIn), tie("task-b", TieKind::Task)]
        );
        scratch.hand_in(&VersionedRecord { version: b"3", ..made_up::comment("comment-a", "Seven were dark") })?;
        assert_eq!(made_up::on(&scratch, "comment-a")?, None);
        assert_eq!(made_up::ties_of(&scratch, "comment-a")?, [concerns()]);
        Ok(())
    }

    #[test]
    fn a_decision_is_tied_to_the_scope_it_governs_until_it_governs_another() -> Tested {
        let mut scratch = made_up::search_index()?;
        for (version, scope) in [(b"1", Some("scope-quay")), (b"2", Some("scope-mole")), (b"3", None)] {
            let of_the_project = made_up::decision("decision-7", 7, "Lanterns are counted at dusk");
            let decision = scope.map_or(of_the_project, |scope| made_up::governing(of_the_project, scope));
            scratch.hand_in(&VersionedRecord { version, ..decision })?;
            let governs: Vec<Tie> = scope.into_iter().map(|scope| tie(scope, TieKind::Scope)).collect();
            assert_eq!(made_up::ties_of(&scratch, "decision-7")?, governs);
        }
        Ok(())
    }

    #[test]
    fn a_message_is_on_its_task_else_its_decision_else_the_message_that_opens_its_thread() -> Tested {
        let mut scratch = made_up::search_index()?;
        let message = |id, task, decision, scope, thread| {
            made_up::about(made_up::comment(id, ""), About { task, decision, scope, thread })
        };
        scratch.hand_in(&message("question-a", None, None, Some("scope-quay"), None))?;
        scratch.hand_in(&message("reply-a", None, None, None, Some("question-a")))?;
        scratch.hand_in(&message("reply-on-a-task", Some("task-a"), Some("decision-7"), None, Some("question-a")))?;
        scratch.hand_in(&message("reply-on-a-decision", None, Some("decision-7"), None, Some("question-a")))?;
        scratch.hand_in(&message("opens-its-own", None, None, None, Some("opens-its-own")))?;
        scratch.hand_in(&message("comment-on-an-intention", None, None, None, None))?;
        scratch.hand_in_relation(&made_up::relation(
            "relation-a",
            "concerns",
            "comment-on-an-intention",
            "intention-a",
        ))?;
        scratch.hand_in(&made_up::task("task-a", "Count the lanterns"))?;

        assert_eq!(made_up::on(&scratch, "reply-a")?.as_deref(), Some("question-a"));
        assert_eq!(
            made_up::ties_of(&scratch, "reply-a")?,
            [tie("question-a", TieKind::Thread), tie("scope-quay", TieKind::Scope)],
            "and it carries what the opening message is tied to"
        );
        assert_eq!(made_up::on(&scratch, "reply-on-a-task")?.as_deref(), Some("task-a"), "a task comes first");
        assert_eq!(made_up::on(&scratch, "reply-on-a-decision")?.as_deref(), Some("decision-7"), "then a decision");
        for on_nothing in ["question-a", "opens-its-own", "task-a", "comment-on-an-intention", "no-such-record"] {
            assert_eq!(made_up::on(&scratch, on_nothing)?, None, "{on_nothing}");
        }
        assert_eq!(
            made_up::ties_of(&scratch, "comment-on-an-intention")?,
            [tie("intention-a", TieKind::Concerns)],
            "a comment that a relation joins to an intention has its tie, and is on nothing"
        );
        Ok(())
    }

    #[test]
    fn a_decision_named_by_its_number_is_tied_whichever_record_was_handed_in_first() -> Tested {
        let mut scratch = made_up::search_index()?;
        scratch.hand_in(&made_up::task("task-before", "Count the lanterns (see [[D7]])"))?;
        assert_eq!(made_up::ties_of(&scratch, "task-before")?, NONE, "no decision has the number yet");

        scratch.hand_in(&made_up::decision("decision-7", 7, "Lanterns are counted at dusk"))?;
        let body_names_it = VersionedRecord {
            fields: RecordFields::Task { title: "Trim", what: "", why: "as d7 rules", done_when: "", labels: &[] },
            ..made_up::task("task-after", "")
        };
        scratch.hand_in(&body_names_it)?;

        assert_eq!(made_up::ties_of(&scratch, "task-before")?, [tie("decision-7", TieKind::Cites)]);
        assert_eq!(made_up::ties_of(&scratch, "task-after")?, [tie("decision-7", TieKind::Cites)]);
        assert_eq!(scratch.records_carrying("decision-7", SearchReach::of(PROJECT))?, 2);

        let names_it_no_more = VersionedRecord { version: b"2", ..made_up::task("task-before", "Count the lanterns") };
        scratch.hand_in(&names_it_no_more)?;
        assert_eq!(
            made_up::ties_of(&scratch, "task-before")?,
            NONE,
            "a text that no longer names it is no longer tied"
        );
        Ok(())
    }
}
