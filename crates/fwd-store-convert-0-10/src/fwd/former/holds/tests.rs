use std::collections::{BTreeMap, BTreeSet};

use super::*;
use crate::carry::c8df01cc::made::set;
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

/// The report says of an ended reason and of a replaced one that it stands in the old entry alone, and the reason
/// that stands now is in the comment too, however often it was written before.
#[test]
fn a_reason_is_counted_as_ended_or_replaced_where_it_is_not_the_one_that_stands_now() {
    let over = |reasons: &[Option<&str>]| {
        let mut store = MadeStore::new();
        let counted = |store: &MadeStore| {
            let holds = store.converted().holds;
            (holds.ended, holds.replaced)
        };
        let before = counted(&store);
        let entry = |reason: Option<&str>| [("task.hold", reason.and_then(string))];
        let task = store.task(&entry(reasons[0]));
        for reason in &reasons[1..] {
            store.update(task, &[], &entry(*reason));
        }
        let now = counted(&store);
        (now.0 - before.0, now.1 - before.1)
    };
    let [tar, rope] = ["Wait for tar.", "Wait for rope."].map(Some);
    assert_eq!(over(&[tar, tar]), (0, 0));
    assert_eq!(over(&[tar, tar, rope]), (0, 1));
    assert_eq!(over(&[tar, rope]), (0, 1));
    assert_eq!(over(&[tar, rope, tar]), (0, 1));
    assert_eq!(over(&[tar, None, rope]), (1, 0));
    assert_eq!(over(&[tar, None, tar]), (0, 0));
    assert_eq!(over(&[tar, None]), (1, 0));
}

/// Both have the rank of the event, so only their order in it says which was first.
#[test]
fn a_reason_that_one_event_writes_and_then_clears_is_counted_as_ended() {
    let mut store = MadeStore::new();
    let hold = store.property("task.hold");
    let task = store.task(&[]);
    let before = store.converted().holds;
    store.made.update_of(task, vec![set(&[(hold, string("Wait for tar."))]), set(&[(hold, None)])]);
    let now = store.converted().holds;
    assert_eq!((now.ended - before.ended, now.replaced - before.replaced), (1, 0));
}

/// Which of two reasons that were given without knowledge of each other stands goes by the ids of their events.
#[test]
fn of_two_reasons_given_at_once_one_is_counted_as_replaced_whichever_of_their_rows_is_first() {
    let replaced = |store: &MadeStore| {
        // Of such stores a conversion refuses some, by how the new ids fall, so the holds are looked at alone.
        let survey = store.survey();
        let (kinds, _) = Kinds::of(&survey, &store.minted, |_| true);
        Holds::of(&survey, &Own::of(&survey.catalog).unwrap(), &kinds).0.replaced
    };
    let mut store = MadeStore::new();
    let before = replaced(&store);
    let hold = store.property("task.hold");
    let tasks = 16;
    let mut the_first_stands = BTreeSet::new();
    for _ in 0..tasks {
        let task = store.task(&[]);
        let creation = store.made.head(&task);
        let [first, second] = ["Wait for tar.", "Wait for rope."]
            .map(|reason| store.made.update_after(creation.clone(), task, &[], &[(hold, string(reason))]));
        the_first_stands.insert(first > second);
    }
    assert_eq!(the_first_stands.len(), 2, "these tasks do not show it");
    assert_eq!(replaced(&store) - before, tasks);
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
