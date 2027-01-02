//! What a person signed in to the node makes, by fwd's own operations: a project of theirs and every kind of
//! record in it; and what becomes of a transaction in which the policy refused a creation.

use super::*;
use crate::signed_in;

/// A person makes a project they own, and opens it. One that names another as its owner, that belongs to no
/// one, or that names as its owner the person's principal in a project of theirs, which is not the person's
/// own record, is refused, and is not there afterwards.
#[tokio::test]
async fn a_person_makes_a_project_they_own_and_no_other() -> Result<()> {
    let shared = SharedNode::in_memory(&policy()).await?;
    let (ada, ines) = (shared.new_person("ada").await?, shared.new_person("ines").await?);
    let ctx = shared.signed_in(ada, Role::Person).await?;

    let uuid = Uuid::new_v4();
    let made = ProjectGraph::create_owned(ctx.clone(), uuid, "alpha", ada, "ada", "Ada").await?;
    assert_eq!(ProjectGraph::open(ctx.clone(), uuid).await?.record(), made.record());
    assert_eq!(owner_of(&shared.root, &shared.root.get::<Project>(made.record()).await?)?, Some(ada));
    let principal = signed_in::principal(&made, &ada.to_base64()).await?.expect("made with the project");
    let before = shared.holds().await?;

    let project = |owner| ProjectGraph::create_owned(ctx.clone(), Uuid::new_v4(), "beta", owner, "ada", "Ada");
    refused(project(ines).await, "a project of another's");
    refused(project(principal.id()).await, "a project of one's principal in a project");
    refused(ProjectGraph::ensure(ctx.clone(), Uuid::new_v4(), "beta").await, "a project of no one's");
    assert_eq!(shared.holds().await?, before);
    Ok(())
}

/// A person does all of a project's work in a project of theirs that they opened: a record of every kind that
/// an operation makes, each of which is theirs. In a project they cannot read, another's or one that belongs
/// to no one, the first record of that work is refused, and none is there afterwards.
#[tokio::test]
async fn a_person_makes_every_kind_of_record_in_their_project_and_none_in_one_they_cannot_read() -> Result<()> {
    let shared = SharedNode::in_memory(&policy()).await?;
    let checkout = Checkout::make()?;
    let (ada, ines) = (shared.new_person("ada").await?, shared.new_person("ines").await?);
    let ctx = shared.signed_in(ada, Role::Person).await?;
    let uuid = Uuid::new_v4();
    ProjectGraph::create_owned(ctx.clone(), uuid, "alpha", ada, "ada", "Ada").await?;
    let graph = ProjectGraph::open(ctx, uuid).await?;

    work_in(&graph, &checkout).await?;
    let as_root = ProjectGraph::open(shared.root.clone(), uuid).await?;
    let mut owners = owners_among::<PrincipalView>(&as_root).await?;
    owners.extend(owners_among::<TaskView>(&as_root).await?);
    owners.extend(owners_among::<RelationView>(&as_root).await?);
    owners.extend(owners_among::<CodeAnchorView>(&as_root).await?);
    owners.extend(owners_among::<NotificationView>(&as_root).await?);
    owners.extend(owners_among::<ScopeView>(&as_root).await?);
    owners.extend(owners_among::<DecisionView>(&as_root).await?);
    owners.extend(owners_among::<SessionConversationView>(&as_root).await?);
    owners.extend(owners_among::<ActiveHourView>(&as_root).await?);
    owners.extend(owners_among::<PlacementView>(&as_root).await?);
    assert_eq!(owners, BTreeSet::from([Some(ada)]));

    let theirs = ProjectGraph::create_owned(shared.root.clone(), Uuid::new_v4(), "beta", ines, "ines", "Ines").await?;
    let hosted = ProjectGraph::ensure(shared.root.clone(), Uuid::new_v4(), "gamma").await?;
    let before = shared.holds().await?;
    for (project, whose) in [(&theirs, "another's"), (&hosted, "no one's")] {
        let error = work_in(&graph.graph_of_project(&listed(project)), &checkout).await.expect_err(whose);
        refused(Err::<(), _>(error.downcast::<ProjectGraphError>()?), whose);
    }
    assert_eq!(shared.holds().await?, before);

    // The same work by whoever may do it there.
    work_in(&hosted, &checkout).await?;
    Ok(())
}

/// In a project that belongs to a person, a creation that the policy refuses at its first step leaves nothing
/// of the record in the transaction, and the commit is refused all the same and writes nothing. Here the
/// person's sign-in only reads. In a project that belongs to no one a refused creation is not counted, and
/// the commit writes what else the transaction holds: here a record that a second write rule lets through.
#[tokio::test]
async fn a_creation_the_policy_refuses_ends_the_transaction_in_an_owned_project_alone() -> Result<()> {
    let shared = SharedNode::in_memory(&policy()).await?;
    let ada = shared.new_person("ada").await?;
    let uuid = Uuid::new_v4();
    ProjectGraph::create_owned(shared.signed_in(ada, Role::Person).await?, uuid, "alpha", ada, "ada", "Ada").await?;
    let graph = ProjectGraph::open(shared.signed_in(ada, Role::Reader).await?, uuid).await?;
    let before = shared.holds().await?;
    let trx = graph.begin();
    refused(trx.create(&Placement { project: trx.project() }).await.map(|_| ()), "a reader's record");
    let committed = trx.commit().await;
    assert!(matches!(committed, Err(ProjectGraphError::HalfMade(1))), "{committed:?}");
    assert_eq!(shared.holds().await?, before);

    let policy = policy_with::<Project>(policy(), json!({ "read": "read", "write": null }));
    let policy = policy_with::<Placement>(policy, json!({ "read": "read", "write": "write" }));
    let shared = SharedNode::in_memory(&policy).await?;
    let uuid = Uuid::new_v4();
    ProjectGraph::ensure(shared.root.clone(), uuid, "beta").await?;
    let ada = shared.new_person("ada").await?;
    let graph = ProjectGraph::open(shared.signed_in(ada, Role::Person).await?, uuid).await?;
    let trx = graph.begin();
    let placed = trx.create(&Placement { project: trx.project() }).await?.id();
    let former = FormerId { project: trx.project(), former: "earlier".into(), record: placed };
    refused(trx.create(&former).await.map(|_| ()), "a record that no rule lets through");
    trx.commit().await?;
    let written = shared.root.fetch::<Placement>(selecting(Predicate::True)).await?;
    assert_eq!(written.iter().map(View::id).collect::<Vec<_>>(), [placed]);
    Ok(())
}
