use super::*;
use fwd_core::memories::Attachees;
use fwd_core::messages::MessageParts;

/// The titles and whom each is attached to, of `principals`, in the order listed.
async fn listed(w: &World, principals: &BTreeSet<EntityId>) -> Result<Vec<(String, Vec<EntityId>)>> {
    let read = memories::attached_to_any(&w.widgets, principals).await?;
    assert!(read.unreadable.is_empty(), "{:?}", read.unreadable);
    let whom = |a: &Attached| a.to.iter().map(|r| Ok(r.to_id()?)).collect::<Result<Vec<_>>>();
    read.listed.iter().map(|a| Ok((a.memory.1 .1.title()?, whom(a)?))).collect()
}

/// A memory another session's agent wrote down in widgets, titled `title`, attached to `to`, each at
/// its time.
async fn attached_at(w: &World, title: &str, to: &[(EntityId, i64)]) -> Result<PlacedMemory> {
    let tide = w.tide().await?;
    let it = memory(&w.widgets, &tide, title).await?;
    memories::detach(&w.widgets, &tide, std::slice::from_ref(&it), &[], "the lead's").await?;
    for (principal, at) in to {
        related_at(&w.widgets, RelationKind::AttachedTo, id(&it), *principal, *at).await?;
    }
    Ok(it)
}

/// The newest to come to the session first, by the first of the attachments that stand, whoever of
/// the session it came to and whenever it was written down; of two that came at once, by id.
#[tokio::test]
async fn a_list_goes_by_when_each_memory_came() -> Result<()> {
    let w = world().await?;
    let first = attached_at(&w, "first", &[(w.lead, 10)]).await?;
    attached_at(&w, "last", &[(w.sam, 30)]).await?;
    let mut at_once = [
        (id(&attached_at(&w, "at once", &[(w.lead, 20)]).await?), "at once"),
        (id(&attached_at(&w, "at once too", &[(w.lead, 20)]).await?), "at once too"),
    ];
    at_once.sort();
    // Attached to a second principal of the session later, it does not come again.
    related_at(&w.widgets, RelationKind::AttachedTo, id(&first), w.sam, 40).await?;

    let lead = w.lead().await?;
    let session = lead.session().expect("the lead's session");
    let titles = |rows: Vec<(String, Vec<EntityId>)>| rows.into_iter().map(|(title, _)| title).collect::<Vec<_>>();
    assert_eq!(titles(listed(&w, session).await?), ["last", at_once[0].1, at_once[1].1, "first"]);
    // The first attachment gone, the one that stands says when it came.
    memories::detach(&w.widgets, &w.omar().await?, &[first], &[w.lead], "merged").await?;
    assert_eq!(titles(listed(&w, session).await?), ["first", "last", at_once[0].1, at_once[1].1]);
    Ok(())
}

/// A project's memories, the last written down first, each with where it stands.
#[tokio::test]
async fn a_projects_memories_come_the_last_written_down_first_each_with_where_it_stands() -> Result<()> {
    let w = world().await?;
    let made = [("first", 10), ("last", 30), ("between", 20)];
    for (title, at) in made {
        let it = memory(&w.widgets, &w.sam().await?, title).await?;
        let trx = w.widgets.begin();
        let created = trx.edit_part::<ankurah_commons::records::Created>(&it.0).await?;
        created.created()?.set(&Timestamp::from_unix_millis(at))?;
        drop(created);
        trx.commit().await?;
        if title == "between" {
            memories::detach(&w.widgets, &w.sam().await?, &[it], &[], "merged").await?;
        }
    }
    let theirs = Actor::read(&w.relay, w.lead_in_relay, Holder::Agent(LEAD)).await?;
    memory(&w.relay, &theirs, "relay's").await?;

    let read = memories::of_project(&w.widgets).await?;
    let rows: Vec<(String, usize, usize)> = read
        .listed
        .iter()
        .map(|((_, (_, title, ..)), s)| Ok((title.title()?, s.attached.len(), s.detached.len())))
        .collect::<Result<_>>()?;
    assert_eq!(rows, [("last".into(), 1, 0), ("between".into(), 0, 1), ("first".into(), 1, 0)]);
    Ok(())
}

/// What the lead, its principal in relay and its subagents have attached, one that has retired among
/// them: each once, with everyone of the session it is attached to; and nothing of another session's.
#[tokio::test]
async fn a_sessions_memories_are_those_of_its_own_thread_and_its_subagents_the_retired_among_them_each_once(
) -> Result<()> {
    let w = world().await?;
    attached_at(&w, "both", &[(w.sam, 40), (w.lead, 50), (w.tide, 5)]).await?;
    attached_at(&w, "the subagent's", &[(w.sam, 30)]).await?;
    attached_at(&w, "from relay", &[(w.lead_in_relay, 20)]).await?;
    attached_at(&w, "another session's", &[(w.tide, 60)]).await?;
    ops::retire_principal(&w.widgets, "impl-sam").await?;

    for actor in [w.lead().await?, w.sam().await?] {
        let session = actor.session().expect("a session").clone();
        assert_eq!(session, BTreeSet::from([w.lead, w.lead_in_relay, w.sam]));
        let expected = [
            ("both".to_string(), vec![w.sam, w.lead]),
            ("the subagent's".to_string(), vec![w.sam]),
            ("from relay".to_string(), vec![w.lead_in_relay]),
        ];
        assert_eq!(listed(&w, &session).await?, expected);
    }
    assert_eq!(w.omar().await?.session(), None, "a person's command is of no session");
    Ok(())
}

