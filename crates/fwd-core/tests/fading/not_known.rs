use super::records::*;
use super::*;
use ankurah::property::value::LWWMut;
use ankurah::{Property, Value};
use ankurah_commons::property::Timestamp;
use ankurah_commons::records::{Closed, Edited, Title};
use fwd_core::intentions::Outcome;

/// A conversation's record as a writer that left a field out stores one, by a component of the name fwd's is
/// read by.
mod sparse {
    use ankurah::{Component, Ref};
    use fwd_core::model::Project;
    use serde::{Deserialize, Serialize};

    /// A record that names no conversation.
    #[derive(Component, Debug, Clone, Serialize, Deserialize)]
    #[component(no_ffi)]
    pub struct SessionConversation {
        pub project: Ref<Project>,
        pub session: String,
    }
}

/// Stores in `property` a value of another type than it has, as no writer of fwd's leaves one.
fn mistype<T: Property>(property: LWWMut<T>) {
    property.backend.set(property.property, Some(Value::Bool(true)));
}

const LATER: i64 = at(FRIDAY, 3, 0);

/// Which value of a message does not read.
#[derive(Debug, Clone, Copy)]
enum Of {
    Time,
    Writer,
    Context,
}

/// A message by `by` of which `value` does not read.
async fn says_unread(team: &Team, by: EntityId, saying: Saying, value: Of) -> Result<EntityId> {
    let trx = team.graph.begin();
    let (placement, _, made, routing) = trx.create(&team.message(by, LATER, saying)).await?;
    match value {
        Of::Time => mistype(made.created()?),
        Of::Writer => mistype(made.by()?),
        Of::Context => mistype(routing.context()?),
    }
    let id = placement.id();
    trx.commit().await?;
    Ok(id)
}

/// How many things of each kind `s1` holds that have faded so far.
async fn counted(team: &Team) -> Result<BTreeMap<(HeldKind, Fading), usize>> {
    Ok(last_uses::counts(&team.held(&team.s1).await?.into_values().collect::<Vec<_>>()))
}

/// Which of the things `s1` holds are not known to have faded.
async fn not_known_of(team: &Team) -> Result<BTreeSet<EntityId>> {
    let held = team.held(&team.s1).await?;
    Ok(held.into_values().filter(|thing| thing.fading() == Fading::NotKnown).map(|thing| thing.id).collect())
}

/// A thing one of whose uses may have been made by the session and does not say by whom or when is not known
/// to have faded, and is counted so, beside another of its kind that is known. An act of another session's
/// that does not say when it was is none of this one's. Where the session's hours do not read, nothing it
/// holds is known.
#[tokio::test]
async fn a_thing_whose_uses_or_hours_cannot_be_read_is_not_known_and_is_counted() -> Result<()> {
    let one_of_two = |kind| BTreeMap::from([((kind, Fading::Stands), 1), ((kind, Fading::NotKnown), 1)]);
    for (theirs, value) in [(false, Of::Time), (false, Of::Writer), (true, Of::Writer), (true, Of::Time)] {
        let team = team().await?;
        let by = if theirs { team.other } else { team.lead };
        let (question, task) =
            (team.says(team.lead, FRIDAY, ASKING).await?, team.task(team.lead, TaskStatus::InReview, FRIDAY).await?);
        team.says(team.lead, FRIDAY, ASKING).await?;
        team.task(team.lead, TaskStatus::InReview, FRIDAY).await?;
        let answering = Saying { answers: Some(question), ..Default::default() };
        says_unread(&team, by, answering, value).await?;
        says_unread(&team, by, Saying { on_task: Some(task), ..Default::default() }, value).await?;
        let expected = match (theirs, value) {
            (true, Of::Time) => {
                [HeldKind::Question, HeldKind::ActiveTask].map(|kind| ((kind, Fading::Stands), 2)).into()
            }
            _ => one_of_two(HeldKind::Question).into_iter().chain(one_of_two(HeldKind::ActiveTask)).collect(),
        };
        assert_eq!(counted(&team).await?, expected, "theirs: {theirs}, {value:?}");
        let not_known = if expected.len() == 2 { BTreeSet::new() } else { BTreeSet::from([question, task]) };
        assert_eq!(not_known_of(&team).await?, not_known, "theirs: {theirs}, {value:?}");
    }

    let team = team().await?;
    team.says(team.lead, FRIDAY, ASKING).await?;
    team.memory(&[team.lead], FRIDAY).await?;
    team.works(&team.s1, 0..=30).await?;
    let (question, memory) = ((HeldKind::Question, Fading::Fades), (HeldKind::Memory, Fading::Forgotten));
    assert_eq!(counted(&team).await?, [(question, 1), (memory, 1)].into());
    let trx = team.node.begin();
    let record = sparse::SessionConversation { project: team.graph.project(), session: team.s1.key().into() };
    trx.create(&record).await?;
    trx.commit().await?;
    let of_none = [HeldKind::Question, HeldKind::Memory].map(|kind| ((kind, Fading::NotKnown), 1));
    assert_eq!(counted(&team).await?, of_none.into(), "its hours do not read");
    Ok(())
}

