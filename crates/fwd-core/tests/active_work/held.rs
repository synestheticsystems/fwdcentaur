//! Which of the records a session holds are active, each given once, and what is told of one that does not
//! read.

use super::relation_of_a_word::make_relation;
use super::*;
use ankurah::property::Json;
use ankurah::{Ref, View};
use ankurah_commons::cognition::Intention;
use ankurah_commons::property::Timestamp;
use ankurah_commons::records::{
    AcceptanceCriteria, Closed, Created, Description, Edited, EditedView, Labels, Priority, Reason as Why, Title,
};
use fwd_core::memories::{self, Actor, NewMemory};
use fwd_core::messages;
use fwd_core::working_set::Holder;

mod unplaced {
    use ankurah::Component;
    use serde::{Deserialize, Serialize};

    /// A placement that names no project, by the name fwd's is read by.
    #[derive(Component, Debug, Clone, Serialize, Deserialize)]
    #[component(no_ffi)]
    pub struct Placement {}
}

/// A task in progress and one in review are active. One in the backlog, open or proposed, and one on hold
/// are not, since no one works on them now; nor is one that is done.
#[tokio::test]
async fn a_task_is_active_while_it_is_in_progress_or_in_review() -> Result<()> {
    let t = two().await?;
    let lead = agent(&t.alpha, "lead-sam", LEAD).await?;
    let made = |title: &'static str, propose: bool, needs_review: bool| {
        let spec = CreateTask { title: title.into(), propose, needs_review, ..Default::default() };
        let alpha = t.alpha.clone();
        async move {
            let task = ops::create_task(&alpha, lead, spec).await?;
            ops::assign(&alpha, lead, task, Some(lead)).await?;
            anyhow::Ok(task)
        }
    };
    made("Log each retry", false, false).await?;
    made("Name the page", true, false).await?;
    let retry = made("Retry on disconnect", false, false).await?;
    let cap = made("Cap the backoff", false, true).await?;
    let (panel, copy) = (made("Draw the panel", false, false).await?, made("Write the copy", false, false).await?);
    for task in [retry, cap, panel, copy] {
        ops::start(&t.alpha, lead, task, None).await?;
    }
    ops::transition(&t.alpha, lead, cap, Verb::Submit, Some("commit 61d5e13, its tests")).await?;
    ops::hold(&t.alpha, lead, panel, "waits for the merge of pull request 12").await?;
    ops::transition(&t.alpha, lead, copy, Verb::Done, None).await?;
    let active = records(&t.alpha, ActiveFor::Agent(LEAD)).await?;
    assert_eq!(active, [callers(retry, ActiveKind::Task), callers(cap, ActiveKind::Task)]);
    Ok(())
}

/// A session's active intentions are those of its own thread that have not ended: not one that was fulfilled
/// or withdrawn and is still assigned, and not one assigned to a subagent alone. One that both of the own
/// thread's principals hold is given once, and one assigned by an id it had before it was renumbered is
/// given by the id it has now.
#[tokio::test]
async fn the_active_intentions_are_the_own_threads_that_have_not_ended() -> Result<()> {
    let t = two().await?;
    let lead = agent(&t.alpha, "lead-sam", LEAD).await?;
    let their_lead = agent(&t.beta, "lead-sam", LEAD).await?;
    let subagent = agent(&t.alpha, "impl-sam", SUBAGENT).await?;
    let made = |title: &'static str| intentions::create(&t.alpha, t.ines, title, String::new(), None);
    let (place, done, dropped) =
        (made("Readers keep their place").await?, made("Name the page").await?, made("Keep a reading list").await?);
    for it in [&place, &done, &dropped] {
        intentions::assign(&t.alpha, lead, it, lead).await?;
    }
    intentions::assign(&t.beta, their_lead, &place, their_lead).await?;
    intentions::fulfil(&t.alpha, t.ines, &done, None, None, None).await?;
    intentions::withdraw(&t.alpha, t.ines, &dropped, "the search team owns it", None, None).await?;
    intention(&t.alpha, subagent, "Draw the panel").await?;
    let renumbered = made("Logs name their run").await?.0.id();
    let former = EntityId::from_bytes([7; 32]);
    let trx = t.alpha.begin();
    trx.create(&FormerId { project: t.alpha.project(), former: former.to_base64(), record: renumbered }).await?;
    trx.commit().await?;
    make_relation(&t.alpha, lead, Some("assigned_to"), (former, lead), RelationStatus::Accepted).await?;

    // Both may be assigned in one millisecond, and then go by their relations' ids.
    let mut active = records(&t.alpha, ActiveFor::Agent(LEAD)).await?;
    let mut expected = [place.0.id(), renumbered].map(|id| callers(id, ActiveKind::Intention));
    active.sort_by_key(|r| r.id);
    expected.sort_by_key(|r| r.id);
    assert_eq!(active, expected);
    Ok(())
}

/// A record that comes to the caller in two ways is given once, by the nearer: a question the subagent asks
/// the session's own thread is the caller's to each of them, and where which of the two asks is not known it
/// is the own thread's, the first of the session.
#[tokio::test]
async fn a_record_held_in_two_ways_is_given_once_by_the_nearer() -> Result<()> {
    let t = two().await?;
    let lead = agent(&t.alpha, "lead-sam", LEAD).await?;
    let subagent = agent(&t.alpha, "impl-sam", SUBAGENT).await?;
    let question = asked(&t.alpha, subagent, lead, "Is the backoff doubled?").await?;
    let session = session("s1");
    for (whose, given) in [
        (ActiveFor::Agent(LEAD), callers(question, ActiveKind::Question)),
        (ActiveFor::Agent(SUBAGENT), callers(question, ActiveKind::Question)),
        (ActiveFor::Session(&session), held_by("lead-sam", question, ActiveKind::Question)),
    ] {
        assert_eq!(records(&t.alpha, whose).await?, [given], "{whose:?}");
    }
    Ok(())
}