/// An agent that has written nothing yet, in any project, has no principal a memory could be attached to, so
/// it has none of its own. Its session is known all the same, and has what the session's other agents have:
/// the lead's for another subagent of its session, and none for an agent alone in its own. No list is refused.
#[tokio::test]
async fn an_agent_no_principal_is_bound_to_has_no_memories_and_is_refused_no_list() -> Result<()> {
    let w = world().await?;
    attached_at(&w, "the lead's", &[(w.lead, 10)]).await?;
    let leads = vec![("the lead's".to_string(), vec![w.lead])];
    let of_s1 = BTreeSet::from([w.lead, w.lead_in_relay, w.sam]);
    for (agent, its_session, held) in [("claude-code:s1/a9", of_s1, leads), ("codex:s9/s9", BTreeSet::new(), vec![])] {
        let whose = Attachees::read(&w.widgets, Holder::Agent(agent)).await?;
        let session = whose.session().expect("the agent's session");
        assert_eq!((whose.principals(), session), (&BTreeSet::new(), &its_session), "{agent}");
        assert_eq!(listed(&w, whose.principals()).await?, [], "{agent}'s own");
        assert_eq!(listed(&w, session).await?, held, "its session's, as {agent} reads them");
    }
    Ok(())
}

/// A principal a command names, carrying no agent, is itself alone, and is known by the agent it is
/// bound to for its session.
#[tokio::test]
async fn a_command_that_carries_no_agent_is_the_one_principal_it_acts_as() -> Result<()> {
    let w = world().await?;
    let named = Actor::read(&w.widgets, w.lead, Holder::Principal(w.lead)).await?;
    assert_eq!(named.principals(), &BTreeSet::from([w.lead]));
    assert_eq!(named.session(), w.lead().await?.session());
    let unbound = ops::ensure_principal(&w.widgets, "impl-reef", "impl-reef", PrincipalKind::Agent, None).await?;
    let alone = Actor::read(&w.widgets, unbound, Holder::Principal(unbound)).await?;
    assert_eq!((alone.principals().len(), alone.session()), (1, None));
    let own = memory(&w.widgets, &alone, RETRY).await?;
    memories::detach(&w.widgets, &alone, &[own], &[], "merged").await?;
    Ok(())
}

#[tokio::test]
async fn a_memory_of_another_project_is_held_where_it_lives_and_read_back_with_its_project() -> Result<()> {
    let w = world().await?;
    let in_relay = Actor::read(&w.relay, w.lead_in_relay, Holder::Agent(LEAD)).await?;
    let theirs = memory(&w.relay, &in_relay, "The relay drops a late ack").await?;
    let sam = w.sam().await?;
    let made = attach(&w.widgets, &sam, &theirs).await?;
    assert_eq!(made.project_id()?, w.relay.record(), "with the memory, in relay");
    match &memories::attached_to_any(&w.widgets, sam.principals()).await?.listed[..] {
        [Attached { memory, project: Whose::Other(p), .. }] => {
            assert_eq!((id(memory), p.name.as_str()), (id(&theirs), "relay"))
        }
        other => panic!("relay's memory, read from widgets: {other:?}"),
    }
    assert!(memories::of_project(&w.widgets).await?.listed.is_empty(), "not one of widgets'");
    memories::detach(&w.widgets, &sam, &[theirs], &[], "merged").await?;
    assert_eq!(attached(&w, &sam).await?, []);
    Ok(())
}

/// Named in a message by the start of its id, from another project than its own, a memory is stored by
/// its whole id and joined to the message by a mention, with the message's author.
#[tokio::test]
async fn a_message_that_names_a_memory_is_joined_to_it_by_a_mention() -> Result<()> {
    let w = world().await?;
    let it = memory(&w.widgets, &w.sam().await?, RETRY).await?;
    let start = fwd_core::rules::short_id(&id(&it));
    let text = format!("Mind [[{start}]] before you send it again.");
    let context = MessageContext::default();
    let message = ops::post_message(&w.relay, w.lead_in_relay, &text, MessagePriority::Later, context).await?;
    let [mention] = &w.widgets.relations_to(id(&it), Some(RelationKind::Mention)).await?[..] else {
        panic!("one mention")
    };
    assert_eq!((mention.from_id()?, mention.created_by()?.id()?), (message, w.lead_in_relay));
    let (_, (said, ..)): (PlacementView, MessageParts) = w.relay.get(message).await?;
    let content = said.content()?;
    assert_eq!(content, format!("Mind [[{}]] before you send it again.", id(&it).to_base64()));
    let read = ops::render_references(&w.relay, &content).await?;
    assert_eq!(read, format!("Mind [{RETRY} in widgets] before you send it again."));
    Ok(())
}