/// A question, a task and a memory that do not read themselves are counted, each by its id and with no title.
#[tokio::test]
async fn what_is_held_and_cannot_be_read_is_counted() -> Result<()> {
    let team = team().await?;
    let question = says_unread(&team, team.lead, ASKING, Of::Time).await?;
    let (task, memory) =
        (team.task(team.lead, TaskStatus::InReview, FRIDAY).await?, team.memory(&[team.lead], FRIDAY).await?);
    let placement: PlacementView = team.graph.get(memory).await?;
    let task_view: TaskView = team.graph.get(task).await?;
    let trx = team.graph.begin();
    mistype(trx.edit_part::<Title>(&placement).await?.title()?);
    mistype(trx.edit(&task_view)?.updated()?);
    trx.commit().await?;
    team.works(&team.s1, 0..=30).await?;
    let not_read = |id, kind| (id, HeldThing { id, kind, title: None, uses: None, age: None });
    let expected = [(question, HeldKind::Question), (task, HeldKind::ActiveTask), (memory, HeldKind::Memory)]
        .map(|(id, kind)| not_read(id, kind));
    assert_eq!(team.held(&team.s1).await?, expected.into());
    Ok(())
}

/// A relation that does not read leaves the thing it is to not known: a step, added or checked, a mention,
/// and an attachment, when it was made or last touched, whose memory is then named by nothing.
#[tokio::test]
async fn a_thing_whose_relation_cannot_be_read_is_not_known() -> Result<()> {
    for value in [
        "a step's making",
        "a step's check",
        "a mention's time",
        "a mention's status",
        "an attachment's time",
        "an attachment's last touch",
    ] {
        let team = team().await?;
        let task = team.task(team.lead, TaskStatus::InProgress, FRIDAY).await?;
        let memory = team.memory(&[team.sub], FRIDAY).await?;
        let (kind, ends) = match value {
            "a step's making" | "a step's check" => (RelationKind::StepOf, (team.person, task)),
            "an attachment's time" | "an attachment's last touch" => (RelationKind::AttachedTo, (memory, team.lead)),
            _ => (RelationKind::Mention, (team.says(team.lead, FRIDAY, Saying::default()).await?, task)),
        };
        let trx = team.graph.begin();
        let checked = Relation { closed_by: Some(Ref::new(team.lead)), ..team.relation(kind, ends, team.lead, LATER) };
        let relation = trx.create(&checked).await?;
        match value {
            "a step's check" => mistype(relation.closed()?),
            "a mention's status" => mistype(relation.status()?),
            "an attachment's last touch" => mistype(relation.last_used()?),
            _ => mistype(relation.created()?),
        }
        trx.commit().await?;
        let (task_reads, memory_reads) = (kind == RelationKind::AttachedTo, kind != RelationKind::AttachedTo);
        let held = team.held(&team.s1).await?;
        for (id, reads) in [(task, task_reads), (memory, memory_reads)] {
            let expected = if reads { Fading::Stands } else { Fading::NotKnown };
            assert_eq!(held[&id].fading(), expected, "{value}");
            assert_eq!(held[&id].uses.is_some(), reads, "{value}");
        }
        assert_eq!(held[&memory].title.is_some(), memory_reads);
    }
    Ok(())
}

/// An intention is not known where its title, its rewording, its ending or a comment of the session's on it
/// does not read, or where the node does not hold it, and another that the session holds is known. It is given
/// with its title wherever that reads, also where its withdrawal does not say when it was, by whom, or that it
/// is one.
#[tokio::test]
async fn an_intention_that_cannot_be_read_is_not_known() -> Result<()> {
    for value in [
        "its title",
        "its rewording",
        "when it was withdrawn",
        "who withdrew it",
        "how it ended",
        "a comment",
        "the intention",
    ] {
        let team = team().await?;
        let (intention, missing) = (team.intention(team.lead, FRIDAY).await?, EntityId::from_bytes([9; 32]));
        team.intention(team.lead, FRIDAY).await?;
        let placement: PlacementView = team.graph.get(intention).await?;
        let trx = team.graph.begin();
        match value {
            "its title" => mistype(trx.edit_part::<Title>(&placement).await?.title()?),
            "its rewording" => {
                let at = Timestamp::from_unix_millis(LATER);
                let edited = Edited { edited: at, by: Some(Ref::new(team.lead)) };
                mistype(trx.edit(&placement)?.add_components(edited).await?.edited()?);
            }
            "when it was withdrawn" | "who withdrew it" | "how it ended" => {
                let (at, by) = (Timestamp::from_unix_millis(LATER), Ref::new(team.lead));
                let outcome = Some(Outcome::Withdrawn.to_string());
                let withdrawn = Closed { closed: Some(at), by: Some(by), outcome, reason: None };
                let withdrawn = trx.edit(&placement)?.add_components(withdrawn).await?;
                match value {
                    "when it was withdrawn" => mistype(withdrawn.closed()?),
                    "who withdrew it" => mistype(withdrawn.by()?),
                    _ => mistype(withdrawn.outcome()?),
                }
            }
            "a comment" => {
                let comment = says_unread(&team, team.lead, Saying::default(), Of::Context).await?;
                team.relates(RelationKind::Concerns, (comment, intention), team.lead, LATER).await?;
            }
            _ => {
                team.relates(RelationKind::AssignedTo, (missing, team.lead), team.lead, LATER).await?;
            }
        }
        trx.commit().await?;
        let (stand, not_known) = if value == "the intention" { (2, missing) } else { (1, intention) };
        let expected = [(Fading::Stands, stand), (Fading::NotKnown, 1)];
        let expected = expected.map(|(fading, count)| ((HeldKind::Intention, fading), count)).into();
        assert_eq!(counted(&team).await?, expected, "{value}");
        assert_eq!(not_known_of(&team).await?, [not_known].into(), "{value}");
        let title = (!["its title", "the intention"].contains(&value)).then_some("Readers keep their place");
        assert_eq!(team.held(&team.s1).await?[&not_known].title.as_deref(), title, "{value}");
    }
    Ok(())
}

