//! Whom a project belongs to, when its graph knows it, and that every record made in it belongs to
//! them from its first event, on a node whose policy admits every read and write, as its root context
//! sees it.

mod shared_node;
mod written;

use super::*;
use crate::durable;
use crate::model::*;
use crate::project_graph::{InProjectView, NodeGraph, ProjectRecord};
use crate::project_work::{work_in, Checkout};
use crate::query::selecting;
use crate::{lifecycle, ops};
use ankurah::ankql::ast::Predicate;
use ankurah::component::Mutable;
use ankurah::error::MutationError;
use ankurah::policy::DEFAULT_CONTEXT;
use ankurah::property::Json;
use ankurah::proto::{EventBody, Membership};
use ankurah::storage::StorageEngine;
use ankurah_commons::cognition::Intention;
use ankurah_commons::identity;
use ankurah_commons::messaging::Message;
use ankurah_commons::records::{AcceptanceCriteria, Description, Labels, Priority, Reason, Title};
use ankurah_commons::text::Quotation;
use ankurah_storage_sqlite::SqliteStorageEngine;
use anyhow::Result;
use serde_json::json;
use std::collections::BTreeSet;
use std::path::Path;

/// The root context of a node of its own, over a store in memory.
async fn root() -> Result<Context> {
    let node = durable::open(SqliteStorageEngine::open_in_memory().await?).await?;
    Ok(node.context_async(DEFAULT_CONTEXT).await?)
}

/// The record of a new person, whose handle is `handle`.
async fn person(ctx: &Context, handle: &str) -> Result<EntityId> {
    let (kind, handle) = (identity::PrincipalKind::Human, handle.to_string());
    let trx = ctx.begin();
    let id = trx.create(&identity::Principal { kind, display_name: handle.clone(), handle }).await?.id();
    trx.commit().await?;
    Ok(id)
}

/// The project `uuid`, named `name`, made for a new person, and that person's record.
async fn owned(ctx: &Context, uuid: Uuid, name: &str) -> Result<(ProjectGraph, EntityId)> {
    let owner = person(ctx, "ines").await?;
    Ok((ProjectGraph::create_owned(ctx.clone(), uuid, name, owner, "ines", "Ines").await?, owner))
}

/// The project whose graph is `graph`, as another project's graph is asked for it.
fn listed(graph: &ProjectGraph) -> ProjectRecord {
    ProjectRecord { record: graph.record(), uuid: Uuid::nil(), name: String::new() }
}

