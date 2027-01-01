use super::records::*;
use super::*;

/// What a store in use holds of `s1` before anything names, touches or remembers: a question with a reply, a
/// task with a comment, each with its component, and an intention, whose assignment is a relation.
async fn before_the_first_mention(team: &Team) -> Result<[EntityId; 3]> {
    let question = team.says(team.lead, FRIDAY, ASKING).await?;
    team.says(team.person, FRIDAY, Saying { answers: Some(question), ..Default::default() }).await?;
    let task = team.task(team.lead, TaskStatus::InProgress, FRIDAY).await?;
    team.says(team.person, FRIDAY, Saying { on_task: Some(task), ..Default::default() }).await?;
    Ok([question, task, team.intention(team.lead, FRIDAY).await?])
}

/// On a store that holds more records than SQLite takes values in one statement (`common`), the last uses of
/// what a session holds are read while the store holds no memory, no mention, no step, no comment on an
/// intention and no active hour, and as it comes to hold each. A read that named a property no record has yet
/// would load the whole store in one statement and fail.
#[tokio::test]
async fn last_uses_are_read_on_a_store_too_large_to_read_whole_whichever_uses_it_holds() -> Result<()> {
    let (store, cap) = common::store_to_cap().await?;
    let team = team_over(store).await?;
    let held = before_the_first_mention(&team).await?;
    cap.lower().await?;
    let noon = at(FRIDAY, 12, 0);
    let uses = async |ids: &[EntityId]| {
        let all = team.held(&team.s1).await?;
        assert_eq!(all.len(), ids.len());
        ids.iter().map(|id| all[id].uses.context("its uses")).collect::<Result<Vec<_>>>()
    };
    let unused = LastUses { work: FRIDAY, touch: None, mention: None };
    assert_eq!(uses(&held).await?, [unused; 3]);

    team.names(team.lead, noon, &held).await?;
    let named = LastUses { mention: Some(noon), ..unused };
    assert_eq!(uses(&held).await?, [named; 3]);
    let ruled = team.says(team.other, FRIDAY, Saying::default()).await?;
    team.names(team.lead, noon + HOUR, &[held[0], held[1], held[2], ruled, team.person]).await?;
    let named = LastUses { mention: Some(noon + HOUR), ..unused };
    assert_eq!(uses(&held).await?, [named; 3], "what each of five is is read, and no memory is among them");

    team.relates(RelationKind::StepOf, (ruled, held[1]), team.lead, noon).await?;
    team.responds(team.lead, noon, held[2]).await?;
    let worked = LastUses { work: noon, ..named };
    assert_eq!(uses(&held).await?, [named, worked, worked]);
    for (kind, ends) in [(RelationKind::StepOf, (ruled, held[1])), (RelationKind::Mention, (ruled, held[0]))] {
        team.make((team.relation(kind, ends, team.lead, noon + 2 * HOUR), migrated())).await?;
    }
    assert_eq!(uses(&held).await?, [named, worked, worked], "the first two that a migration made are nobody's");
    let memory = team.memory(&[team.lead], FRIDAY).await?;
    let with_it = [held[0], held[1], held[2], memory];
    team.names(team.lead, noon + 2 * HOUR, &with_it).await?;
    assert_eq!(uses(&with_it).await?, [named, worked, worked, unused], "four are an inventory");

    assert_eq!(team.aged(&team.s1, memory).await?, (0, UseKind::Work, Fading::Stands), "before the first hour");
    team.works(&team.s1, 0..=25).await?;
    assert_eq!(team.aged(&team.s1, memory).await?, (25, UseKind::Work, Fading::Forgotten));
    Ok(())
}

/// A session that holds more things than one read selects by has each read, and so has a text that names more
/// than that.
#[tokio::test]
async fn the_uses_of_more_things_than_one_read_selects_by_are_all_read() -> Result<()> {
    let team = team().await?;
    let mut held = Vec::new();
    for _ in 0..IDS_PER_READ + 5 {
        let memory = team.memory(&[team.lead], FRIDAY).await?;
        team.names(team.lead, at(FRIDAY, 2, 0), &[memory]).await?;
        held.push(memory);
    }
    team.names(team.lead, at(FRIDAY, 3, 0), &held).await?;
    let all = team.held(&team.s1).await?;
    assert_eq!(all.len(), held.len());
    let expected = LastUses { work: FRIDAY, touch: None, mention: Some(at(FRIDAY, 2, 0)) };
    assert!(all.values().all(|thing| thing.uses == Some(expected)));
    Ok(())
}
