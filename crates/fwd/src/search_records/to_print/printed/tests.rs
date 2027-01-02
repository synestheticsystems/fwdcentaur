use super::*;
use crate::search_records::made_up::two::{two, Two};
use crate::search_records::made_up::{
    comment_about_by_hand, comment_by_hand, remembered, scope, set_status, task, unreadable_message, untitled_scope,
    untitled_task, ScratchIndex, WRITTEN_ON,
};
use anyhow::{Context, Result};
use fwd_core::model::{FormerId, MessagePriority, RelationKind, ScopeStatus};
use fwd_core::ops::{CreateDecision, CreateScope, CreateTask};
use fwd_core::rules::short_id;
use fwd_core::rules::DecisionMove;
use std::collections::HashMap;
use std::time::Duration;

/// The record `id` as a line prints it for a searcher in `graph`'s project.
async fn printed(graph: &ProjectGraph, id: EntityId) -> Result<PrintedRecord> {
    Ok(printed_record(graph, id).await?.expect("the record is there"))
}

/// The scope `id` of `project`, as it is printed.
fn called(id: EntityId, project: &ProjectGraph, title: &str) -> PrintedScope {
    let read = ReadScope { project: project.record().to_base64(), title: title.into() };
    PrintedScope { id: id.to_base64(), read: Some(read) }
}

/// What is printed of a record of `project` that is no message, has no number and holds in no scope.
fn titled(kind: SearchedKind, project: &ProjectGraph, title: &str, state: &str) -> PrintedRecord {
    PrintedRecord {
        kind,
        project: project.record().to_base64(),
        number: None,
        title: title.into(),
        state: state.into(),
        scopes: Some(Vec::new()),
        said: None,
    }
}

/// Posts a comment of Ines's in alpha.
async fn posted(w: &Two, text: &str, about: MessageContext) -> Result<EntityId> {
    ops::post_message(&w.alpha, w.ines, text, MessagePriority::Next, about).await
}

/// Keeps in alpha that `record` had an id before it was renumbered, and gives that id.
async fn former_id_of(w: &Two, record: EntityId) -> Result<EntityId> {
    let former = EntityId::random();
    let trx = w.alpha.begin();
    trx.create(&FormerId { project: w.alpha.project(), former: former.to_base64(), record }).await?;
    trx.commit().await?;
    Ok(former)
}

#[tokio::test]
async fn a_task_on_hold_is_printed_so_with_the_scopes_it_is_worked_in_the_first_it_came_to_first() -> Result<()> {
    let w = two().await?;
    let (quay, pier) = (scope(&w, "The quay").await?, scope(&w, "The pier").await?);
    let spec = CreateTask { title: "Count the lanterns".into(), scope: Some(quay), ..Default::default() };
    let first_in_the_quay = ops::create_task(&w.alpha, w.ines, spec).await?;
    let spec = CreateTask { title: "Trim the wicks".into(), scope: Some(pier), ..Default::default() };
    let first_on_the_pier = ops::create_task(&w.alpha, w.ines, spec).await?;
    // Their order is by the millisecond each relation was made in.
    tokio::time::sleep(Duration::from_millis(2)).await;
    ops::change_scopes(&w.alpha, w.ines, first_in_the_quay, &[pier], &[]).await?;
    ops::change_scopes(&w.alpha, w.ines, first_on_the_pier, &[quay], &[]).await?;
    ops::hold(&w.alpha, w.ines, first_in_the_quay, "The boats are out").await?;

    let (quay, pier) = (called(quay, &w.alpha, "The quay"), called(pier, &w.alpha, "The pier"));
    let wanted = PrintedRecord {
        scopes: Some(vec![quay.clone(), pier.clone()]),
        ..titled(SearchedKind::Task, &w.alpha, "Count the lanterns", "on_hold")
    };
    assert_eq!(printed(&w.alpha, first_in_the_quay).await?, wanted);
    let wanted = PrintedRecord {
        scopes: Some(vec![pier, quay]),
        ..titled(SearchedKind::Task, &w.alpha, "Trim the wicks", "open")
    };
    assert_eq!(printed(&w.alpha, first_on_the_pier).await?, wanted);
    Ok(())
}

