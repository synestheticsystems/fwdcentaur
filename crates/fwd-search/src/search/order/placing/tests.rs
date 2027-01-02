//! Where a searcher finds what was brought forward: each test hands a list in, in its order by text.

mod for_a_session;
mod looked_up;
mod one_line_for_several;
mod what_is_shared;

use super::*;
use crate::keeping::search_index::handed_in::record::VersionedRecord;
use crate::keeping::search_index::made_up::{self, About, Scratch, Tested};
use crate::keeping::search_index::ties::TieKind;
use crate::search::made_up::{by_number, by_words, holds, lead, ranked, records, thing, unbound, with_active};
use crate::search::order::lift::{Share, Standing};
use crate::search::searcher::{ActiveThing, ComesBy, HeldBy};
use fwd_core::search_contract::bounds::Candidate;

const NONE: [&str; 0] = [];

/// A search index with `tasks`, each called by its id.
fn with_tasks(tasks: &[&str]) -> Result<Scratch, Box<dyn std::error::Error>> {
    let mut scratch = made_up::search_index()?;
    for task in tasks {
        scratch.hand_in(&made_up::task(task, task))?;
    }
    Ok(scratch)
}

/// Hands in `count` tasks more that are in no scope, so that a scope is a rare thing to share.
fn with_others(scratch: &mut Scratch, count: usize) -> Tested {
    for n in 0..count {
        scratch.hand_in(&made_up::task(&format!("another-{n}"), "Coil ropes"))?;
    }
    Ok(())
}

/// A search index with `count` tasks, `task-00` and on.
fn numbered(count: usize) -> (Vec<String>, Result<Scratch, Box<dyn std::error::Error>>) {
    let tasks: Vec<String> = (0..count).map(|n| format!("task-{n:02}")).collect();
    let scratch = with_tasks(&tasks.iter().map(String::as_str).collect::<Vec<_>>());
    (tasks, scratch)
}

fn everything() -> SearchOptions<'static> {
    SearchOptions { limit: 100, ..SearchOptions::default() }
}

/// `found` in its order for `searcher`, what its session holds read as a search reads it.
fn order(
    index: &SearchIndex,
    found: &BroughtForward,
    searcher: &Searcher<'_>,
    options: &SearchOptions<'_>,
) -> Result<Ordered, SearchIndexError> {
    index.order(found, searcher, &index.held_and_on_it(searcher)?, options)
}

fn line<'a>(ordered: &'a Ordered, record: &str) -> &'a AnswerLine {
    ordered
        .lines
        .iter()
        .find(|line| line.record == record)
        .unwrap_or_else(|| panic!("no line for {record}: {ordered:?}"))
}

/// A search index with the decisions 7 to 9, and tasks to stand among them.
fn with_decisions() -> Result<Scratch, Box<dyn std::error::Error>> {
    let mut scratch = with_tasks(&["task-a", "task-b"])?;
    for number in [7, 8, 9] {
        scratch.hand_in(&made_up::decision(&format!("decision-{number}"), number, "Lanterns"))?;
    }
    Ok(scratch)
}

/// A comment on a decision.
fn on_decision<'a>(id: &'a str, decision: &'a str) -> VersionedRecord<'a> {
    made_up::about(made_up::comment(id, id), About { decision: Some(decision), ..About::default() })
}

/// A comment in the thread that the message `opens` opens.
fn reply<'a>(id: &'a str, opens: &'a str) -> VersionedRecord<'a> {
    made_up::about(made_up::comment(id, id), About { thread: Some(opens), ..About::default() })
}

#[test]
fn an_answer_is_ordered_from_one_state_of_the_file_whatever_is_written_meanwhile() -> Tested {
    let mut scratch = with_tasks(&["task-a", "task-b"])?;
    let another = made_up::another_connection(&scratch)?;
    made_up::just_before("SELECT kind", &mut scratch, move || another.execute_batch("DELETE FROM record"));
    let ordered = order(&scratch, &by_words(&["task-a", "task-b"]), &unbound(&[]), &everything())?;
    made_up::it_happened()?;
    assert_eq!(records(&ordered.lines), ["task-a", "task-b"]);
    Ok(())
}
