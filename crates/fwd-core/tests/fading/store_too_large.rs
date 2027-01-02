use super::records::*;
use super::*;

/// What a store in use holds of `s1` before anything names, touches or remembers: a question that the person
/// replied to an hour later, a task they commented on an hour after that, and an intention, whose assignment is
/// a relation.
async fn before_the_first_mention(team: &Team) -> Result<[EntityId; 3]> {
    let question = team.says(team.lead, FRIDAY, ASKING).await?;
    team.says(team.person, FRIDAY + HOUR, Saying { answers: Some(question), ..Default::default() }).await?;
    let task = team.task(team.lead, TaskStatus::InProgress, FRIDAY).await?;
    team.says(team.person, FRIDAY + 2 * HOUR, Saying { on_task: Some(task), ..Default::default() }).await?;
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
    let used = [1, 2, 0].map(|hour| LastUses { work: FRIDAY + hour * HOUR, ..unused });
    assert_eq!(uses(&held).await?, used, "the reply and the comment are after what they are on");

    team.names(team.lead, noon, &held).await?;
    let named = |at| used.map(|uses| LastUses { mention: Some(at), ..uses });
    assert_eq!(uses(&held).await?, named(noon));
    let ruled = team.says(team.other, FRIDAY, Saying::default()).await?;
    team.names(team.lead, noon + HOUR, &[held[0], held[1], held[2], ruled, team.person]).await?;
    let named = named(noon + HOUR);
    assert_eq!(uses(&held).await?, named, "what each of five is is read, and no memory is among them");

    team.relates(RelationKind::StepOf, (ruled, held[1]), team.lead, noon).await?;
    team.responds(team.lead, noon, held[2]).await?;
    let worked = LastUses { work: noon, ..named[1] };
    assert_eq!(uses(&held).await?, [named[0], worked, worked]);
    for (kind, ends) in [(RelationKind::StepOf, (ruled, held[1])), (RelationKind::Mention, (ruled, held[0]))] {
        team.make((team.relation(kind, ends, team.lead, noon + 2 * HOUR), migrated())).await?;
    }
    assert_eq!(uses(&held).await?, [named[0], worked, worked], "the first two that a migration made are nobody's");
    let memory = team.memory(&[team.lead], FRIDAY).await?;
    let with_it = [held[0], held[1], held[2], memory];
    team.names(team.lead, noon + 2 * HOUR, &with_it).await?;
    assert_eq!(uses(&with_it).await?, [named[0], worked, worked, unused], "four are an inventory");

    assert_eq!(team.aged(&team.s1, memory).await?, (0, UseKind::Work, Fading::Stands), "before the first hour");
    team.works(&team.s1, 0..=25).await?;
    assert_eq!(team.aged(&team.s1, memory).await?, (25, UseKind::Work, Fading::Forgotten));
    Ok(())
}

/// The uses of all that a session holds are read on a store that takes fewer values in one statement than there
/// are things it holds, texts that name them, or other things that those texts name: each is read a part at a
/// time, and no part is left out.
#[tokio::test]
async fn the_uses_of_more_things_than_one_statement_takes_are_all_read() -> Result<()> {
    let (store, cap) = common::store_to_cap().await?;
    let team = team_over(store).await?;
    let in_use = before_the_first_mention(&team).await?;
    // Room for what one part of the texts names, four things each at most, and for no more.
    let values = 4 * IDS_PER_READ + 4;
    let (asked, named) = (FRIDAY, at(FRIDAY, 2, 0));
    // What one agent asked is read at once, so three of them share the questions.
    let askers = [team.lead, team.their_lead, team.sub].into_iter().cycle().take(values + 1);
    let held = team.make_all(askers.map(|by| team.message(by, asked, ASKING))).await?;
    let others = team.make_all(held.iter().map(|_| team.message(team.other, asked, ASKING))).await?;
    let texts = team.make_all(held.iter().map(|_| team.message(team.person, named, Saying::default()))).await?;
    // The first texts name three of the others besides, and are inventories; the rest name one thing each.
    let besides: Vec<_> = others.chunks(3).collect();
    let names = texts.iter().zip(&held).map(|(text, held)| (*text, *held));
    let names = names.chain(texts.iter().zip(&besides).flat_map(|(text, of)| of.iter().map(|to| (*text, *to))));
    let mentions = names.map(|ends| team.relation(RelationKind::Mention, ends, team.person, named));
    team.make_all(mentions).await?;
    let replied = *held.iter().max().expect("a question");
    team.says(team.person, named, Saying { answers: Some(replied), ..Default::default() }).await?;
    cap.lower_to(values as i32).await?;

    let mut uses: BTreeMap<_, _> = team.held(&team.s1).await?.into_iter().map(|(id, thing)| (id, thing.uses)).collect();
    for other in in_use {
        assert!(uses.remove(&other).flatten().is_some(), "the three that a store in use holds");
    }
    let expected = held.iter().enumerate().map(|(n, id)| {
        let work = if *id == replied { named } else { asked };
        (*id, Some(LastUses { work, touch: None, mention: (n >= besides.len()).then_some(named) }))
    });
    assert_eq!(uses, expected.collect());
    Ok(())
}