#[tokio::test]
async fn a_decision_is_printed_with_its_number_and_the_scope_it_governs_and_a_repealed_one_says_so() -> Result<()> {
    let w = two().await?;
    let quay = scope(&w, "The quay").await?;
    let spec = CreateDecision { title: "The quay is lit first".into(), scope: Some(quay), ..Default::default() };
    let of_the_quay = ops::create_decision(&w.alpha, w.ines, spec).await?;
    let spec = CreateDecision { title: "Lanterns are lit at dusk".into(), ..Default::default() };
    let of_the_project = ops::create_decision(&w.alpha, w.ines, spec).await?;
    ops::move_decision(&w.alpha, w.ines, of_the_quay, DecisionMove::Repeal, "The quay is closed").await?;

    let wanted = PrintedRecord {
        number: Some(1),
        scopes: Some(vec![called(quay, &w.alpha, "The quay")]),
        ..titled(SearchedKind::Decision, &w.alpha, "The quay is lit first", "repealed")
    };
    assert_eq!(printed(&w.alpha, of_the_quay).await?, wanted);
    let wanted = PrintedRecord {
        number: Some(2),
        ..titled(SearchedKind::Decision, &w.alpha, "Lanterns are lit at dusk", "accepted")
    };
    assert_eq!(printed(&w.alpha, of_the_project).await?, wanted);
    Ok(())
}

#[tokio::test]
async fn a_scope_is_printed_with_its_status() -> Result<()> {
    let w = two().await?;
    let spec = CreateScope { title: "The quay".into(), status: ScopeStatus::Paused, ..Default::default() };
    let quay = ops::create_scope(&w.alpha, w.ines, spec).await?;
    assert_eq!(printed(&w.alpha, quay).await?, titled(SearchedKind::Scope, &w.alpha, "The quay", "paused"));
    Ok(())
}

#[tokio::test]
async fn an_intention_is_printed_as_open_until_it_was_fulfilled_or_withdrawn() -> Result<()> {
    let w = two().await?;
    let title = "Boats find the quay";
    let made = || intentions::create(&w.alpha, w.ines, title, "Also at night".to_string(), None);
    let (open, fulfilled, withdrawn) = (made().await?, made().await?, made().await?);
    intentions::fulfil(&w.alpha, w.ines, &fulfilled, None, None, None).await?;
    intentions::withdraw(&w.alpha, w.ines, &withdrawn, "No boat comes", None, None).await?;

    for ((placement, _), state) in [(open, "open"), (fulfilled, "fulfilled"), (withdrawn, "withdrawn")] {
        let wanted = titled(SearchedKind::Intention, &w.alpha, title, state);
        assert_eq!(printed(&w.alpha, placement.id()).await?, wanted);
    }
    Ok(())
}

#[tokio::test]
async fn a_message_that_asks_is_printed_as_a_question_and_any_other_as_a_comment_with_the_day_and_its_text(
) -> Result<()> {
    let w = two().await?;
    let of_the_project = MessageContext { asks_project: true, ..Default::default() };
    let question = printed(&w.alpha, posted(&w, "How many are lit, @ines?", of_the_project).await?).await?;
    assert_eq!((question.kind, &*question.state), (SearchedKind::Question, "active"));
    assert_eq!(question.said.expect("a message says something").text, "How many are lit, @ines?");

    let comment = comment_by_hand(&w, "Seven are lit", None, None).await?;
    set_status(&w.alpha, comment, MessageStatus::Resolved).await?;
    let said = Said { day: WRITTEN_ON.into(), text: "Seven are lit".into() };
    let wanted = PrintedRecord { said: Some(said), ..titled(SearchedKind::Comment, &w.alpha, "", "resolved") };
    assert_eq!(printed(&w.alpha, comment).await?, wanted);
    Ok(())
}

