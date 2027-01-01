use super::records::*;
use super::*;
use ankurah_commons::messaging::Message;
use ankurah_commons::property::Timestamp;
use ankurah_commons::records::Edited;
use fwd_core::intentions::{self, IntentionParts};
use fwd_core::memories::{self, Actor, Occasion, PlacedMemory};
use fwd_core::working_set::Holder;

/// The moment ten minutes into the hour `hour` of Friday and the days after it.
fn t(hour: i64) -> i64 {
    at(FRIDAY, hour, 10)
}

/// Says on the placed record `id` that `by` edited it at `at`.
async fn edited(team: &Team, id: EntityId, by: Option<EntityId>, at: i64) -> Result<()> {
    let placement: PlacementView = team.graph.get(id).await?;
    let trx = team.graph.begin();
    let edit = Edited { edited: Timestamp::from_unix_millis(at), by: by.map(Ref::new) };
    trx.edit(&placement)?.add_components(edit).await?;
    Ok(trx.commit().await?)
}

async fn actor(team: &Team, id: EntityId, subject: &str) -> Result<Actor> {
    Actor::read(&team.graph, id, Holder::Agent(subject)).await
}

/// `by`, the own thread of `session`, touches the memory `id` at `at`, for `words`.
async fn touches(team: &Team, (by, session): (EntityId, &Session), id: EntityId, at: i64, words: &str) -> Result<()> {
    let memory: PlacedMemory = team.graph.get(id).await?;
    let by = actor(team, by, &format!("{session}/{MAIN}")).await?;
    memories::touch(&team.graph, &by, &[memory], Occasion { words, scope: None, at }).await?;
    Ok(())
}

/// A question is used by its asking, which brings it to the session whoever asks it, and by an edit of its
/// text and a reply in its thread, where an agent of the session or a person made them.
#[tokio::test]
async fn work_on_a_question_is_its_asking_an_edit_of_it_and_a_reply_in_its_thread() -> Result<()> {
    let team = team().await?;
    let question = team.says(team.lead, t(0), ASKING).await?;
    let answering = || Saying { answers: Some(question), ..Default::default() };
    assert_eq!(team.worked_on(question).await?, t(0));
    team.says(team.other, t(9), answering()).await?;
    let (placement, said, made, routing) = team.message(team.lead, t(9), answering());
    team.make((placement, said, made, routing, migrated())).await?;
    assert_eq!(team.worked_on(question).await?, t(0), "a reply of another session's, and one a migration wrote");
    team.says(team.person, t(1), answering()).await?;
    assert_eq!(team.worked_on(question).await?, t(1));
    team.says(team.sub, t(3), answering()).await?;
    team.says(team.lead, t(2), answering()).await?;
    assert_eq!(team.worked_on(question).await?, t(3), "the last of them");
    let within = Saying { answers: Some(team.says(team.other, t(0), Saying::default()).await?), ..ASKING };
    let question_in_a_thread = team.says(team.lead, t(0), within.clone()).await?;
    let (placement, said, made, routing) = team.message(team.lead, t(1), Saying { asks: false, ..within });
    let said = Message { reply_to: Some(Ref::new(question_in_a_thread)), ..said };
    team.make((placement, said, made, routing)).await?;
    assert_eq!(team.worked_on(question_in_a_thread).await?, t(1), "a reply to one asked in another's thread");
    let remark = team.says(team.other, t(0), answering()).await?;
    let (placement, said, made, routing) = team.message(team.lead, t(4), answering());
    team.make((placement, Message { reply_to: Some(Ref::new(remark)), ..said }, made, routing)).await?;
    assert_eq!(team.worked_on(question).await?, t(4), "a reply in its thread to what another said there");

    for (by, used) in [(Some(team.person), t(5)), (Some(team.sub), t(5)), (Some(team.other), t(4)), (None, t(4))] {
        let question = team.says(team.lead, t(4), ASKING).await?;
        edited(&team, question, by, t(5)).await?;
        assert_eq!(team.worked_on(question).await?, used, "edited by {by:?}");
    }

    let (placement, said, made, routing) = team.message(team.other, t(6), ASKING);
    let to = Json::new(json!({"to": team.sub.to_base64()}));
    let asked = team.make((placement, said, made, MessageRouting { context: to, ..routing })).await?;
    assert_eq!(team.worked_on(asked).await?, t(6), "asked of the session by another's agent");
    Ok(())
}

