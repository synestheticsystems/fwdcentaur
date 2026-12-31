use super::*;
use fwd_core::memories::{Occasion, Touch};
use fwd_core::ops::CreateTask;

/// The attachments there have been of `memory`, those that ended first: to whom, and why it was let
/// go.
async fn history(w: &World, memory: &PlacedMemory) -> Result<Vec<(EntityId, Option<String>)>> {
    let standing = memories::standing(&w.widgets, memory).await?;
    let every = standing.detached.iter().chain(&standing.attached);
    every.map(|r| Ok((r.to_id()?, r.closed_reason()?))).collect()
}

#[tokio::test]
async fn a_memory_attached_twice_is_attached_once_and_one_attached_again_keeps_the_attachment_that_ended() -> Result<()>
{
    let w = world().await?;
    let sams = memory(&w.widgets, &w.sam().await?, RETRY).await?;
    let tide = w.tide().await?;
    let first = attach(&w.widgets, &tide, &sams).await?;
    let again = attach(&w.widgets, &tide, &sams).await?;
    assert_eq!(again.id(), first.id(), "the attachment that stands");

    memories::detach(&w.widgets, &tide, std::slice::from_ref(&sams), &[], "merged").await?;
    attach(&w.widgets, &tide, &sams).await?;
    let history = history(&w, &sams).await?;
    assert_eq!(history[0], (w.tide, Some("merged".into())), "the one that ended");
    // Both may have been made in one millisecond.
    assert_eq!(BTreeSet::from_iter(history[1..].to_vec()), BTreeSet::from([(w.sam, None), (w.tide, None)]));
    Ok(())
}

/// The lead's thread lets a memory go for the session, a subagent's attachment that it never had
/// among them, and leaves another session's; a subagent lets go of its own alone.
#[tokio::test]
async fn the_sessions_own_thread_takes_a_memory_off_the_whole_session_and_a_subagent_off_itself() -> Result<()> {
    let w = world().await?;
    let (lead, sam, tide) = (w.lead().await?, w.sam().await?, w.tide().await?);
    let shared = memory(&w.widgets, &sam, RETRY).await?;
    attach(&w.widgets, &lead, &shared).await?;
    attach(&w.widgets, &tide, &shared).await?;
    let sams = memory(&w.widgets, &sam, "The backoff has a cap").await?;
    ops::retire_principal(&w.widgets, "impl-sam").await?;

    let off = memories::detach(&w.widgets, &lead, &[shared.clone(), sams.clone()], &[], "merged").await?;
    assert_eq!(off.iter().map(|d| d.memory).collect::<Vec<_>>(), [id(&shared), id(&sams)]);
    assert_eq!(BTreeSet::from_iter(off[0].from.clone()), BTreeSet::from([w.lead, w.sam]));
    assert_eq!(off[1].from, [w.sam], "what the finished subagent left");
    assert_eq!(attached_to(&w, &shared).await?, [w.tide]);

    let of_two = memory(&w.widgets, &lead, "The cap is thirty seconds").await?;
    attach(&w.widgets, &sam, &of_two).await?;
    memories::detach(&w.widgets, &sam, std::slice::from_ref(&of_two), &[], "not mine").await?;
    assert_eq!(attached_to(&w, &of_two).await?, [w.lead]);
    let not_sams = refusal(memories::detach(&w.widgets, &sam, &[of_two], &[], "not mine").await);
    assert!(not_sams.contains("not attached to you"), "{not_sams}");
    Ok(())
}

/// An agent of an issuer no source holds is of a session as any other: the principals of its own
/// thread and its subagents, and none of another issuer's session under the same key; and its own
/// thread lets go what a finished subagent left.
#[tokio::test]
async fn an_agent_of_an_issuer_no_source_holds_has_its_session_and_its_own_thread_lets_go_for_it() -> Result<()> {
    let w = world().await?;
    let (own, sub) = ("zed9:s1/main", "zed9:s1/a1");
    let lead = agent(&w.widgets, "lead-reef", AgentRole::Lead, own).await?;
    let left = agent(&w.widgets, "impl-reef", AgentRole::Implementer, sub).await?;
    let (own, sub) = (w.agent(lead, own).await?, w.agent(left, sub).await?);
    for actor in [&own, &sub] {
        assert_eq!(actor.session(), Some(&BTreeSet::from([lead, left])));
    }
    let subs = memory(&w.widgets, &sub, RETRY).await?;
    ops::retire_principal(&w.widgets, "impl-reef").await?;
    let off = memories::detach(&w.widgets, &own, &[subs], &[], "merged").await?;
    assert_eq!(off[0].from, [left]);
    Ok(())
}

