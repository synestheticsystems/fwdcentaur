use super::*;
use crate::search_records::made_up::two::{two, Two};
use crate::search_records::made_up::{as_it_stands, set_status, task, unreadable_message, untitled, ScratchIndex};
use ankurah::property::Json;
use ankurah::Mutable;
use ankurah_commons::records::{Labels, Title};
use anyhow::Result;
use fwd_core::intentions;
use fwd_core::model::{MessagePriority, PrincipalKind, Task};
use fwd_core::ops::{CreateDecision, CreateScope, CreateTask};
use fwd_core::project::Paths;
use fwd_core::rules::short_id;
use fwd_core::task_move::{self, Destination, MoveLock};
use fwd_search::keeping::search_index::handed_in::Handed;
use serde_json::json;

/// The task's own component, for a record of it beside other components than fwd gives a task.
async fn own_component(w: &Two, task: EntityId) -> Result<Task> {
    Ok(w.alpha.get::<TaskView>(task).await?.to_model()?)
}

async fn stored_task(w: &Two, task: EntityId) -> Result<StoredRecord, NotRead> {
    let view = as_it_stands(&w.alpha, task).await.expect("the task is there");
    StoredRecord::task(&w.alpha, view).await
}

/// A message of Ines's as it is read from the store, with its id.
async fn posted(w: &Two, text: &str, about: MessageContext) -> Result<(EntityId, StoredRecord)> {
    let id = ops::post_message(&w.alpha, w.ines, text, MessagePriority::Next, about).await?;
    Ok((id, StoredRecord::message(as_it_stands(&w.alpha, id).await?)?))
}

/// Which record `stored` is, and of which project.
fn assert_is(stored: &StoredRecord, id: EntityId, project: &ProjectGraph) {
    let record = stored.versioned();
    assert_eq!((record.id, record.project), (&*id.to_base64(), &*project.record().to_base64()));
}

#[tokio::test]
async fn a_task_is_handed_in_with_its_texts_as_they_are_stored_and_its_labels() -> Result<()> {
    let w = two().await?;
    let named_in_it = format!("Each one that [[{}]] names", task(&w, "Name the lanterns").await?.to_base64());
    let spec = CreateTask {
        title: "Count the lanterns".into(),
        what: named_in_it.clone(),
        why: "Two are missing".into(),
        done_when: "The count is in the log".into(),
        labels: vec!["harbour".into(), "chore".into()],
        ..Default::default()
    };
    let id = ops::create_task(&w.alpha, w.ines, spec).await?;

    let stored = stored_task(&w, id).await?;
    assert_is(&stored, id, &w.alpha);
    let RecordFields::Task { title, what, why, done_when, labels } = stored.versioned().fields else {
        panic!("a task: {stored:?}")
    };
    assert_eq!((title, what), ("Count the lanterns", &*named_in_it));
    assert_eq!((why, done_when), ("Two are missing", "The count is in the log"));
    assert_eq!(labels, ["harbour", "chore"]);
    Ok(())
}

#[tokio::test]
async fn a_decision_is_handed_in_with_its_number_and_the_scope_it_governs() -> Result<()> {
    let w = two().await?;
    let whole_project = CreateDecision { title: "Lanterns are lit at dusk".into(), ..Default::default() };
    let first = ops::create_decision(&w.alpha, w.ines, whole_project).await?;
    let quay = CreateScope { title: "The quay".into(), ..Default::default() };
    let quay = ops::create_scope(&w.alpha, w.ines, quay).await?;
    let spec = CreateDecision {
        title: "The quay is lit first".into(),
        decision: "Light the quay before the pier".into(),
        context: "Boats come in at dusk".into(),
        consequences: "The pier waits".into(),
        scope: Some(quay),
        ..Default::default()
    };
    let second = ops::create_decision(&w.alpha, w.ines, spec).await?;

    let stored = StoredRecord::decision(&w.alpha, as_it_stands(&w.alpha, second).await?).await?;
    assert_is(&stored, second, &w.alpha);
    let RecordFields::Decision { number, title, decision, context, consequences, scope } = stored.versioned().fields
    else {
        panic!("a decision: {stored:?}")
    };
    assert_eq!((number, title), (2, "The quay is lit first"));
    assert_eq!((decision, context), ("Light the quay before the pier", "Boats come in at dusk"));
    assert_eq!((consequences, scope), ("The pier waits", Some(&*quay.to_base64())));

    let stored = StoredRecord::decision(&w.alpha, as_it_stands(&w.alpha, first).await?).await?;
    let fields = stored.versioned().fields;
    assert!(matches!(fields, RecordFields::Decision { number: 1, scope: None, .. }), "{fields:?}");
    Ok(())
}