/// A task is used by whatever changes it, whoever does it, since it does not say who did, and by a comment on
/// it and by the adding, the checking and the taking off of a step of it, where an agent of the session or a
/// person did them.
#[tokio::test]
async fn work_on_a_task_is_a_change_of_it_a_comment_on_it_and_a_step_of_it() -> Result<()> {
    let team = team().await?;
    let task = team.task(team.lead, TaskStatus::InProgress, t(0)).await?;
    let on_it = || Saying { on_task: Some(task), ..Default::default() };
    let step = async |by, added, ended: Option<(RelationStatus, EntityId, i64)>| {
        let of = team.says(team.other, t(0), Saying::default()).await?;
        let step = team.relation(RelationKind::StepOf, (of, task), by, added);
        let (closed_by, closed) = (ended.map(|(_, by, _)| Ref::new(by)), ended.map(|(.., at)| at));
        let status = ended.map_or(RelationStatus::Accepted, |(status, ..)| status);
        team.make(Relation { status, closed_by, closed, ..step }).await
    };
    assert_eq!(team.worked_on(task).await?, t(0));
    team.says(team.other, t(9), on_it()).await?;
    step(team.other, t(9), Some((RelationStatus::Resolved, team.other, t(9)))).await?;
    let (placement, said, made, routing) = team.message(team.lead, t(9), on_it());
    team.make((placement, said, made, routing, migrated())).await?;
    let step_of = (team.says(team.other, t(0), Saying::default()).await?, task);
    let made = team.relation(RelationKind::StepOf, step_of, team.lead, t(9));
    let checked = Relation { closed_by: Some(Ref::new(team.lead)), closed: Some(t(9)), ..made };
    team.make((Relation { status: RelationStatus::Resolved, ..checked }, migrated())).await?;
    assert_eq!(team.worked_on(task).await?, t(0), "another session's, and what a migration wrote");

    team.says(team.sub, t(1), on_it()).await?;
    assert_eq!(team.worked_on(task).await?, t(1));
    team.says(team.person, t(2), on_it()).await?;
    assert_eq!(team.worked_on(task).await?, t(2));
    step(team.lead, t(3), None).await?;
    assert_eq!(team.worked_on(task).await?, t(3));
    step(team.other, t(3), Some((RelationStatus::Resolved, team.person, t(4)))).await?;
    assert_eq!(team.worked_on(task).await?, t(4), "a step of another's that the person checked");
    step(team.other, t(3), Some((RelationStatus::Retracted, team.sub, t(5)))).await?;
    assert_eq!(team.worked_on(task).await?, t(5), "a step of another's that a subagent took off");
    Ok(())
}

/// An intention is used by its assignment to the session's own thread, the last where its principals of several
/// projects hold it, and by a rewording and a comment of an agent of the session or a person.
#[tokio::test]
async fn work_on_an_intention_is_its_assignment_a_rewording_and_a_comment_on_it() -> Result<()> {
    let team = team().await?;
    let intention = team.intention(team.lead, t(0)).await?;
    assert_eq!(team.worked_on(intention).await?, t(0));
    team.relates(RelationKind::AssignedTo, (intention, team.their_lead), team.their_lead, t(1)).await?;
    assert_eq!(team.worked_on(intention).await?, t(1));
    team.responds(team.other, t(9), intention).await?;
    let retracted = team.says(team.lead, t(9), Saying::default()).await?;
    let concerns = team.relation(RelationKind::Concerns, (retracted, intention), team.lead, t(9));
    team.make(Relation { status: RelationStatus::Retracted, ..concerns }).await?;
    let (placement, said, made, routing) = team.message(team.lead, t(9), Saying::default());
    let carried_over = team.make((placement, said, made, routing, migrated())).await?;
    team.relates(RelationKind::Concerns, (carried_over, intention), team.lead, t(9)).await?;
    let used = team.worked_on(intention).await?;
    assert_eq!(used, t(1), "another session's, one that is on it no more, and one that a migration wrote");
    team.responds(team.sub, t(2), intention).await?;
    assert_eq!(team.worked_on(intention).await?, t(2));
    team.responds(team.person, t(3), intention).await?;
    assert_eq!(team.worked_on(intention).await?, t(3));
    for (by, used) in [(Some(team.person), t(5)), (Some(team.lead), t(5)), (Some(team.other), t(4)), (None, t(4))] {
        let intention = team.intention(team.lead, t(4)).await?;
        edited(&team, intention, by, t(5)).await?;
        assert_eq!(team.worked_on(intention).await?, used, "reworded by {by:?}");
    }
    Ok(())
}

