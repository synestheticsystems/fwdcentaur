use super::*;
use ankurah::signals::Subscribe;
use std::sync::{Arc, Mutex};
use tokio::runtime::Handle;
use tokio::task::block_in_place;

/// Every value of a memory is there from its making, with one attachment, to its writer. A listener on
/// the project's records, which is called as the commit that brings the memory ends and before
/// whatever would follow it, finds the attachment in the store: one transaction made both. It passes over
/// the query's initial rows, which no commit brings and which it can be given though it subscribes once
/// the query is initialized.
#[tokio::test(flavor = "multi_thread")]
async fn a_memory_is_made_with_its_attachment_to_whoever_wrote_it_down_or_not_at_all() -> Result<()> {
    let w = world().await?;
    let placed = w.widgets.query_all::<PlacementView>()?;
    placed.wait_initialized().await?;
    let attachments_when_heard = Arc::new(Mutex::new(Vec::new()));
    let (heard, graph, store) = (attachments_when_heard.clone(), w.widgets.clone(), Handle::current());
    let _listening = placed.subscribe(move |changes: ChangeSet<PlacementView>| {
        if !from_a_commit(&changes) {
            return;
        }
        let read = block_in_place(|| store.block_on(graph.all::<RelationView>()));
        heard.lock().expect("not poisoned").push(read.map(|relations| relations.len()).ok());
    });

    let new = NewMemory { title: "  Reads \n retry  ", why: " seen twice ", description: "in\nthe reconnect test" };
    let made = memories::create(&w.widgets, &w.sam().await?, new).await?.memory;
    let (placement, (_, title, why, description, created)) = &made;
    assert_eq!(title.title()?, "Reads retry", "on one line");
    assert_eq!((why.reason()?.as_str(), description.description()?.as_str()), ("seen twice", "in\nthe reconnect test"));
    assert_eq!((placement.project_id()?, created.by()?.id()?), (w.widgets.record(), w.sam));
    let [attachment] = &w.widgets.relations_from(id(&made), None).await?[..] else { panic!("one relation") };
    assert_eq!((attachment.kind()?, attachment.to_id()?), (RelationKind::AttachedTo, w.sam));
    assert_eq!((attachment.status()?, attachment.project_id()?), (RelationStatus::Accepted, w.widgets.record()));
    assert_eq!(*attachments_when_heard.lock().expect("not poisoned"), [Some(1)], "heard of once, attached");
    Ok(())
}

#[tokio::test]
async fn a_memory_with_no_why_or_a_title_that_is_blank_too_long_or_holds_a_reference_is_refused_and_nothing_is_written(
) -> Result<()> {
    let w = world().await?;
    let sam = w.sam().await?;
    let before = w.written().await?;
    let long = "x".repeat(memories::TITLE_LIMIT + 1);
    for (title, why, said) in [
        (RETRY, " \n", "--why cannot be blank"),
        (" \n ", RETRY_WHY, "cannot be blank"),
        (
            long.as_str(),
            RETRY_WHY,
            "at most 200 characters, and this one has 201: give what it cannot carry with --description",
        ),
        ("Reads retry, as [[D12]] has it", RETRY_WHY, "put `[[D12]]` in --description"),
    ] {
        let refused = refusal(memories::create(&w.widgets, &sam, NewMemory { title, why, description: "" }).await);
        assert!(refused.contains(said), "{refused}");
    }
    assert_eq!(w.written().await?, before);

    // The spaces a title loses count for nothing, and an at-sign stays as it is.
    let longest = format!("{}  @{}", "x".repeat(100), "y".repeat(98));
    let kept = memory(&w.widgets, &sam, &longest).await?;
    assert_eq!(kept.1 .1.title()?.chars().count(), memories::TITLE_LIMIT);
    Ok(())
}

/// The engine stores no value for an empty text, so a read that took one by its value would lose it.
#[tokio::test]
async fn a_memory_with_no_description_is_listed_shown_and_held_as_one_with_a_description_is() -> Result<()> {
    let w = world().await?;
    let sam = w.sam().await?;
    let bare = memory(&w.widgets, &sam, RETRY).await?;
    let new = NewMemory { title: "The backoff has a cap", why: RETRY_WHY, description: "thirty seconds" };
    let described = memories::create(&w.widgets, &sam, new).await?.memory;
    let both = BTreeSet::from([id(&bare), id(&described)]);
    assert_eq!(attached(&w, &sam).await?.into_iter().collect::<BTreeSet<_>>(), both);
    let project = memories::of_project(&w.widgets).await?;
    assert_eq!(project.listed.iter().map(|(m, _)| id(m)).collect::<BTreeSet<_>>(), both);
    for (memory, description) in [(&bare, ""), (&described, "thirty seconds")] {
        assert_eq!(attached_to(&w, memory).await?, [w.sam]);
        let (_, (.., read, _)): PlacedMemory = w.widgets.get(id(memory)).await?;
        assert_eq!(ops::text(read.description())?, description);
    }
    Ok(())
}

