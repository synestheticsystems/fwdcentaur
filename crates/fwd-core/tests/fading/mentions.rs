use super::records::*;
use super::*;
use fwd_core::memories::{self, Actor, Occasion, PlacedMemory};
use fwd_core::working_set::Holder;

const NAMED: i64 = at(FRIDAY, 5, 0);

/// A question, a task, an intention and a memory that the session `s1` holds.
async fn four(team: &Team) -> Result<[EntityId; 4]> {
    Ok([
        team.says(team.lead, FRIDAY, ASKING).await?,
        team.task(team.lead, TaskStatus::InProgress, FRIDAY).await?,
        team.intention(team.lead, FRIDAY).await?,
        team.memory(&[team.lead], FRIDAY).await?,
    ])
}

/// The last mention of each of `ids` in `s1`.
async fn mentioned(team: &Team, ids: &[EntityId]) -> Result<Vec<Option<i64>>> {
    let held = team.held(&team.s1).await?;
    ids.iter().map(|id| Ok(held[id].uses.context("its uses")?.mention)).collect()
}

/// A message that names three things uses each of them, whatever else it names that is no task, question,
/// intention or memory, and however often it names them; and one that names a fourth uses none, whether the
/// session holds the fourth or not and whichever kind it is of. So with the words of a touch, which is a
/// touch of its own memory all the same.
#[tokio::test]
async fn a_message_that_names_four_things_renews_none_of_them() -> Result<()> {
    let team = team().await?;
    let held = four(&team).await?;
    team.names(team.lead, NAMED, &held).await?;
    assert_eq!(mentioned(&team, &held).await?, [None; 4]);

    let others = [
        team.says(team.other, FRIDAY, ASKING).await?,
        team.task(team.other, TaskStatus::Done, FRIDAY).await?,
        team.intention(team.other, FRIDAY).await?,
        team.memory(&[team.other], FRIDAY).await?,
    ];
    for other in others {
        team.names(team.lead, NAMED, &[held[0], held[1], held[2], other]).await?;
        assert_eq!(mentioned(&team, &held).await?, [None; 4], "with one it does not hold");
    }

    let remark = team.says(team.other, FRIDAY, Saying::default()).await?;
    let ruling = team.make(ruling(&team)).await?;
    team.names(team.lead, NAMED, &[held[0], held[1], held[2], held[2], team.person, ruling, remark]).await?;
    assert_eq!(mentioned(&team, &held).await?, [Some(NAMED), Some(NAMED), Some(NAMED), None]);

    let (touched, later) = (team.memory(&[team.lead], FRIDAY).await?, NAMED + HOUR);
    let lead = Actor::read(&team.graph, team.lead, Holder::Agent(&format!("{}/{MAIN}", team.s1))).await?;
    let memory: PlacedMemory = team.graph.get(touched).await?;
    let bore_on = async |named: &[EntityId], at| {
        let named: Vec<String> = named.iter().map(|id| format!("[[{}]]", id.to_base64())).collect();
        let words = format!("It decided {}.", named.join(" and "));
        memories::touch(&team.graph, &lead, std::slice::from_ref(&memory), Occasion { words: &words, scope: None, at })
            .await
    };
    bore_on(&[held[0], held[1], held[2], others[1]], later).await?;
    assert_eq!(team.uses(touched).await?.touch, Some(later));
    assert_eq!(mentioned(&team, &held).await?, [Some(NAMED), Some(NAMED), Some(NAMED), None]);
    bore_on(&[held[1]], later + HOUR).await?;
    assert_eq!(mentioned(&team, &held).await?, [Some(NAMED), Some(later + HOUR), Some(NAMED), None]);
    Ok(())
}

/// A thing is mentioned by the session's own agents and by people alone, by no mention that a migration made
/// whomever it names, and by a text that names it still; of a text that named four things until an edit took one
/// out, each of the three left is.
#[tokio::test]
async fn a_mention_is_of_the_session_or_a_person_and_stands_in_the_text() -> Result<()> {
    let team = team().await?;
    let held = four(&team).await?;
    team.names(team.other, NAMED + 9 * HOUR, &[held[0]]).await?;
    let carried_over = team.says(team.lead, FRIDAY, Saying::default()).await?;
    let mention = team.relation(RelationKind::Mention, (carried_over, held[0]), team.lead, NAMED + 9 * HOUR);
    team.make((mention, migrated())).await?;
    assert_eq!(mentioned(&team, &held[..1]).await?, [None], "another session's, and one that a migration made");
    team.names(team.person, NAMED, &[held[0]]).await?;
    assert_eq!(mentioned(&team, &held[..1]).await?, [Some(NAMED)], "a person's");
    team.names(team.sub, NAMED + HOUR, &[held[0]]).await?;
    assert_eq!(mentioned(&team, &held[..1]).await?, [Some(NAMED + HOUR)], "the last of them");

    let naming = team.names(team.sub, NAMED, &held[1..]).await?;
    let gone = team.relation(RelationKind::Mention, (naming, held[0]), team.sub, NAMED + 2 * HOUR);
    team.make(Relation { status: RelationStatus::Retracted, ..gone }).await?;
    let expected = [Some(NAMED + HOUR), Some(NAMED), Some(NAMED), Some(NAMED)];
    assert_eq!(mentioned(&team, &held).await?, expected);
    Ok(())
}

fn ruling(team: &Team) -> Decision {
    Decision {
        project: team.graph.project(),
        number: 1,
        status: DecisionStatus::Accepted,
        area: None,
        scope: None,
        context: String::new(),
        decision: "Retries are capped.".into(),
        consequences: String::new(),
        author: Ref::new(team.person),
        decided_by: None,
        created: FRIDAY,
        decided: None,
        closed_by: None,
        closed: None,
        closed_reason: None,
        closed_reason_message: None,
    }
}
