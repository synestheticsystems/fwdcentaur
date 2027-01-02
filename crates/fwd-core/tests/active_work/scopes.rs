//! The scopes the active tasks are worked in, where a command that finds none of its own stands.

use super::relation_of_a_word::make_relation;
use super::*;
use fwd_core::ops::CreateScope;
use fwd_core::working_set::active::ActiveScopes;

/// They are those of the active tasks the session holds, each once, the caller's own tasks' first, by the id
/// each scope has now, also where one relation holds that id and another one it had before it was renumbered;
/// and one that cannot be followed is told by its id. The scope of a task in the backlog is not among them,
/// nor that of a task the session only waits on the person for.
#[tokio::test]
async fn the_scopes_are_those_of_the_active_tasks_held_each_once() -> Result<()> {
    let t = two().await?;
    let lead = agent(&t.alpha, "lead-sam", LEAD).await?;
    let subagent = agent(&t.alpha, "impl-sam", SUBAGENT).await?;
    let scope = |title: &str| {
        let spec = CreateScope { title: title.into(), ..Default::default() };
        let alpha = t.alpha.clone();
        async move { ops::create_scope(&alpha, t.ines, spec).await }
    };
    let (reconnect, page, backlog, copy) =
        (scope("Reconnecting").await?, scope("The page").await?, scope("Later").await?, scope("The copy").await?);
    let works_in = |task: EntityId, scope: EntityId| {
        make_relation(&t.alpha, lead, Some("worked_in"), (task, scope), RelationStatus::Accepted)
    };
    let cap = started(&t.alpha, subagent, "Cap the backoff").await?;
    let retry = started(&t.alpha, lead, "Retry on disconnect").await?;
    works_in(retry, reconnect).await?;
    let (former, nobodys) = (EntityId::from_bytes([7; 32]), EntityId::from_bytes([8; 32]));
    let trx = t.alpha.begin();
    trx.create(&FormerId { project: t.alpha.project(), former: former.to_base64(), record: page }).await?;
    trx.commit().await?;
    for scope in [reconnect, former, page, nobodys] {
        works_in(cap, scope).await?;
    }
    works_in(assigned(&t.alpha, lead, "Log each retry").await?, backlog).await?;
    let hers = assigned(&t.alpha, t.ines, "Write the copy").await?;
    works_in(hers, copy).await?;
    depends(&t.alpha, lead, retry, hers).await?;

    let active = read(&t.alpha, ActiveFor::Agent(LEAD)).await?;
    assert!(active.records.contains(&waited_for(hers, ActiveKind::Task)), "{active:?}");
    let expected = ActiveScopes { scopes: vec![reconnect, page], unreadable: BTreeSet::from([nobodys]) };
    assert_eq!(active::scopes_worked_in(&t.alpha, &active).await?, expected);
    Ok(())
}