/// A memory came to the session when it was attached there, the last time where several of its agents have it,
/// however long ago it was written; and the two kinds of use of it are told apart.
#[tokio::test]
async fn a_memory_that_came_to_the_session_today_stands_however_old_it_is() -> Result<()> {
    let team = team().await?;
    let memory = team.memory(&[team.lead, team.other], t(0)).await?;
    for session in [&team.s1, &team.s2] {
        team.works(session, 0..=72).await?;
        assert_eq!(team.aged(session, memory).await?, (72, UseKind::Work, Fading::Forgotten), "{session}");
    }
    team.relates(RelationKind::AttachedTo, (memory, team.sub), team.sub, t(72)).await?;
    assert_eq!(team.aged(&team.s1, memory).await?, (0, UseKind::Work, Fading::Stands));
    assert_eq!(team.aged(&team.s2, memory).await?, (72, UseKind::Work, Fading::Forgotten));
    assert_eq!(team.uses(memory).await?, LastUses { work: t(72), touch: None, mention: None });
    touches(&team, (team.lead, &team.s1), memory, t(73), "The retry was capped by it.").await?;
    assert_eq!(team.uses(memory).await?, LastUses { work: t(72), touch: Some(t(73)), mention: None });
    Ok(())
}

/// A forgotten memory fades again from the hour of a mention on, as a use one hour past its first line does,
/// until the last hour before it would be forgotten once more; and stands from the hour of a touch on.
#[tokio::test]
async fn a_touch_makes_a_forgotten_memory_stand_and_a_mention_only_keeps_it_from_being_forgotten() -> Result<()> {
    let team = team().await?;
    let memory = team.memory(&[team.sub], t(0)).await?;
    team.works(&team.s1, 0..=25).await?;
    assert_eq!(team.aged(&team.s1, memory).await?, (25, UseKind::Work, Fading::Forgotten));
    team.names(team.lead, t(25), &[memory]).await?;
    assert_eq!(team.aged(&team.s1, memory).await?, (9, UseKind::Mention, Fading::Fades), "in the hour of the mention");
    team.works(&team.s1, 26..=40).await?;
    assert_eq!(team.aged(&team.s1, memory).await?, (24, UseKind::Mention, Fading::Fades), "in the last hour");
    team.works(&team.s1, [41]).await?;
    assert_eq!(team.aged(&team.s1, memory).await?, (25, UseKind::Mention, Fading::Forgotten));
    touches(&team, (team.lead, &team.s1), memory, t(41), "The retry was capped by it.").await?;
    assert_eq!(team.aged(&team.s1, memory).await?, (0, UseKind::Touch, Fading::Stands));
    Ok(())
}

/// Two sessions hold the same things and each works its own hours. What an agent does with a thing in one is no
/// use of it in the other, and what a person does with it is one in both, as old in each as its own hours since.
#[tokio::test]
async fn a_thing_forgotten_in_one_session_stands_in_another_that_uses_it() -> Result<()> {
    let team = team().await?;
    let memory = team.memory(&[team.lead, team.other], t(0)).await?;
    let (placement, said, made, routing) = team.message(team.lead, t(0), ASKING);
    let to = Json::new(json!({"to": team.other.to_base64()}));
    let question = team.make((placement, said, made, MessageRouting { context: to, ..routing })).await?;
    team.works(&team.s1, 0..=30).await?;
    team.works(&team.s2, 0..=34).await?;
    touches(&team, (team.other, &team.s2), memory, t(30), "The retry was capped by it.").await?;
    let answering = || Saying { answers: Some(question), ..Default::default() };
    team.says(team.other, t(30), answering()).await?;
    assert_eq!(team.aged(&team.s1, memory).await?, (30, UseKind::Work, Fading::Forgotten));
    assert_eq!(team.aged(&team.s2, memory).await?, (4, UseKind::Touch, Fading::Stands));
    assert_eq!(team.aged(&team.s1, question).await?, (30, UseKind::Work, Fading::Fades));
    assert_eq!(team.aged(&team.s2, question).await?, (4, UseKind::Work, Fading::Stands));

    team.works(&team.s1, [33]).await?;
    team.says(team.person, t(32), answering()).await?;
    assert_eq!(team.aged(&team.s1, question).await?, (1, UseKind::Work, Fading::Stands), "the person answered");
    assert_eq!(team.aged(&team.s2, question).await?, (2, UseKind::Work, Fading::Stands), "the person answered");
    Ok(())
}