#[tokio::test]
async fn a_person_takes_a_memory_off_each_principal_from_names_and_an_agent_that_gives_from_is_refused() -> Result<()> {
    let w = world().await?;
    let (lead, omar) = (w.lead().await?, w.omar().await?);
    let it = memory(&w.widgets, &lead, RETRY).await?;
    attach(&w.widgets, &w.sam().await?, &it).await?;
    attach(&w.widgets, &w.tide().await?, &it).await?;
    let one = std::slice::from_ref(&it);

    let before = w.written().await?;
    let by_agent = refusal(memories::detach(&w.widgets, &lead, one, &[w.tide], "merged").await);
    assert!(by_agent.contains("leave out --from"), "{by_agent}");
    let of_no_one = refusal(memories::detach(&w.widgets, &omar, one, &[], "merged").await);
    assert!(of_no_one.contains("with --from"), "{of_no_one}");
    let not_theirs = refusal(memories::detach(&w.widgets, &omar, one, &[w.lead_in_relay], "merged").await);
    assert!(not_theirs.contains("anyone --from names"), "{not_theirs}");
    assert_eq!(w.written().await?, before);

    let off = memories::detach(&w.widgets, &omar, one, &[w.sam, w.tide, w.lead_in_relay], "merged").await?;
    assert_eq!(BTreeSet::from_iter(off[0].from.clone()), BTreeSet::from([w.sam, w.tide]), "those it was attached to");
    assert_eq!(attached_to(&w, &it).await?, [w.lead]);
    Ok(())
}

#[tokio::test]
async fn a_detached_memory_stays_open_and_says_who_held_it_from_when_to_when_and_why_it_was_let_go() -> Result<()> {
    let w = world().await?;
    let sams = memory(&w.widgets, &w.sam().await?, RETRY).await?;
    related_at(&w.widgets, RelationKind::AttachedTo, id(&sams), w.tide, 10).await?;
    let before = fwd_core::now_ms();
    memories::detach(&w.widgets, &w.tide().await?, std::slice::from_ref(&sams), &[], " merged\n").await?;

    let standing = memories::standing(&w.widgets, &sams).await?;
    assert!(standing.ended.is_none());
    let [gone] = &standing.detached[..] else { panic!("one ended: {standing:?}") };
    assert_eq!((gone.to_id()?, gone.created()?, gone.status()?), (w.tide, 10, RelationStatus::Retracted));
    assert_eq!(
        (gone.closed_by()?.map(|by| by.id()).transpose()?, gone.closed_reason()?),
        (Some(w.tide), Some("merged".into()))
    );
    assert!(gone.closed()?.is_some_and(|at| at >= before));
    Ok(())
}

/// Two memories of widgets and one of relay, one of the first two not attached: nothing is let go in
/// either project. All attached, one reason lets them go, one given twice once. Where relay's cannot
/// be written, as when another project recorded its attachment, the error says which were let go.
#[tokio::test]
async fn one_reason_detaches_several_memories_or_none() -> Result<()> {
    let w = world().await?;
    let lead = w.lead().await?;
    let lead_in_relay = Actor::read(&w.relay, w.lead_in_relay, Holder::Agent(LEAD)).await?;
    let here = memory(&w.widgets, &lead, RETRY).await?;
    let there = memory(&w.relay, &lead_in_relay, "The relay drops a late ack").await?;
    let tides = memory(&w.widgets, &w.tide().await?, "The backoff has a cap").await?;

    let before = w.written().await?;
    let given = [there.clone(), here.clone(), tides.clone()];
    let refused = refusal(memories::detach(&w.widgets, &lead, &given, &[], "merged").await);
    let named = fwd_core::rules::short_id(&id(&tides));
    assert!(refused.contains("nothing was detached") && refused.contains(&named), "{refused}");
    assert_eq!(w.written().await?, before);

    let given = [there.clone(), here.clone(), there.clone()];
    let off = memories::detach(&w.widgets, &lead, &given, &[], "merged").await?;
    assert_eq!(off.iter().map(|d| d.memory).collect::<Vec<_>>(), [id(&there), id(&here)], "each once, as given");
    for gone in [&here, &there] {
        assert_eq!(history(&w, gone).await?.last().expect("an attachment").1, Some("merged".into()));
    }

    attach(&w.widgets, &lead, &here).await?;
    related_at(&w.widgets, RelationKind::AttachedTo, id(&there), w.lead_in_relay, 10).await?;
    let partly = refusal(memories::detach(&w.widgets, &lead, &[here.clone(), there.clone()], &[], "merged").await);
    let (done, not) = (fwd_core::rules::short_id(&id(&here)), fwd_core::rules::short_id(&id(&there)));
    assert!(partly.starts_with(&format!("detached: {done}; not detached")) && partly.contains(&not), "{partly}");
    assert_eq!((attached_to(&w, &here).await?, attached_to(&w, &there).await?), (vec![], vec![w.lead_in_relay]));
    Ok(())
}

