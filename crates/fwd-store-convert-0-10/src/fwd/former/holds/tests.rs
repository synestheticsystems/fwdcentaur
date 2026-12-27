use std::collections::BTreeMap;

use super::*;
use crate::testing::fixture;
use crate::testing::made_store::{id, json, string, MadeStore};

#[test]
fn the_fixtures_holds_are_those_that_its_readme_tells_of() {
    let Holds { standing, entries, ended, replaced } = MadeStore::new().converted().holds;
    let readme = fixture::readme_of("migrated");
    let mut by_status: BTreeMap<&str, usize> = BTreeMap::new();
    for Hold { task, status, .. } in &standing {
        assert!(readme.contains(&format!("| `{task}` | ")), "the README has no hold of {task}");
        *by_status.entry(status).or_default() += 1;
    }
    let by_status: Vec<String> = by_status.iter().map(|(status, tasks)| format!("{tasks} {status}")).collect();
    let told = format!("Tasks that hold a hold: {}. By status: {}.", standing.len(), by_status.join(", "));
    assert!(readme.contains(&told), "{told}");
    assert!(readme.contains(&format!("cleared ones included: {entries}.")), "{entries} entries");
    let over = |how: &str| readme.lines().filter(|line| line.contains(&format!("` | {how} | "))).count();
    assert_eq!((ended, replaced), (over("ended"), over("replaced")));
}

/// The report says of a replaced reason that it stands in the old entry alone, and words that were written
/// again stand in the comment too.
#[test]
fn a_reason_that_is_written_again_word_for_word_is_replaced_by_none() {
    let mut store = MadeStore::new();
    let before = store.converted().holds.replaced;
    let held = |store: &mut MadeStore, reasons: [&str; 2]| {
        let task = store.task(&[("task.hold", string(reasons[0]))]);
        store.update(task, &[], &[("task.hold", string(reasons[1]))]);
        store.converted().holds.replaced - before
    };
    assert_eq!(held(&mut store, ["Wait for tar.", "Wait for tar."]), 0);
    assert_eq!(held(&mut store, ["Wait for tar.", "Wait for rope."]), 1);
}

#[test]
fn a_task_gets_the_status_on_hold_where_it_was_open_or_in_progress() {
    let hold = |status: &str| Hold {
        task: Id32([0; 32]),
        status: status.into(),
        reason: "Wait.".into(),
        since: 0,
        by: Id32([1; 32]),
    };
    let applies = |status: &&str| hold(status).applies();
    let every = ["proposed", "open", "in_progress", "in_review", "done", "cancelled", "rejected"];
    assert_eq!(every.iter().filter(|status| applies(status)).collect::<Vec<_>>(), [&"open", &"in_progress"]);
}

#[test]
fn a_blank_reason_is_refused_with_its_task() {
    let mut store = MadeStore::new();
    let blank = ["", " \n\t"].map(|reason| store.task(&[("task.hold", string(reason))]));
    let refused: Vec<Id32> = store
        .refused()
        .iter()
        .map(|refusal| match refusal {
            Refusal::HoldWithoutReason { task } => *task,
            other => panic!("{other}"),
        })
        .collect();
    assert_eq!(refused, blank);
}

#[test]
fn a_hold_on_a_task_that_has_no_status_is_refused() {
    let mut store = MadeStore::new();
    let task = store.task(&[("task.hold", string("Wait for tar.")), ("task.status", None)]);
    let refusal = store.refusal();
    assert!(matches!(refusal, Refusal::HoldOnNoStatus { task: of } if of == task), "{refusal}");
}

#[test]
fn a_hold_on_a_task_that_names_neither_an_assignee_nor_who_made_it_is_refused() {
    let mut store = MadeStore::new();
    let task = store.task(&[("task.hold", string("Wait for tar.")), ("task.created_by", None)]);
    let refusal = store.refusal();
    assert!(matches!(refusal, Refusal::HoldByNobody { task: of } if of == task), "{refusal}");
}

/// Who made a task is not taken in the place of an assignee that is no principal: it is not who the task is with.
#[test]
fn a_hold_on_a_task_whose_assignee_or_maker_is_no_principal_is_refused() {
    let nowhere = Id32([7; 32]);
    let mut store = MadeStore::new();
    let (project, principal) = (store.project, store.principal);
    let on_hold = ("task.hold", string("Wait for tar."));
    store.task(&[on_hold.clone(), ("task.assignee", id(principal)), ("task.created_by", id(project))]);
    let named = [
        [("task.assignee", id(project)), ("task.created_by", id(principal))],
        [("task.assignee", id(nowhere)), ("task.created_by", id(principal))],
        [("task.assignee", None), ("task.created_by", id(project))],
    ];
    let tasks = named.map(|[assignee, maker]| store.task(&[on_hold.clone(), assignee, maker]));
    let of_nobody = |refusal: &Refusal| match refusal {
        Refusal::HoldByNobody { task } => Some(*task),
        _ => None,
    };
    let refused: Vec<Id32> = store.refused().iter().filter_map(of_nobody).collect();
    assert_eq!(refused, tasks);
}

#[test]
fn a_hold_whose_time_is_no_number_of_fwds_is_refused() {
    let mut store = MadeStore::new();
    let on_hold = [("task.hold", string("Wait for tar."))];
    store.made.time = Some(i64::MAX as u64);
    store.task(&on_hold);
    store.made.time = Some(i64::MAX as u64 + 1);
    let task = store.task(&on_hold);
    let refusal = store.refusal();
    assert!(matches!(refusal, Refusal::HoldAtNoTime { task: of, .. } if of == task), "{refusal}");
}

#[test]
fn a_message_that_says_already_that_it_is_the_reason_of_a_hold_is_refused() {
    let mut store = MadeStore::new();
    store.message(&[("message.context", json(r#"{"move":"returned"}"#))]);
    let held = store.message(&[("message.context", json(r#"{"move":"held"}"#))]);
    let refusal = store.refusal();
    assert!(matches!(refusal, Refusal::HeldAlready { message } if message == held), "{refusal}");
}