#[tokio::test]
async fn a_message_holds_in_the_scopes_of_what_it_is_on_and_then_in_the_one_it_names_once() -> Result<()> {
    let w = two().await?;
    let (quay, pier, mole) = (scope(&w, "The quay").await?, scope(&w, "The pier").await?, scope(&w, "The mole").await?);
    let spec = CreateTask { title: "Count the lanterns".into(), scope: Some(quay), ..Default::default() };
    let task = ops::create_task(&w.alpha, w.ines, spec).await?;
    tokio::time::sleep(Duration::from_millis(2)).await;
    ops::change_scopes(&w.alpha, w.ines, task, &[pier], &[]).await?;
    let spec = CreateDecision { title: "The mole stays dark".into(), scope: Some(mole), ..Default::default() };
    let decision = ops::create_decision(&w.alpha, w.ines, spec).await?;

    let on_task = MessageContext { task_id: Some(task), ..Default::default() };
    let opening = posted(&w, "Seven so far", on_task.clone()).await?;
    let naming_a_third =
        posted(&w, "Eight with the mole", MessageContext { scope_id: Some(mole), ..on_task.clone() }).await?;
    let naming_one_of_the_tasks =
        posted(&w, "Nine", MessageContext { scope_id: Some(pier), ..on_task.clone() }).await?;
    // Its decision is passed by, since it is on its task.
    let on_both = MessageContext { decision_id: Some(decision), ..on_task };
    let on_both = posted(&w, "Ten", on_both).await?;
    let on_decision = MessageContext { decision_id: Some(decision), ..Default::default() };
    let on_decision = posted(&w, "Until the boats are in", on_decision).await?;
    let on_nothing = comment_by_hand(&w, "Eleven", None, Some(quay)).await?;

    let reply = comment_by_hand(&w, "Which seven", Some(opening), Some(mole)).await?;
    let reply_to_one_that_names_a_scope = comment_by_hand(&w, "Which eleven", Some(on_nothing), None).await?;
    // It would hold in the scopes of the task, were the thread followed on from the message that opens its own.
    let reply_to_a_reply = comment_by_hand(&w, "Those by the mole", Some(reply), None).await?;

    for (message, wanted) in [
        (opening, &["The quay", "The pier"][..]),
        (naming_a_third, &["The quay", "The pier", "The mole"]),
        (naming_one_of_the_tasks, &["The quay", "The pier"]),
        (on_both, &["The quay", "The pier"]),
        (on_decision, &["The mole"]),
        (on_nothing, &["The quay"]),
        (reply, &["The quay", "The pier", "The mole"]),
        (reply_to_one_that_names_a_scope, &["The quay"]),
        (reply_to_a_reply, &["The mole"]),
    ] {
        let message = printed(&w.alpha, message).await?;
        let scopes: Vec<&str> =
            message.scopes.iter().flatten().filter_map(|scope| Some(&*scope.read.as_ref()?.title)).collect();
        assert_eq!(scopes, wanted, "{:?}", message.said);
    }
    Ok(())
}

/// The search index keeps the record that a message is on, and a line names the scopes of it, each by a rule of its own
/// crate. Each thing a message can be on holds in a scope of its own here, so the scopes say which one the line went by.
#[tokio::test]
async fn a_message_holds_in_the_scope_of_the_record_that_the_search_index_has_it_on() -> Result<()> {
    let w = two().await?;
    let (quay, pier, mole) = (scope(&w, "The quay").await?, scope(&w, "The pier").await?, scope(&w, "The mole").await?);
    let spec = CreateTask { title: "Count the lanterns".into(), scope: Some(quay), ..Default::default() };
    let task = ops::create_task(&w.alpha, w.ines, spec).await?;
    let spec = CreateDecision { title: "The pier stays dark".into(), scope: Some(pier), ..Default::default() };
    let decision = ops::create_decision(&w.alpha, w.ines, spec).await?;
    let opening = comment_by_hand(&w, "Seven so far", None, Some(mole)).await?;
    let scope_of = HashMap::from(
        [(task, quay), (decision, pier), (opening, mole)].map(|(thing, scope)| (thing.to_base64(), scope.to_base64())),
    );

    let mut messages = Vec::new();
    for task_id in [None, Some(task)] {
        for decision_id in [None, Some(decision)] {
            for thread in [None, Some(opening)] {
                let about = MessageContext { task_id, decision_id, ..Default::default() };
                messages.push(comment_about_by_hand(&w, "Eight", thread, about).await?);
            }
        }
    }
    let index = ScratchIndex::filled_from(&[&w.alpha]).await?;
    let is_on = index.rows("SELECT id, on_record FROM record WHERE on_record IS NOT NULL")?;
    let is_on: HashMap<String, String> =
        is_on.into_iter().filter_map(|row| row.try_into().ok()).map(|[id, on]: [String; 2]| (id, on)).collect();
    assert_eq!(messages.iter().filter(|message| is_on.contains_key(&message.to_base64())).count(), 7, "all but one");
    for message in messages {
        let wanted: Vec<&String> = is_on.get(&message.to_base64()).map(|on| &scope_of[on]).into_iter().collect();
        let scopes = printed(&w.alpha, message).await?.scopes.context("what it is on reads")?;
        assert_eq!(scopes.iter().map(|scope| &scope.id).collect::<Vec<_>>(), wanted);
    }
    Ok(())
}