/// Nothing that shows what a session holds uses it: the person's view of the session, what an agent is given of
/// its work and its memories, a memory shown with its touches, and the inbox. Nor is an intention used by its
/// withdrawal or by being taken off one of the two principals that hold it, though each writes a comment on
/// it, nor a memory by being let go of by one of two agents. A comment the same agent makes afterwards is.
#[tokio::test]
async fn printing_listing_showing_and_withdrawing_are_no_use() -> Result<()> {
    let team = team().await?;
    let memory = team.memory(&[team.lead, team.sub], t(0)).await?;
    team.says(team.lead, t(0), ASKING).await?;
    team.task(team.lead, TaskStatus::InProgress, t(0)).await?;
    let made = intentions::create(&team.graph, team.person, "Readers keep their place", "So they do.".into(), None);
    let intention: (PlacementView, IntentionParts) = made.await?;
    let id = intention.0.id();
    for to in [team.lead, team.their_lead] {
        team.relates(RelationKind::AssignedTo, (id, to), to, t(0)).await?;
    }
    team.works(&team.s1, 0..=3).await?;
    let before = team.held(&team.s1).await?;
    assert_eq!(before.len(), 4);
    assert!(before.values().all(|thing| thing.age == Some(Age { active_hours: 3, given_by: UseKind::Work })));

    session_view::read(&team.graph, "s1", Reader::Identity("ines")).await?.document("");
    let subject = format!("{}/{MAIN}", team.s1);
    let extent = fwd_core::working_set::Extent {
        sections: fwd_core::working_set::SectionKind::ALL.into(),
        ready_in: Some(team.graph.record()),
        ready: 5,
        unread: 5,
        hold_reasons: true,
    };
    fwd_core::working_set::read(&team.graph, Holder::Agent(&subject), &extent).await?;
    let shown: PlacedMemory = team.graph.get(memory).await?;
    memories::standing(&team.graph, &shown).await?;
    memories::touches(&team.graph, memory).await?;
    ops::inbox(&team.graph, team.lead, false).await?;
    for thing in before.keys() {
        ops::describe(&team.graph, *thing).await?;
    }
    assert_eq!(team.held(&team.s1).await?, before);

    let sub = actor(&team, team.sub, &format!("{}/a1", team.s1)).await?;
    memories::detach(&team.graph, &sub, &[shown], &[], "the lead keeps it").await?;
    intentions::unassign_from(&team.graph, team.person, &intention, &[team.their_lead], Some("one is enough")).await?;
    intentions::withdraw(&team.graph, team.person, &intention, "it is another's", None, None).await?;
    assert_eq!(team.held(&team.s1).await?, before);

    let withdrawn = fwd_core::now_ms();
    intentions::respond(&team.graph, team.person, &intention, "Whose is it?").await?;
    assert!(team.worked_on(id).await? >= withdrawn);
    Ok(())
}

/// Each thing is given once, with its title and by its kind, whoever of the session holds it: a question that
/// one of its agents asks another of them, what its retired agent left on hold, and a task by whether it is
/// worked on or waits.
#[tokio::test]
async fn what_a_session_holds_is_given_once_by_its_kind() -> Result<()> {
    let team = team().await?;
    let (placement, said, made, routing) = team.message(team.lead, t(0), ASKING);
    let to = Json::new(json!({"to": team.sub.to_base64()}));
    let question = team.make((placement, said, made, MessageRouting { context: to, ..routing })).await?;
    let mut expected = BTreeMap::from([(question, (HeldKind::Question, "Is the retry capped?"))]);
    for (status, kind) in [
        (TaskStatus::InProgress, HeldKind::ActiveTask),
        (TaskStatus::InReview, HeldKind::ActiveTask),
        (TaskStatus::Open, HeldKind::WaitingTask),
        (TaskStatus::Proposed, HeldKind::WaitingTask),
    ] {
        expected.insert(team.task(team.lead, status, t(0)).await?, (kind, "Cap the backoff"));
    }
    expected.insert(team.task(team.sub, TaskStatus::OnHold, t(0)).await?, (HeldKind::WaitingTask, "Cap the backoff"));
    let intention = team.intention(team.lead, t(0)).await?;
    expected.insert(intention, (HeldKind::Intention, "Readers keep their place"));
    for to in [&[team.lead, team.sub][..], &[team.sub]] {
        expected.insert(team.memory(to, t(0)).await?, (HeldKind::Memory, "Reads alone are retried"));
    }
    team.task(team.lead, TaskStatus::Done, t(0)).await?;
    team.memory(&[team.other], t(0)).await?;
    team.intention(team.other, t(0)).await?;
    ops::retire_principal(&team.graph, "impl-sam").await?;

    let mut held = team.given(&team.s1).await?;
    held.sort_by_key(|thing| thing.id);
    let given: Vec<_> = held.iter().map(|thing| (thing.id, (thing.kind, thing.title.as_deref().unwrap()))).collect();
    assert_eq!(given, expected.into_iter().collect::<Vec<_>>());
    Ok(())
}