#[tokio::test]
async fn an_agent_writes_and_attaches_a_memory_and_a_person_does_neither() -> Result<()> {
    let w = world().await?;
    let sams = memory(&w.widgets, &w.sam().await?, RETRY).await?;
    attach(&w.widgets, &w.tide().await?, &sams).await?;
    assert_eq!(attached_to(&w, &sams).await?.into_iter().collect::<BTreeSet<_>>(), BTreeSet::from([w.sam, w.tide]));

    let before = w.written().await?;
    let omar = w.omar().await?;
    let written = refusal(memory(&w.widgets, &omar, "The backoff has a cap").await);
    assert!(written.contains("attached to the session of the agent that writes it down"), "{written}");
    let attached = refusal(attach(&w.widgets, &omar, &sams).await);
    assert!(attached.contains("attached to an agent's session"), "{attached}");
    assert_eq!(w.written().await?, before);
    Ok(())
}

/// A command run twice makes one memory, and so do two agents of one project that learned the same: the
/// second is named the first's, whomever it is attached to, or was, and is offered to attach it where it is
/// not attached to that agent, by any of its principals, already. What another project
/// holds, and one that has ended, stand in no one's way.
#[tokio::test]
async fn a_memory_that_says_what_one_of_the_project_says_is_refused_naming_that_one_whoever_has_it() -> Result<()> {
    let w = world().await?;
    let (lead, sam, tide) = (w.lead().await?, w.sam().await?, w.tide().await?);
    let first = memory(&w.widgets, &sam, RETRY).await?;
    let again = RETRY.to_uppercase().replace(' ', "  ");
    let named = fwd_core::rules::short_id(&id(&first));
    let before = w.written().await?;
    let offered = format!("refused: the memory {named} of this project says the same; `fwd memory show {named}` shows it, and `fwd memory attach {named}` attaches it to you");
    let attached = format!(
        "refused: the memory {named} says the same and is attached to you already; `fwd memory show {named}` shows it"
    );
    for (actor, said) in [(&sam, &attached), (&lead, &offered), (&tide, &offered)] {
        assert_eq!(refusal(memory(&w.widgets, actor, &again).await), *said);
    }
    assert_eq!(w.written().await?, before);
    let lead_in_relay = Actor::read(&w.relay, w.lead_in_relay, Holder::Agent(LEAD)).await?;
    attach(&w.relay, &lead_in_relay, &first).await?;
    assert_eq!(refusal(memory(&w.widgets, &lead, RETRY).await), attached, "attached to it as its other principal");
    memories::detach(&w.widgets, &lead, std::slice::from_ref(&first), &[], "said better now").await?;
    for actor in [&sam, &lead, &tide] {
        assert_eq!(refusal(memory(&w.widgets, actor, RETRY).await), offered, "attached to no one");
    }

    memory(&w.relay, &lead_in_relay, RETRY).await?;
    end(&w.widgets, &first, "withdrawn").await?;
    memory(&w.widgets, &lead, RETRY).await?;
    Ok(())
}

#[test]
fn the_threshold_of_memories_is_twelve() {
    assert_eq!(memories::ATTACHED_TO_SESSION_THRESHOLD, 12);
}

/// A new memory comes with how many its writer's session has with it, whichever of the session's agents
/// has each; and with no count for a writer that is of no session.
#[tokio::test]
async fn a_new_memory_comes_with_how_many_its_writers_session_has() -> Result<()> {
    let w = world().await?;
    let bot = ops::add_principal(&w.widgets, "docs-bot", Some(AgentRole::Implementer), None, None, None, None).await?;
    let bot = Actor::read(&w.widgets, bot, Holder::Principal(bot)).await?;
    let writers = [(w.sam().await?, Some(1)), (w.lead().await?, Some(2)), (w.tide().await?, Some(1)), (bot, None)];
    for (n, (writer, of_session)) in writers.iter().enumerate() {
        let new = NewMemory { title: &format!("Lesson {n}"), why: RETRY_WHY, description: "" };
        assert_eq!(memories::create(&w.widgets, writer, new).await?.of_session, *of_session, "the writer {n}");
    }
    Ok(())
}