#[tokio::test]
async fn a_scope_is_given_once_by_the_id_it_has_now_and_one_that_is_not_held_is_left_out() -> Result<()> {
    let w = two().await?;
    let quay = scope(&w, "The quay").await?;
    let formerly = former_id_of(&w, quay).await?;
    let opening = comment_by_hand(&w, "Seven so far", None, Some(quay)).await?;
    let reply = comment_by_hand(&w, "Which seven", Some(opening), Some(formerly)).await?;
    for message in [reply, comment_by_hand(&w, "Eight", None, Some(formerly)).await?] {
        assert_eq!(printed(&w.alpha, message).await?.scopes, Some(vec![called(quay, &w.alpha, "The quay")]));
    }
    let nowhere = comment_by_hand(&w, "Nine", None, Some(EntityId::random())).await?;
    assert_eq!(printed(&w.alpha, nowhere).await?.scopes, Some(Vec::new()));
    Ok(())
}

#[tokio::test]
async fn a_record_of_another_project_is_printed_with_that_project_its_scopes_and_the_names_of_its_records() -> Result<()>
{
    let w = two().await?;
    let quay = CreateScope { title: "The far quay".into(), ..Default::default() };
    let quay = ops::create_scope(&w.beta, w.omar, quay).await?;
    let spec = CreateDecision { title: "Wicks are trimmed at noon".into(), scope: Some(quay), ..Default::default() };
    let decision = ops::create_decision(&w.beta, w.omar, spec).await?;
    let spec = CreateTask { title: "Trim the wicks".into(), scope: Some(quay), ..Default::default() };
    let task = ops::create_task(&w.beta, w.omar, spec).await?;
    let about = MessageContext { task_id: Some(task), ..Default::default() };
    let text = format!("[[{}]] waits for @omar", task.to_base64());
    let comment = ops::post_message(&w.beta, w.omar, &text, MessagePriority::Next, about).await?;

    let scopes = Some(vec![called(quay, &w.beta, "The far quay")]);
    let wanted = PrintedRecord {
        number: Some(1),
        scopes: scopes.clone(),
        ..titled(SearchedKind::Decision, &w.beta, "Wicks are trimmed at noon", "accepted")
    };
    assert_eq!(printed(&w.alpha, decision).await?, wanted);
    let wanted =
        PrintedRecord { scopes: scopes.clone(), ..titled(SearchedKind::Task, &w.beta, "Trim the wicks", "open") };
    assert_eq!(printed(&w.alpha, task).await?, wanted);
    let comment = printed(&w.alpha, comment).await?;
    assert_eq!((comment.project, comment.scopes), (w.beta.record().to_base64(), scopes));
    let said = comment.said.expect("a message says something").text;
    assert_eq!(said, "[Trim the wicks in beta] waits for @omar in beta");
    Ok(())
}

#[tokio::test]
async fn a_record_that_holds_in_a_scope_of_another_project_has_that_project_said_of_the_scope() -> Result<()> {
    let w = two().await?;
    let quay = CreateScope { title: "The far quay".into(), ..Default::default() };
    let quay = ops::create_scope(&w.beta, w.omar, quay).await?;
    let counted = task(&w, "Count the lanterns").await?;
    ops::change_scopes(&w.alpha, w.ines, counted, &[quay], &[]).await?;
    let counted = printed(&w.alpha, counted).await?;
    assert_eq!(counted.project, w.alpha.record().to_base64());
    assert_eq!(counted.scopes, Some(vec![called(quay, &w.beta, "The far quay")]));
    Ok(())
}