/// A question whose last edit does not read is active all the same: that it is open and whom it asks are known,
/// and no reader of its id needs the edit.
#[tokio::test]
async fn a_question_whose_last_edit_does_not_read_is_active() -> Result<()> {
    let t = two().await?;
    let lead = agent(&t.alpha, "lead-sam", LEAD).await?;
    let question = asked(&t.alpha, lead, t.ines, "Is the backof doubled?").await?;
    ops::edit_message(&t.alpha, lead, question, "Is the backoff doubled?").await?;
    let placement: PlacementView = t.alpha.get(question).await?;
    let trx = t.alpha.begin();
    let by = trx.edit_part::<Edited>(&placement).await?.by()?;
    by.backend.set(by.property, Some(ankurah::Value::Bool(true)));
    trx.commit().await?;
    let edited = t.alpha.component_of::<EditedView>(&placement).await?.expect("edited");
    assert!(messages::last_edit(&edited).is_err(), "its editor does not read");

    let active = read(&t.alpha, ActiveFor::Agent(LEAD)).await?;
    assert_eq!(active.records, [callers(question, ActiveKind::Question)]);
    assert_eq!(active.unreadable, BTreeSet::new());
    Ok(())
}

/// A memory attached to the session is not among what is active, since a search finds no memory yet: a
/// session that holds nothing but one holds nothing active, and beside a task in progress the task alone is
/// given. The memory is attached to the session's principal all the while.
#[tokio::test]
async fn a_memory_attached_to_the_session_is_not_among_what_is_active() -> Result<()> {
    let t = two().await?;
    let lead = agent(&t.alpha, "lead-sam", LEAD).await?;
    let actor = Actor::read(&t.alpha, lead, Holder::Agent(LEAD)).await?;
    let new =
        NewMemory { title: "Reads alone are retried", why: "a write sent again made two records", description: "" };
    let memory = memories::create(&t.alpha, &actor, new).await?.memory.0.id();
    let attached = || async {
        let attached = memories::attached_to_any(&t.alpha, &BTreeSet::from([lead])).await?;
        anyhow::Ok(attached.listed.iter().map(|a| a.memory.0.id()).collect::<Vec<_>>())
    };
    assert_eq!(attached().await?, [memory]);
    assert_eq!(records(&t.alpha, ActiveFor::Agent(LEAD)).await?, []);
    let retry = started(&t.alpha, lead, "Retry on disconnect").await?;
    assert_eq!(attached().await?, [memory]);
    assert_eq!(records(&t.alpha, ActiveFor::Agent(LEAD)).await?, [callers(retry, ActiveKind::Task)]);
    Ok(())
}

/// A value that does not read leaves the rest standing, and the id of what it is a value of is told: a task
/// in progress whose title does not read, an assignment of an intention that does not say whether it holds,
/// by the relation's id, one of an id that names no intention, and an intention closed with an outcome that
/// is no outcome's word, and one whose project does not read, by its own id.
#[tokio::test]
async fn what_does_not_read_is_told_by_its_id_and_leaves_the_rest_standing() -> Result<()> {
    let t = two().await?;
    let lead = agent(&t.alpha, "lead-sam", LEAD).await?;
    let retry = started(&t.alpha, lead, "Retry on disconnect").await?;
    let place = intention(&t.alpha, lead, "Readers keep their place").await?;

    let task = t.alpha.get::<TaskView>(retry).await?.to_model()?;
    let trx = t.node.begin();
    let untitled = trx
        .create(&(
            task,
            untitled::Title {},
            Description { description: String::new() },
            Why { reason: String::new() },
            AcceptanceCriteria { criteria: String::new() },
            Priority { priority: None },
            Labels { labels: Json::new(json!([])) },
        ))
        .await?
        .0
        .id();
    let ended_somehow = trx
        .create(&(
            Placement { project: t.alpha.project() },
            Intention {},
            Title { title: "Keep a reading list".into() },
            Description { description: String::new() },
            Created { created: Timestamp::from_unix_millis(1), by: Ref::new(lead) },
            Closed {
                closed: Some(Timestamp::from_unix_millis(2)),
                by: None,
                outcome: Some("paused".into()),
                reason: None,
            },
        ))
        .await?
        .0
        .id();
    let in_no_project = trx
        .create(&(
            unplaced::Placement {},
            Intention {},
            Title { title: "Keep a map".into() },
            Description { description: String::new() },
            Created { created: Timestamp::from_unix_millis(1), by: Ref::new(lead) },
        ))
        .await?
        .0
        .id();
    trx.commit().await?;
    let nobodys = EntityId::from_bytes([7; 32]);
    let assign = |from: EntityId, status: Option<RelationStatus>| {
        make_relation(&t.alpha, lead, Some("assigned_to"), (from, lead), status)
    };
    let without_status = assign(place, None).await?;
    assign(nobodys, Some(RelationStatus::Accepted)).await?;
    assign(ended_somehow, Some(RelationStatus::Accepted)).await?;
    assign(in_no_project, Some(RelationStatus::Accepted)).await?;

    let active = read(&t.alpha, ActiveFor::Agent(LEAD)).await?;
    assert_eq!(active.records, [callers(retry, ActiveKind::Task), callers(place, ActiveKind::Intention)]);
    assert_eq!(active.unreadable, BTreeSet::from([untitled, without_status, nobodys, ended_somehow, in_no_project]));
    Ok(())
}
