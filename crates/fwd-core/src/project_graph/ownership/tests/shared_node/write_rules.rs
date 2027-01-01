//! That a record is written by the `Ownership` it carries from its first event, and by nothing else: only
//! that component has a write rule, and a record that gains it later is not taken.

use super::*;

/// The labels of the components that `policy` gives a write rule, but for `Ownership`.
fn written_without_ownership(policy: &PolicyConfig) -> Vec<String> {
    let mut labels: Vec<_> = policy.collections.iter().filter(|(_, rules)| rules.write.is_some()).collect();
    labels.retain(|(named, _)| **named != label::<Ownership>());
    labels.into_iter().map(|(named, _)| named.clone()).collect()
}

/// The policy that the node enforces has a write rule for `Ownership` and for no other component. A write
/// passes as soon as the rule of one of the record's components lets it, so a second write rule would let a
/// record through whoever it belongs to, as the next test shows.
#[tokio::test]
async fn only_ownership_has_a_write_rule() -> Result<()> {
    let shared = SharedNode::in_memory(&policy()).await?;
    let enforced = shared.agent.config();
    assert!(enforced.collections[&label::<Ownership>()].write.is_some());
    assert_eq!(written_without_ownership(&enforced), [""; 0]);
    Ok(())
}

/// Under a policy that gives a second component a write rule, here `Placement`, that rule is found, and a
/// person writes what they may not: a record that belongs to no one, and one that belongs to another. Under
/// the policy without it both are refused.
#[tokio::test]
async fn a_second_write_rule_lets_through_a_record_that_is_not_the_persons() -> Result<()> {
    let with_second = policy_with::<Placement>(policy(), json!({ "read": null, "write": "write" }));
    for (policy, taken) in [(policy(), false), (with_second, true)] {
        let shared = SharedNode::in_memory(&policy).await?;
        let found = written_without_ownership(&shared.agent.config());
        assert_eq!(found == [label::<Placement>()], taken, "{found:?}");

        let (ada, ines) = (shared.new_person("ada").await?, shared.new_person("ines").await?);
        let ctx = shared.signed_in(ada, Role::Person).await?;
        let theirs =
            ProjectGraph::create_owned(shared.root.clone(), Uuid::new_v4(), "alpha", ines, "ines", "Ines").await?;
        let placement = Placement { project: theirs.project() };

        let trx = ctx.begin();
        let of_no_one = trx.create(&placement).await.map(|_| ()).map_err(ProjectGraphError::from);
        let of_another = trx.create(&(placement, Ownership { owner: Ref::new(ines) })).await;
        let of_another = of_another.map(|_| ()).map_err(ProjectGraphError::from);
        if taken {
            of_no_one?;
            of_another?;
        } else {
            refused(of_no_one, "a record that belongs to no one");
            refused(of_another, "a record that belongs to another");
        }
        trx.commit().await?;

        let mut owners = BTreeSet::new();
        for record in shared.root.fetch::<Placement>(selecting(Predicate::True)).await? {
            owners.insert(owner_of(&shared.root, &record)?);
        }
        let expected = if taken { BTreeSet::from([None, Some(ines)]) } else { BTreeSet::new() };
        assert_eq!(owners, expected);
    }
    Ok(())
}

/// A record begun without `Ownership` does not become a person's by being given it: they are refused at its
/// beginning, before any could follow, and one that is there already is refused the `Ownership` that would
/// be its second event. One that carries it from its first event takes a second.
#[tokio::test]
async fn ownership_in_a_later_event_does_not_make_a_record_owned() -> Result<()> {
    let shared = SharedNode::in_memory(&policy()).await?;
    let ada = shared.new_person("ada").await?;
    let ctx = shared.signed_in(ada, Role::Person).await?;
    let graph = ProjectGraph::create_owned(ctx.clone(), Uuid::new_v4(), "alpha", ada, "ada", "Ada").await?;
    let placement = Placement { project: graph.project() };

    let trx = ctx.begin();
    refused(trx.create(&placement).await.map(|_| ()).map_err(Into::into), "begun without it");
    trx.commit().await?;

    let trx = shared.root.begin();
    let begun = trx.create(&placement).await?.id();
    trx.commit().await?;
    let begun = shared.root.get::<Placement>(begun).await?;
    let before = shared.holds().await?;
    let trx = ctx.begin();
    let given = match trx.edit::<Placement>(begun.entity()) {
        Ok(record) => record.add_components(Ownership { owner: Ref::new(ada) }).await.map(|_| ()),
        Err(e) => Err(e.into()),
    };
    refused(given.map_err(Into::into), "given it afterwards");
    trx.commit().await?;
    assert_eq!(shared.holds().await?, before);
    assert_eq!(owner_of(&shared.root, &shared.root.get::<Placement>(begun.id()).await?)?, None);

    let whole = make_one_in(&graph).await?;
    let trx = ctx.begin();
    let title = Title { title: "Retry on disconnect".into() };
    trx.edit::<Placement>(whole.entity())?.add_components(title).await?;
    trx.commit().await?;
    assert_eq!(shared.root.get::<Title>(whole.id()).await?.title()?, "Retry on disconnect");
    Ok(())
}
