use super::*;
use fwd_core::memories::{at_a_start, AtAStart, Attachees};
use fwd_core::working_set::Known;

/// What `holder` is given of its memories as its context starts over.
async fn start_of(w: &World, holder: Holder<'_>) -> Result<AtAStart> {
    at_a_start(&w.widgets, &Attachees::of(&Known::read(&w.widgets).await?, holder)?).await
}

/// The ids of the agent's own, in order, how many its subagents have, and how many its session has.
async fn given(w: &World, holder: Holder<'_>) -> Result<(Vec<EntityId>, Option<usize>, usize)> {
    let start = start_of(w, holder).await?;
    assert!(start.own.unreadable.is_empty(), "{:?}", start.own.unreadable);
    Ok((start.own.listed.iter().map(|a| id(&a.memory)).collect(), start.of_subagents, start.of_session))
}

/// The own thread of a session is given what is attached to any of its principals, of any project and
/// one since retired among them, the last that came to it first; and of what its session's subagents
/// have, those of another session left out, how many there are. Read for as one principal alone, it is
/// given that one's, and what its other principals have is not taken for its subagents'.
#[tokio::test]
async fn an_own_thread_is_given_its_own_memories_and_how_many_its_subagents_have() -> Result<()> {
    let w = world().await?;
    let mut own = Vec::new();
    for (principal, at) in [(w.lead, 10), (w.lead_in_relay, 20)] {
        let it = memory(&w.widgets, &w.tide().await?, &format!("came at {at}")).await?;
        related_at(&w.widgets, RelationKind::AttachedTo, id(&it), principal, at).await?;
        own.insert(0, id(&it));
    }
    for title in ["the first of a subagent's", "the second of a subagent's"] {
        memory(&w.widgets, &w.sam().await?, title).await?;
    }

    assert_eq!(given(&w, Holder::Agent(LEAD)).await?, (own.clone(), Some(2), 4));
    assert_eq!(given(&w, Holder::Principal(w.lead)).await?, (vec![own[1]], Some(2), 4));
    ops::retire_principal(&w.relay, "lead-ines").await?;
    assert_eq!(given(&w, Holder::Agent(LEAD)).await?, (own, Some(2), 4), "one of its principals retired");
    Ok(())
}

/// The own thread of a session of an issuer no source holds is told of its own subagents' memories, and
/// of none of another issuer's session under the same key; and what a principal bound to it by the other
/// spelling of an own thread, the session's key, has is not taken for a subagent's.
#[tokio::test]
async fn an_own_thread_of_any_issuer_is_one_agent_by_either_spelling_when_its_subagents_are_counted() -> Result<()> {
    let w = world().await?;
    let (own, by_key, sub) = ("zed9:s1/main", "zed9:s1/s1", "zed9:s1/a1");
    let lead = agent(&w.widgets, "lead-reef", AgentRole::Lead, own).await?;
    let lead_by_key = agent(&w.relay, "lead-reef", AgentRole::Lead, by_key).await?;
    let subagent = agent(&w.widgets, "impl-reef", AgentRole::Implementer, sub).await?;
    let its = memory(&w.widgets, &w.agent(lead, own).await?, RETRY).await?;
    memory(&w.widgets, &w.agent(subagent, sub).await?, "The backoff has a cap").await?;
    let came_by_key = memory(&w.widgets, &w.tide().await?, "The cap is thirty seconds").await?;
    related_at(&w.widgets, RelationKind::AttachedTo, id(&came_by_key), lead_by_key, 10).await?;
    memory(&w.widgets, &w.sam().await?, "Another issuer's session has this").await?;

    assert_eq!(given(&w, Holder::Agent(own)).await?, (vec![id(&its)], Some(1), 3));
    Ok(())
}

/// A memory attached to the own thread and to a subagent of it is the own thread's, and is one of the
/// session's once.
#[tokio::test]
async fn a_memory_an_own_thread_shares_with_a_subagent_is_its_own_and_counted_once() -> Result<()> {
    let w = world().await?;
    let shared = memory(&w.widgets, &w.sam().await?, RETRY).await?;
    memories::attach(&w.widgets, &w.lead().await?, &shared).await?;
    memory(&w.widgets, &w.sam().await?, "The backoff has a cap").await?;

    assert_eq!(given(&w, Holder::Agent(LEAD)).await?, (vec![id(&shared)], Some(1), 2));
    Ok(())
}

/// A subagent is given its own and no count of others; how many its whole session has is read where it
/// has one that it can let go.
#[tokio::test]
async fn a_subagent_is_given_its_own_and_told_of_no_others() -> Result<()> {
    let w = world().await?;
    memory(&w.widgets, &w.lead().await?, RETRY).await?;
    assert_eq!(given(&w, Holder::Agent(SAM)).await?, (vec![], None, 0));

    let its = memory(&w.widgets, &w.sam().await?, "The backoff has a cap").await?;
    assert_eq!(given(&w, Holder::Agent(SAM)).await?, (vec![id(&its)], None, 2));
    Ok(())
}

/// Of the memories that cannot be read, those attached to the agent itself are given as such, and one of
/// a subagent's is neither given as one nor counted; and one of the agent's own whose attachment to it
/// does not read is not counted as a subagent's that has it too.
#[tokio::test]
async fn a_memory_of_its_own_that_cannot_be_read_is_said_and_one_of_a_subagents_is_not_taken_for_its_own() -> Result<()>
{
    let w = world().await?;
    let (lead, sam) = (w.lead().await?, w.sam().await?);
    let its = memory(&w.widgets, &lead, RETRY).await?;
    end(&w.widgets, &its, "paused").await?;
    let a_subagents = memory(&w.widgets, &sam, "The backoff has a cap").await?;
    end(&w.widgets, &a_subagents, "paused").await?;
    let shared = memory(&w.widgets, &sam, "The cap is thirty seconds").await?;
    let attached_to = RelationKind::AttachedTo.to_string();
    relation_of_a_word::make_relation(&w.widgets, w.lead, Some(&attached_to), (id(&shared), w.lead), None).await?;

    let start = start_of(&w, Holder::Agent(LEAD)).await?;
    assert!(start.own.listed.is_empty());
    let unreadable: BTreeSet<EntityId> = start.own.unreadable.keys().copied().collect();
    assert_eq!(unreadable, BTreeSet::from([id(&its), id(&shared)]));
    assert_eq!((start.of_subagents, start.of_session), (Some(0), 0));
    Ok(())
}