/// Of a memory of relay and two of widgets, one of these attached already, each is answered with the
/// attachment that stands, once and in the order given. With one that has ended among them, none is
/// attached in either project.
#[tokio::test]
async fn several_memories_are_attached_at_once_or_none_and_each_is_answered_with_the_attachment_that_stands(
) -> Result<()> {
    let w = world().await?;
    let (sam, tide) = (w.sam().await?, w.tide().await?);
    let lead_in_relay = Actor::read(&w.relay, w.lead_in_relay, Holder::Agent(LEAD)).await?;
    let first = memory(&w.widgets, &sam, RETRY).await?;
    let second = memory(&w.widgets, &sam, "The backoff has a cap").await?;
    let there = memory(&w.relay, &lead_in_relay, "The relay drops a late ack").await?;
    let ended = memory(&w.widgets, &sam, "The cap is thirty seconds").await?;
    end(&w.widgets, &ended, "withdrawn").await?;
    let standing = attach(&w.widgets, &tide, &second).await?;

    let before = w.written().await?;
    let with_ended = [there.clone(), first.clone(), ended];
    let refused = refusal(memories::attach(&w.widgets, &tide, &with_ended).await);
    assert!(refused.contains("was withdrawn"), "{refused}");
    assert_eq!(w.written().await?, before);

    let given = [there.clone(), second.clone(), first.clone(), there.clone()];
    let attached = memories::attach(&w.widgets, &tide, &given).await?;
    let of = attached.iter().map(|r| Ok((r.from_id()?, r.to_id()?))).collect::<Result<Vec<_>>>()?;
    assert_eq!(of, [(id(&there), w.tide), (id(&second), w.tide), (id(&first), w.tide)]);
    assert_eq!(attached[1].id(), standing.id(), "the one that stood");
    assert_eq!((attached[0].project_id()?, attached[2].project_id()?), (w.relay.record(), w.widgets.record()));
    assert_eq!(w.written().await?.0.len(), before.0.len() + 2);
    Ok(())
}

/// Two memories of relay, the second of them attached by a relation that widgets recorded, which a
/// transaction of relay may not change: the first, whose attachment was ended before that was found,
/// is still attached.
#[tokio::test]
async fn several_memories_of_one_project_are_detached_in_one_transaction() -> Result<()> {
    let w = world().await?;
    let lead_in_relay = Actor::read(&w.relay, w.lead_in_relay, Holder::Agent(LEAD)).await?;
    let first = memory(&w.relay, &lead_in_relay, "The relay drops a late ack").await?;
    let second = memory(&w.relay, &lead_in_relay, "The relay closes an idle connection").await?;
    memories::detach(&w.relay, &lead_in_relay, std::slice::from_ref(&second), &[], "merged").await?;
    related_at(&w.widgets, RelationKind::AttachedTo, id(&second), w.lead_in_relay, 10).await?;

    let before = w.written().await?;
    let both = [first.clone(), second.clone()];
    assert!(memories::detach(&w.widgets, &w.lead().await?, &both, &[], "merged").await.is_err());
    assert_eq!(w.written().await?, before, "neither was detached");
    assert_eq!(attached_to(&w, &first).await?, [w.lead_in_relay]);
    Ok(())
}