/// An intention is not known where what ties a comment of the session's or a person's to it does not say whether
/// it stands, or which comment it is of. The other intention and the question that the session holds are known
/// all the same, each with its last use; and so is the one that another session's agent commented on so.
#[tokio::test]
async fn an_intention_is_not_known_where_what_ties_a_comment_to_it_does_not_read() -> Result<()> {
    for (value, theirs) in [("its status", false), ("its comment", false), ("its status", true), ("its comment", true)]
    {
        let team = team().await?;
        let (intention, other) = (team.intention(team.lead, FRIDAY).await?, team.intention(team.lead, FRIDAY).await?);
        let question = team.says(team.lead, FRIDAY, ASKING).await?;
        team.responds(team.person, LATER, other).await?;
        let by = if theirs { team.other } else { team.sub };
        let comment = team.says(by, LATER, Saying::default()).await?;
        let trx = team.graph.begin();
        let concerns = team.relation(RelationKind::Concerns, (comment, intention), by, LATER);
        let concerns = trx.create(&concerns).await?;
        match value {
            "its status" => mistype(concerns.status()?),
            _ => mistype(concerns.from_id()?),
        }
        trx.commit().await?;
        let uses = |work| Some(LastUses { work, touch: None, mention: None });
        let expected = [(intention, uses(FRIDAY).filter(|_| theirs)), (other, uses(LATER)), (question, uses(FRIDAY))];
        let held = team.held(&team.s1).await?;
        assert_eq!(held.values().map(|thing| (thing.id, thing.uses)).collect::<BTreeMap<_, _>>(), expected.into());
        let fading = if theirs { Fading::Stands } else { Fading::NotKnown };
        assert_eq!(held[&intention].fading(), fading, "{value}, theirs: {theirs}");
    }
    Ok(())
}

/// Of a text that names three things and a message that does not say whether it asks anything, it is not known
/// whether it is an inventory, so neither is how far the three have faded; one that names four and such a
/// message is an inventory whatever that message is.
#[tokio::test]
async fn a_thing_is_not_known_where_its_mention_may_be_in_an_inventory() -> Result<()> {
    for (named, known) in [(2, true), (3, false), (4, true)] {
        let team = team().await?;
        let mut ids = Vec::new();
        for _ in 0..named {
            ids.push(team.says(team.lead, FRIDAY, ASKING).await?);
        }
        ids.push(says_unread(&team, team.other, ASKING, Of::Context).await?);
        team.names(team.lead, LATER, &ids).await?;
        let held = team.held(&team.s1).await?;
        for id in &ids[..named] {
            let mention = held[id].uses.map(|uses| uses.mention);
            let expected = known.then_some((named == 2).then_some(LATER));
            assert_eq!(mention, expected, "beside {named}");
        }
    }
    Ok(())
}

/// A mention that does not say what it names may make its text an inventory, so whether the text is a mention of
/// the three things it names besides is not known; of two it is one whatever the other is, and of four it is
/// none. What another text names is known all the same.
#[tokio::test]
async fn a_thing_is_not_known_where_another_mention_of_its_text_does_not_say_what_it_names() -> Result<()> {
    for (named, known) in [(2, true), (3, false), (4, true)] {
        let team = team().await?;
        let mut ids = Vec::new();
        for _ in 0..named {
            ids.push(team.says(team.lead, FRIDAY, ASKING).await?);
        }
        let elsewhere = team.memory(&[team.lead], FRIDAY).await?;
        team.names(team.person, LATER, &[elsewhere]).await?;
        let naming = team.names(team.lead, LATER, &ids).await?;
        let trx = team.graph.begin();
        let mention = team.relation(RelationKind::Mention, (naming, team.person), team.lead, LATER);
        mistype(trx.create(&mention).await?.to_id()?);
        trx.commit().await?;
        let held = team.held(&team.s1).await?;
        let mentioned = |id: &EntityId| held[id].uses.map(|uses| uses.mention);
        for id in &ids {
            assert_eq!(mentioned(id), known.then_some((named == 2).then_some(LATER)), "beside {named}");
        }
        assert_eq!(mentioned(&elsewhere), Some(Some(LATER)), "by another text");
    }
    Ok(())
}