/// The owner that the record `view` shows names; none where it carries no `Ownership`.
fn owner_of(ctx: &Context, view: &impl View) -> Result<Option<EntityId>> {
    match view.entity().cast::<OwnershipView>(ctx) {
        Ok(ownership) => Ok(Some(ownership.owner()?.id()?)),
        Err(RetrievalError::MissingComponent { .. }) => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// Makes in `graph` a record that only says which project it is in.
async fn make_one_in(graph: &ProjectGraph) -> Result<PlacementView, ProjectGraphError> {
    let trx = graph.begin();
    let made = trx.create(&Placement { project: trx.project() }).await?.id();
    trx.commit().await?;
    graph.get(made).await
}

/// The owner of each record in `graph`'s project that names it by `V`'s component, of which there must be
/// some.
async fn owners_among<V: InProjectView>(graph: &ProjectGraph) -> Result<BTreeSet<Option<EntityId>>> {
    let records = graph.all::<V>().await?;
    assert!(!records.is_empty(), "the work makes none of {}", V::Model::descriptor().name);
    records.iter().map(|record| owner_of(&graph.ctx, record)).collect()
}

/// The components that the event which made the record `id` puts it in, read from the store at `path`.
async fn made_with(path: &Path, id: EntityId) -> Result<BTreeSet<ComponentId>> {
    let events = SqliteStorageEngine::open(path).await?.dump_entity_events(id).await?;
    let mut made = events.into_iter().filter_map(|event| match event.payload.body {
        EventBody::Genesis { operations, .. } => Some(operations),
        EventBody::Update { .. } => None,
    });
    let operations = made.next().expect("the event that made the record");
    Ok(operations.memberships().map(|Membership::Add(component)| *component).collect())
}

/// A project made for a person carries their `Ownership` and opens by its UUID, and one that a daemon hosts
/// carries none.
#[tokio::test]
async fn a_project_made_for_a_person_names_them_and_one_a_daemon_hosts_names_no_one() -> Result<()> {
    let ctx = root().await?;
    let uuid = Uuid::new_v4();
    let (made, owner) = owned(&ctx, uuid, "alpha").await?;
    ProjectGraph::ensure(ctx.clone(), Uuid::new_v4(), "beta").await?;

    assert_eq!(ProjectGraph::open(ctx.clone(), uuid).await?.record(), made.record());
    let every = ctx.fetch::<(Project, Ownership)>(selecting(Predicate::True)).await?;
    let named: Vec<_> = every.iter().map(|(p, o)| Ok((p.id(), p.name()?, o.owner()?.id()?))).collect::<Result<_>>()?;
    assert_eq!(named, [(made.record(), "alpha".to_string(), owner)]);
    Ok(())
}

/// A graph got with the project's record in hand knows from it whom the project belongs to, and one
/// got by the record's id alone does not know yet.
#[tokio::test]
async fn a_graph_knows_the_owner_from_a_project_it_read_and_from_nothing_else() -> Result<()> {
    let ctx = root().await?;
    let (uuid, hosted) = (Uuid::new_v4(), Uuid::new_v4());
    let known = |graph: &ProjectGraph| graph.owner.0.get().copied();

    let (made, owner) = owned(&ctx, uuid, "alpha").await?;
    assert_eq!(known(&made), Some(Some(owner)), "made for them");
    assert_eq!(known(&ProjectGraph::open(ctx.clone(), uuid).await?), Some(Some(owner)), "opened");
    let renamed = ProjectGraph::ensure(ctx.clone(), uuid, "alpha, renamed").await?;
    assert_eq!(known(&renamed), Some(Some(owner)), "found and renamed");

    let made = ProjectGraph::ensure(ctx.clone(), hosted, "beta").await?;
    assert_eq!(known(&made), Some(None), "made for no one");
    assert_eq!(known(&ProjectGraph::open(ctx.clone(), hosted).await?), Some(None), "opened, no one's");

    let record = ops::ensure_principal(&made, "ines", "Ines", PrincipalKind::Human, None).await?;
    let record: PrincipalView = made.get(record).await?;
    let node = NodeGraph::new(ctx);
    assert_eq!(known(&made.graph_of(&record)?), None, "a record's, by another graph");
    assert_eq!(known(&made.graph_of_project(&listed(&renamed))), None, "a project's, by another graph");
    assert_eq!(known(&node.graph_of(&record)?), None, "a record's, by the node");
    assert!(node.projects().await?.iter().all(|graph| known(graph).is_none()), "every project's, by the node");
    Ok(())
}

/// Graphs made from one another before either knows its project's owner each give the records they make
/// their own project's, whichever makes one first.
#[tokio::test]
async fn graphs_made_from_one_another_each_give_a_record_their_own_projects_owner() -> Result<()> {
    let ctx = root().await?;
    let (alpha, alphas) = owned(&ctx, Uuid::new_v4(), "alpha").await?;
    let (beta, betas) = owned(&ctx, Uuid::new_v4(), "beta").await?;

    // `beta` knows its own project's, and the two graphs under test know neither.
    for alpha_first in [true, false] {
        let of_alpha = beta.graph_of_project(&listed(&alpha));
        let of_beta = of_alpha.graph_of_project(&listed(&beta));
        let mut asked = [(&of_alpha, alphas), (&of_beta, betas)];
        if !alpha_first {
            asked.reverse();
        }
        for (graph, owner) in asked {
            let made = make_one_in(graph).await?;
            assert_eq!(owner_of(&graph.ctx, &made)?, Some(owner), "alpha first: {alpha_first}");
        }
    }
    Ok(())
}

/// A record made in a project whose own record is not there to read is refused, and the project is taken
/// neither for no one's nor as unreadable for good: once its record is there, the same graph makes one
/// that carries its owner.
#[tokio::test]
async fn an_owner_that_could_not_be_read_is_read_the_next_time() -> Result<()> {
    let ctx = root().await?;
    let hosted = ProjectGraph::ensure(ctx.clone(), Uuid::new_v4(), "beta").await?;
    let owner = person(&ctx, "ines").await?;
    let trx = ctx.begin();
    let project = Project { uuid: Uuid::new_v4().to_string(), name: "alpha".into() };
    let project = create_owned_by(&trx, owner, project).await?.id();
    let graph = hosted.graph_of_project(&ProjectRecord { record: project, ..listed(&hosted) });

    let refused = make_one_in(&graph).await.map(|_| ()).expect_err("the project is not committed");
    assert!(
        matches!(&refused, ProjectGraphError::Retrieval(e) if matches!(**e, RetrievalError::EntityNotFound(id) if id == project)),
        "{refused:?}"
    );
    trx.commit().await?;
    let made = make_one_in(&graph).await?;
    assert_eq!(owner_of(&graph.ctx, &made)?, Some(owner));
    Ok(())
}

/// A project that carries `Ownership` with no owner that reads opens, and is given another name as a daemon
/// hosts it, since neither needs its owner; and a record made in it through either graph is refused, never
/// made as in a project that belongs to no one.
#[tokio::test]
async fn a_project_whose_owner_does_not_read_is_not_taken_for_no_ones() -> Result<()> {
    let ctx = root().await?;
    let uuid = Uuid::new_v4();
    let trx = ctx.begin();
    let project = trx.create(&Project { uuid: uuid.to_string(), name: "alpha".into() }).await?;
    let ownership = Ownership::descriptor().explicit_id.expect("the Commons' build has it");
    project.entity().add_membership(ComponentId::EntityId(ownership))?;
    trx.commit().await?;

    let opened = ProjectGraph::open(ctx.clone(), uuid).await?;
    let renamed = ProjectGraph::ensure(ctx, uuid, "alpha, renamed").await?;
    for (graph, which) in [(&opened, "opened"), (&renamed, "found and renamed")] {
        let refused = make_one_in(graph).await.map(|_| ()).expect_err(which);
        assert!(matches!(refused, ProjectGraphError::Property(_)), "{which}: {refused:?}");
    }
    Ok(())
}

/// Every kind of record that an operation of fwd makes belongs to the owner of the project it is made in,
/// through a graph that made the project and through one that opened it later, and to no one in a project
/// without an owner.
#[tokio::test]
async fn every_record_made_in_an_owned_project_carries_its_owner_and_none_made_elsewhere_does() -> Result<()> {
    let ctx = root().await?;
    let uuid = Uuid::new_v4();
    let (made, alphas) = owned(&ctx, Uuid::new_v4(), "alpha").await?;
    let (_, gammas) = owned(&ctx, uuid, "gamma").await?;
    let opened = ProjectGraph::open(ctx.clone(), uuid).await?;
    let hosted = ProjectGraph::ensure(ctx.clone(), Uuid::new_v4(), "beta").await?;
    // Read through `Ownership` in the unowned project too, where nothing has bound it.
    ctx.resolve_model_id::<Ownership>().await?;
    let checkout = Checkout::make()?;

    for (graph, owner, which) in
        [(&made, Some(alphas), "made"), (&opened, Some(gammas), "opened"), (&hosted, None, "hosted")]
    {
        work_in(graph, &checkout).await?;
        let mut owners = owners_among::<PrincipalView>(graph).await?;
        owners.extend(owners_among::<TaskView>(graph).await?);
        owners.extend(owners_among::<RelationView>(graph).await?);
        owners.extend(owners_among::<CodeAnchorView>(graph).await?);
        owners.extend(owners_among::<NotificationView>(graph).await?);
        owners.extend(owners_among::<ScopeView>(graph).await?);
        owners.extend(owners_among::<DecisionView>(graph).await?);
        owners.extend(owners_among::<SessionConversationView>(graph).await?);
        owners.extend(owners_among::<ActiveHourView>(graph).await?);
        owners.extend(owners_among::<PlacementView>(graph).await?);
        assert_eq!(owners, BTreeSet::from([owner]), "{which}");
    }
    Ok(())
}

/// The event that makes an owned record carries `Ownership` with every component the record is made with:
/// the project's own record, a record of one component, one of several, and one of as many as a creation
/// takes, twelve. The id is asked for as soon as the record is made.
#[tokio::test]
async fn the_event_that_makes_an_owned_record_carries_its_ownership_and_every_component() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("fwd.sqlite");
    let node = durable::open(SqliteStorageEngine::open(&path).await?).await?;
    let ctx = node.context_async(DEFAULT_CONTEXT).await?;
    let (graph, owner) = owned(&ctx, Uuid::new_v4(), "alpha").await?;

    let title = Title { title: "Retry on disconnect".into() };
    let description = Description { description: "After a minute.".into() };
    let trx = graph.begin();
    let placement = Placement { project: trx.project() };
    let one = trx.create(&placement).await?.id();
    let several = trx.create(&(placement.clone(), title.clone(), description.clone())).await?.0.id();
    let twelve = (
        placement,
        title,
        description,
        Reason { reason: "Seen in a trial.".into() },
        AcceptanceCriteria { criteria: "No write is lost.".into() },
        Priority { priority: Some(1) },
        Labels { labels: Json::new(json!(["net"])) },
        lifecycle::created(owner, 1),
        Message { content: "Cap the delay.".into(), reply_to: None, thread: None },
        Quotation { text: "Nothing I write is lost.".into(), said: None, source: None },
        Intention {},
        Memory {},
    );
    let twelve = trx.create(&twelve).await?.0.id();
    trx.commit().await?;

    let ownership = ctx.resolve_model_id::<Ownership>().await?;
    let placement = ctx.resolve_model_id::<Placement>().await?;
    let title = ctx.resolve_model_id::<Title>().await?;
    let description = ctx.resolve_model_id::<Description>().await?;
    let project = ctx.resolve_model_id::<Project>().await?;
    assert_eq!(made_with(&path, graph.record()).await?, BTreeSet::from([ownership, project]));
    assert_eq!(made_with(&path, one).await?, BTreeSet::from([ownership, placement]));
    assert_eq!(made_with(&path, several).await?, BTreeSet::from([ownership, placement, title, description]));
    let twelve = made_with(&path, twelve).await?;
    assert!(twelve.contains(&ownership), "{twelve:?}");
    assert_eq!(twelve.len(), 13);
    Ok(())
}

/// A creation that fails after its record was begun leaves a record that is `Ownership` and nothing else in
/// the transaction, which is then refused at its commit, and nothing it held is written. A tuple that
/// names one component twice fails there. In a project without an owner no record is begun before the
/// whole of it is checked, so the transaction goes on without it.
#[tokio::test]
async fn a_transaction_with_a_half_made_record_writes_nothing() -> Result<()> {
    let ctx = root().await?;
    let (owned, _) = owned(&ctx, Uuid::new_v4(), "alpha").await?;
    let hosted = ProjectGraph::ensure(ctx.clone(), Uuid::new_v4(), "beta").await?;
    let title = Title { title: "Retry on disconnect".into() };
    let of_someone = || async {
        let every = ctx.fetch::<Ownership>(selecting(Predicate::True)).await?;
        Ok::<BTreeSet<_>, RetrievalError>(every.iter().map(View::id).collect())
    };
    let before = of_someone().await?;

    for (graph, half_made) in [(&owned, true), (&hosted, false)] {
        let trx = graph.begin();
        let whole = trx.create(&Placement { project: trx.project() }).await?.id();
        let twice = (Placement { project: trx.project() }, title.clone(), title.clone());
        let refused = trx.create(&twice).await.map(|_| ()).expect_err("it names `Title` twice");
        assert!(
            matches!(&refused, ProjectGraphError::Mutation(e) if matches!(**e, MutationError::DuplicateComponent(_))),
            "{refused:?}"
        );
        let committed = trx.commit().await;
        let written: Vec<_> = graph.all::<PlacementView>().await?.iter().map(View::id).collect();
        if half_made {
            assert!(matches!(committed, Err(ProjectGraphError::HalfMade(1))), "{committed:?}");
            assert_eq!(written, []);
        } else {
            committed?;
            assert_eq!(written, [whole]);
        }
    }
    assert!(before.contains(&owned.record()));
    assert_eq!(of_someone().await?, before, "the project and its owner's principal alone belong to someone");
    Ok(())
}