#[tokio::test]
async fn a_detach_with_a_blank_reason_is_refused() -> Result<()> {
    let w = world().await?;
    let sam = w.sam().await?;
    let it = memory(&w.widgets, &sam, RETRY).await?;
    let refused = refusal(memories::detach(&w.widgets, &sam, std::slice::from_ref(&it), &[], " \n").await);
    assert!(refused.contains("--reason cannot be blank"), "{refused}");
    assert_eq!(attached_to(&w, &it).await?, [w.sam]);
    Ok(())
}

/// One agent, bound to a principal in each project, has what either was given: it is listed once, is
/// not attached again as the other, and is let go off both.
#[tokio::test]
async fn an_agent_with_two_principals_lists_and_detaches_what_either_was_given() -> Result<()> {
    let w = world().await?;
    let lead_in_relay = Actor::read(&w.relay, w.lead_in_relay, Holder::Agent(LEAD)).await?;
    let lead = w.lead().await?;
    let it = memory(&w.relay, &lead_in_relay, "The relay drops a late ack").await?;
    assert_eq!(attached(&w, &lead).await?, [id(&it)]);
    let standing = attach(&w.widgets, &lead, &it).await?;
    assert_eq!(standing.to_id()?, w.lead_in_relay, "attached to the agent already");

    related_at(&w.relay, RelationKind::AttachedTo, id(&it), w.lead, 10).await?;
    assert_eq!(attached(&w, &lead).await?, [id(&it)], "once");
    let off = memories::detach(&w.widgets, &lead, std::slice::from_ref(&it), &[], "merged").await?;
    assert_eq!(BTreeSet::from_iter(off[0].from.clone()), BTreeSet::from([w.lead, w.lead_in_relay]));
    assert_eq!(attached(&w, &lead).await?, []);
    Ok(())
}

#[tokio::test]
async fn a_memory_that_has_ended_is_not_attached() -> Result<()> {
    let w = world().await?;
    let it = memory(&w.widgets, &w.sam().await?, RETRY).await?;
    end(&w.widgets, &it, "withdrawn").await?;
    let refused = refusal(attach(&w.widgets, &w.tide().await?, &it).await);
    assert!(refused.contains("was withdrawn"), "{refused}");
    assert_eq!(attached_to(&w, &it).await?, [w.sam]);
    Ok(())
}

#[tokio::test]
async fn an_attachment_and_a_touch_are_neither_linked_nor_unlinked_by_hand() -> Result<()> {
    let w = world().await?;
    let sam = w.sam().await?;
    let it = memory(&w.widgets, &sam, RETRY).await?;
    let task = CreateTask { title: "Cap the backoff".into(), ..Default::default() };
    let task = ops::create_task(&w.widgets, w.omar, task).await?;
    let words = format!("the cap: [[{}]]", task.to_base64());
    let occasion = Occasion { words: &words, scope: None, at: 10 };
    let touched = memories::touch(&w.widgets, &sam, std::slice::from_ref(&it), occasion).await?;
    let [Touch::Written(touched)] = &touched[..] else { panic!("one touch: {touched:?}") };

    let before = w.written().await?;
    for (kind, said) in [
        (RelationKind::AttachedTo, "`fwd memory attach <memory>`"),
        (RelationKind::TouchedBy, "`fwd memory touch --for <what it bore on> <memory>`"),
    ] {
        let via = serde_json::json!({});
        let linked = refusal(ops::link(&w.widgets, w.tide, kind, id(&it), w.tide, None, false, via).await);
        let unlinked = refusal(ops::unlink(&w.widgets, w.sam, kind, id(&it), w.sam, "done").await);
        assert!(linked.contains(said) && unlinked.contains(said), "{linked}; {unlinked}");
    }
    // Nor the tie from the touch to the task its words name, which stands as long as the touch.
    let mention = RelationKind::Mention;
    let untied = refusal(ops::unlink(&w.widgets, w.sam, mention, touched.id(), task, "done").await);
    assert!(untied.contains("stands as long as the touch does"), "{untied}");
    assert_eq!(w.written().await?, before);
    // The mention of the same task by a message is taken off, as every mention but a touch's is.
    let text = format!("See [[{}]].", task.to_base64());
    let said = MessageContext::default();
    let said = ops::post_message(&w.widgets, w.tide, &text, MessagePriority::Later, said).await?;
    assert_eq!(ops::unlink(&w.widgets, w.tide, mention, said, task, "done").await?, 1);
    Ok(())
}