#[tokio::test]
async fn a_scope_is_handed_in_with_what_it_is_for() -> Result<()> {
    let w = two().await?;
    let spec = CreateScope { title: "The quay".into(), intention: "No boat waits".into(), ..Default::default() };
    let id = ops::create_scope(&w.alpha, w.ines, spec).await?;

    let stored = StoredRecord::scope(&w.alpha, as_it_stands(&w.alpha, id).await?).await?;
    assert_is(&stored, id, &w.alpha);
    let RecordFields::Scope { title, purpose } = stored.versioned().fields else { panic!("a scope: {stored:?}") };
    assert_eq!((title, purpose), ("The quay", "No boat waits"));
    Ok(())
}

#[tokio::test]
async fn an_intention_is_handed_in_with_its_title_and_its_description() -> Result<()> {
    let w = two().await?;
    let words = "Whoever comes in at night sees the quay".to_string();
    let (placement, _) = intentions::create(&w.alpha, w.ines, "Boats find the quay", words, None).await?;

    let read = as_it_stands(&w.alpha, placement.id()).await?;
    let stored = StoredRecord::intention(&w.alpha, read).await?;
    assert_is(&stored, placement.id(), &w.alpha);
    let RecordFields::Intention { title, description } = stored.versioned().fields else {
        panic!("an intention: {stored:?}")
    };
    assert_eq!((title, description), ("Boats find the quay", "Whoever comes in at night sees the quay"));
    Ok(())
}

/// A reply is about what its thread is about, which fwd writes on it too.
#[tokio::test]
async fn a_message_is_handed_in_with_what_it_is_about_and_the_message_that_opens_its_thread() -> Result<()> {
    let w = two().await?;
    let task = task(&w, "Count the lanterns").await?;
    let scope = CreateScope { title: "The quay".into(), ..Default::default() };
    let scope = ops::create_scope(&w.alpha, w.ines, scope).await?;
    let decision = CreateDecision { title: "Lanterns are lit at dusk".into(), ..Default::default() };
    let decision = ops::create_decision(&w.alpha, w.ines, decision).await?;
    let about = MessageContext {
        task_id: Some(task),
        scope_id: Some(scope),
        decision_id: Some(decision),
        ..Default::default()
    };
    let (opening, opens) = posted(&w, "Seven so far", about).await?;
    let answers = MessageContext { reply_to: Some(opening), ..Default::default() };
    let (reply, replies) = posted(&w, &format!("Eight, by [[{}]]", short_id(&task)), answers).await?;

    assert_is(&replies, reply, &w.alpha);
    let task = task.to_base64();
    let named_whole = format!("Eight, by [[{task}]]");
    let (scope, decision, opening) = (scope.to_base64(), decision.to_base64(), opening.to_base64());
    for (stored, says, in_thread) in [(&opens, "Seven so far", None), (&replies, &*named_whole, Some(&*opening))] {
        let RecordFields::Message { asks, text, task: on, decision: on_decision, scope: in_scope, thread, deleted } =
            stored.versioned().fields
        else {
            panic!("a message: {stored:?}")
        };
        assert_eq!((text, thread), (says, in_thread));
        assert_eq!((on, on_decision, in_scope), (Some(&*task), Some(&*decision), Some(&*scope)));
        assert_eq!((asks, deleted), (false, false));
    }
    Ok(())
}

#[tokio::test]
async fn a_question_asked_of_one_principal_or_of_the_project_asks_and_a_comment_does_not() -> Result<()> {
    let w = two().await?;
    let nora = ops::ensure_principal(&w.alpha, "nora", "Nora", PrincipalKind::Human, None).await?;
    let of_nora = MessageContext { to: Some(nora.to_base64()), ..Default::default() };
    let of_the_project = MessageContext { asks_project: true, ..Default::default() };
    for (about, wanted) in [(of_nora, true), (of_the_project, true), (MessageContext::default(), false)] {
        let (_, stored) = posted(&w, "How many lanterns are there", about.clone()).await?;
        let RecordFields::Message { asks, .. } = stored.versioned().fields else { panic!("a message: {stored:?}") };
        assert_eq!(asks, wanted, "{about:?}");
    }
    Ok(())
}

/// One made with a title alone carries every other part, empty; one that lacks the parts is one no command of
/// fwd's makes, and a read that named them would not find it.
#[tokio::test]
async fn a_part_that_a_task_does_not_carry_is_handed_in_empty() -> Result<()> {
    let w = two().await?;
    let made = task(&w, "Count the lanterns").await?;
    let own = own_component(&w, made).await?;
    let trx = w.alpha.begin();
    let titled = trx.create(&(own.clone(), Title { title: "Count the lanterns".into() })).await?.0.id();
    let bare = trx.create(&own).await?.id();
    trx.commit().await?;

    for (id, wanted) in [(made, "Count the lanterns"), (titled, "Count the lanterns"), (bare, "")] {
        let stored = stored_task(&w, id).await?;
        assert_is(&stored, id, &w.alpha);
        let RecordFields::Task { title, what, why, done_when, labels } = stored.versioned().fields else {
            panic!("a task: {stored:?}")
        };
        assert_eq!((title, what, why, done_when), (wanted, "", "", ""));
        assert!(labels.is_empty(), "{labels:?}");
    }
    Ok(())
}

