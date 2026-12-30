//! What fwd prints of a task and of a message that were carried over, whole and key by key: what a command gives to
//! whoever reads its JSON.

use ankurah_commons::records::EditedView;
use fwd_core::hold::reason_of;
use fwd_core::messages::MessageParts;
use fwd_core::model::*;
use fwd_core::ops;

use super::*;
use crate::testing::converted::through_fwd;
use crate::testing::made_store::id;

/// What is to be printed of `old`: its id, and under each of `names` what the former store has under the property of
/// that name.
fn printed(old: &Former, names: &[&str]) -> Json {
    let id = ("id".to_owned(), json!(old.id().to_base64()));
    let said = names.iter().map(|name| ((*name).to_owned(), old.said(name)));
    Json::Object([id].into_iter().chain(said).collect())
}

#[test]
fn each_task_is_printed_with_every_value_it_had_and_with_a_hold_as_its_status_and_the_reason() {
    const KEPT: [&str; 16] = [
        "title",
        "status",
        "what",
        "why",
        "done_when",
        "needs_review",
        "assignee",
        "not_before",
        "priority",
        "labels",
        "context",
        "created_by",
        "created",
        "updated",
        "closed",
        "closed_reason",
    ];
    let names = MadeStore::new();
    let tasks = former(&names, "task");
    let expected = tasks.iter().map(|old| {
        let mut task = printed(old, &KEPT);
        task["readiness"] = Json::Null;
        task["hold_reason"] = Json::Null;
        // The former key was `hold`, and the status was the one that the task had before.
        let hold = old.said("hold");
        if hold.is_string() && (task["status"] == "open" || task["status"] == "in_progress") {
            task["status"] = json!("on_hold");
            task["hold_reason"] = hold;
        }
        task
    });
    let expected: Vec<Json> = expected.collect();

    let titled = |title: &str| tasks.iter().zip(&expected).find(|(_, task)| task["title"] == title).unwrap();
    let (named, _) = titled("Chart the tides at the north pier");
    let (_, naming) = titled("Draw and hang the north pier's board");
    assert_eq!(naming["context"]["parent_id"], json!(named.id().to_base64()), "an id that is a whole string");
    let why = naming["why"].as_str().unwrap();
    assert!(why.contains(&named.record.id.to_base64()), "an id as it was typed in a text: {why}");

    through_fwd(&FIXTURE.store(), |projects| async move {
        for (old, expected) in tasks.iter().zip(expected) {
            let graph = project_of(&FIXTURE, &old.record.id, &projects);
            let task: (TaskView, TaskParts) = graph.get(old.id()).await.unwrap();
            let reason = reason_of(graph, &task.0).await.unwrap();
            assert_eq!(ops::json_of_task(&task, None, reason.as_deref()).unwrap(), expected, "{}", old.record.id);
        }
    });
}

#[test]
fn each_message_is_printed_with_every_value_it_had_and_with_its_last_edit() {
    const KEPT: [&str; 14] = [
        "author",
        "created",
        "content",
        "priority",
        "status",
        "task",
        "anchor",
        // None in the fixture: the next test has a message with one.
        "scope",
        "decision",
        "reply_to",
        "thread",
        "context",
        "edited",
        "edited_by",
    ];
    let names = MadeStore::new();
    let messages = former(&names, "message");
    let expected: Vec<Json> = messages.iter().map(|old| printed(old, &KEPT)).collect();

    let names_a_record = |message: &&Json| message["content"].as_str().unwrap().starts_with("[[");
    let naming = expected.iter().find(names_a_record).expect("one whose text begins with an id");
    let scope = FIXTURE.new_id(&fixture::scope_with_a_checkout()).to_base64();
    assert_eq!(naming["context"]["written_in"], json!(scope), "an id that is a whole string");

    through_fwd(&FIXTURE.store(), |projects| async move {
        for (old, expected) in messages.iter().zip(expected) {
            let graph = project_of(&FIXTURE, &old.record.id, &projects);
            let message: (PlacementView, MessageParts) = graph.get(old.id()).await.unwrap();
            let edited = graph.component_of::<EditedView>(&message.0).await.unwrap();
            assert_eq!(ops::json_of_message(&message, edited.as_ref()).unwrap(), expected, "{}", old.record.id);
        }
    });
}

#[test]
fn a_message_about_a_scope_is_printed_with_the_id_that_the_scope_has_now() {
    let mut store = MadeStore::new();
    let scope = store.first_in("scope");
    let message = store.message(&[("message.scope", id(scope))]);
    let converted = Converted::of(store.survey());
    through_fwd(&converted.store(), |projects| async move {
        let graph = project_of(&converted, &message, &projects);
        let message: (PlacementView, MessageParts) = graph.get(converted.new_id(&message)).await.unwrap();
        let printed = ops::json_of_message(&message, None).unwrap();
        assert_eq!(printed["scope"], json!(converted.new_id(&scope).to_base64()));
    });
}