#[tokio::test]
async fn a_text_names_a_record_by_what_it_is_called_now_also_where_it_holds_an_id_the_record_had_before() -> Result<()>
{
    let w = two().await?;
    let counted = task(&w, "Count the lanterns").await?;
    let formerly = former_id_of(&w, counted).await?.to_base64();
    let memory = remembered(&w.alpha).await?.1 .0.id().to_base64();

    // Outside double brackets the start of an id is a word like any other.
    let start = &formerly[..8];
    let text = format!("As [[{formerly}]] has it, {start}, and as [[{memory}]]");
    let comment = printed(&w.alpha, comment_by_hand(&w, &text, None, None).await?).await?;
    let wanted = format!("As [Count the lanterns] has it, {start}, and as [Lanterns are counted at noon]");
    assert_eq!(comment.said.expect("a message says something").text, wanted);

    let after = printed(&w.alpha, task(&w, &format!("Trim them after [[{formerly}]]")).await?).await?;
    assert_eq!(after.title, "Trim them after [Count the lanterns]");
    let scope = scope(&w, &format!("Where [[{formerly}]] is done")).await?;
    let there = printed(&w.alpha, comment_by_hand(&w, "Seven", None, Some(scope)).await?).await?;
    assert_eq!(there.scopes, Some(vec![called(scope, &w.alpha, "Where [Count the lanterns] is done")]));
    Ok(())
}

#[tokio::test]
async fn nothing_is_printed_of_a_deleted_message_of_a_kind_that_is_not_searched_and_of_an_id_that_names_nothing(
) -> Result<()> {
    let w = two().await?;
    let quay = scope(&w, "The quay").await?;
    let spec = CreateTask { title: "Count the lanterns".into(), scope: Some(quay), ..Default::default() };
    let task = ops::create_task(&w.alpha, w.ines, spec).await?;
    let worked_in = w.alpha.relations_from(task, Some(RelationKind::WorkedIn)).await?[0].id();
    let deleted = comment_by_hand(&w, "Seven so far", None, None).await?;
    set_status(&w.alpha, deleted, MessageStatus::Deleted).await?;
    let memory = remembered(&w.alpha).await?.1 .0.id();

    for (what, id) in [
        ("a deleted message", deleted),
        ("a memory", memory),
        ("a relation", worked_in),
        ("a principal", w.ines),
        ("an id that names nothing", EntityId::random()),
    ] {
        assert_eq!(printed_record(&w.alpha, id).await?, None, "{what}");
    }
    Ok(())
}

#[tokio::test]
async fn a_title_that_holds_no_value_is_an_error_that_names_its_record_and_not_a_record_that_is_not_there() -> Result<()>
{
    let w = two().await?;
    let task = untitled_task(&w).await?;
    let read = printed_record(&w.alpha, task).await;
    assert!(matches!(&read, Err(NotRead::Value { record, .. }) if *record == task), "{read:?}");
    Ok(())
}

#[tokio::test]
async fn a_scope_or_a_record_in_a_text_that_does_not_read_is_named_by_its_id_and_the_record_is_printed() -> Result<()> {
    let w = two().await?;
    let (scope, task) = (untitled_scope(&w).await?, untitled_task(&w).await?);
    let text = format!("As [[{}]] has it", task.to_base64());
    let comment = printed(&w.alpha, comment_by_hand(&w, &text, None, Some(scope)).await?).await?;
    assert_eq!(comment.scopes, Some(vec![PrintedScope { id: scope.to_base64(), read: None }]));
    let said = comment.said.expect("a message says something").text;
    assert_eq!(said, format!("As [{}] has it", short_id(&task)));
    assert!(ops::render_references(&w.alpha, &text).await.is_err(), "whoever reads the text for itself is told");
    Ok(())
}

#[tokio::test]
async fn where_a_reply_holds_is_not_known_where_what_the_message_it_answers_is_on_does_not_read() -> Result<()> {
    let w = two().await?;
    let counted = task(&w, "Count the lanterns").await?;
    let at = decision_log::parse_date(WRITTEN_ON)?;
    let trx = w.node.begin();
    let opening = unreadable_message::on_task(w.alpha.project(), counted, w.ines, at, "Seven so far");
    let opening = trx.create(&opening).await?.0.id();
    trx.commit().await?;
    let reply = comment_by_hand(&w, "Which seven", Some(opening), Some(scope(&w, "The quay").await?)).await?;

    assert_eq!(printed(&w.alpha, reply).await?.scopes, None);
    let read = printed_record(&w.alpha, opening).await;
    assert!(matches!(&read, Err(NotRead::Value { record, .. }) if *record == opening), "{read:?}");
    Ok(())
}