#[tokio::test]
async fn a_title_with_no_value_and_a_message_with_no_context_are_errors_that_name_the_record() -> Result<()> {
    let w = two().await?;
    let whole = task(&w, "Count the lanterns").await?;
    let own = own_component(&w, whole).await?;
    let trx = w.node.begin();
    let untitled = trx.create(&(own, untitled::Title {})).await?.0.id();
    let message = unreadable_message::on_task(w.alpha.project(), whole, w.ines, 1, "Seven so far");
    let message = trx.create(&message).await?.0.id();
    trx.commit().await?;

    let read = stored_task(&w, untitled).await;
    assert!(matches!(&read, Err(NotRead::Value { record, .. }) if *record == untitled), "{read:?}");
    let read = StoredRecord::message(as_it_stands(&w.alpha, message).await?);
    assert!(matches!(&read, Err(NotRead::Value { record, .. }) if *record == message), "{read:?}");
    Ok(())
}

/// The error of a value that does not read may give the value, and what is said here goes into a log.
#[tokio::test]
async fn an_error_quotes_nothing_of_the_record() -> Result<()> {
    let w = two().await?;
    let own = own_component(&w, task(&w, "Count the lanterns").await?).await?;
    let trx = w.alpha.begin();
    let title = Title { title: "Count the lanterns".into() };
    let id = trx.create(&(own, title, Labels { labels: Json::new(json!("harbour")) })).await?.0.id();
    trx.commit().await?;

    let error = stored_task(&w, id).await.expect_err("a text is no list of labels");
    assert!(matches!(&error, NotRead::Value { record, .. } if *record == id), "{error:?}");
    let as_debugged = format!("{error:?}");
    let said = format!("{as_debugged} {:#}", anyhow::Error::from(error));
    assert!(!said.contains("harbour"), "{said}");
    Ok(())
}

/// A read fails for a record whose making was rolled back, whose view is still at hand. Every read of it does,
/// so the error is that of the first component read, the title: taken for a missing part, it would be passed
/// by, and a later read would fail in its place.
#[tokio::test]
async fn a_read_that_failed_is_an_error_and_not_a_part_that_is_missing() -> Result<()> {
    let w = two().await?;
    let own = own_component(&w, task(&w, "Count the lanterns").await?).await?;
    let trx = w.alpha.begin();
    let title = Title { title: "Count the lanterns".into() };
    let view: TaskView = trx.create(&(own, title)).await?.0.read()?;
    let id = view.id();
    drop(trx);

    let read = StoredRecord::task(&w.alpha, AtVersion::of(view)).await;
    assert!(matches!(&read, Err(NotRead::Failed { record, part: "the title", .. }) if *record == id), "{read:?}");
    Ok(())
}

#[tokio::test]
async fn a_message_that_was_deleted_since_is_handed_in_as_deleted_and_its_row_goes() -> Result<()> {
    let w = two().await?;
    let (id, stored) = posted(&w, "Seven so far", MessageContext::default()).await?;
    let mut scratch = ScratchIndex::new()?;
    assert_eq!(scratch.index.hand_in(&stored.versioned())?, Handed::Written);
    assert_eq!(scratch.rows("SELECT id FROM record")?, [[id.to_base64()]]);

    set_status(&w.alpha, id, MessageStatus::Deleted).await?;
    let stored = StoredRecord::message(as_it_stands(&w.alpha, id).await?)?;
    assert!(matches!(stored.versioned().fields, RecordFields::Message { deleted: true, .. }), "{stored:?}");
    assert_eq!(scratch.index.hand_in(&stored.versioned())?, Handed::TakenOut);
    assert!(scratch.rows("SELECT id FROM record")?.is_empty());
    Ok(())
}

#[tokio::test]
async fn a_task_moved_to_another_project_is_handed_in_under_that_project_with_another_version() -> Result<()> {
    let w = two().await?;
    let id = task(&w, "Count the lanterns").await?;
    let before = stored_task(&w, id).await?;
    assert_is(&before, id, &w.alpha);

    let folders = tempfile::tempdir()?;
    let paths = Paths { runtime_dir: folders.path().join("run"), data_dir: folders.path().join("data") };
    paths.ensure()?;
    let lock = MoveLock::take(&paths, || panic!("no other move holds the lock")).await?;
    let to_beta = Destination::named(&w.alpha, "beta", None).await?;
    task_move::place(&w.alpha, &[id], to_beta, lock).await?.make(&w.alpha, w.ines, None).await?;

    let after = StoredRecord::task(&w.alpha, as_it_stands(&w.beta, id).await?).await?;
    assert_is(&after, id, &w.beta);
    assert_ne!(before.versioned().version, after.versioned().version);
    Ok(())
}
