//! Whom a project belongs to, and when its graph knows it, on a node whose policy admits every read
//! and write, as its root context sees it.

use super::*;
use crate::durable;
use crate::model::{PrincipalKind, PrincipalView};
use crate::ops;
use crate::project_graph::selections::selecting;
use crate::project_graph::{NodeGraph, ProjectRecord};
use ankurah::ankql::ast::Predicate;
use ankurah::component::Mutable;
use ankurah::policy::DEFAULT_CONTEXT;
use ankurah_storage_sqlite::SqliteStorageEngine;
use anyhow::Result;

/// The root context of a node of its own, over a store in memory.
async fn root() -> Result<Context> {
    let node = durable::open(SqliteStorageEngine::open_in_memory().await?).await?;
    Ok(node.context_async(DEFAULT_CONTEXT).await?)
}

/// The record of a person: nothing here reads it, so its id is enough.
fn person(n: u8) -> EntityId {
    EntityId::from_bytes([n; 32])
}

/// The project whose graph is `graph`, as another project's graph is asked for it.
fn listed(graph: &ProjectGraph) -> ProjectRecord {
    ProjectRecord { record: graph.record(), uuid: Uuid::nil(), name: String::new() }
}

/// The owner that `graph` finds for its project.
async fn owner_found_by(graph: &ProjectGraph) -> Result<Option<EntityId>, ProjectGraphError> {
    graph.owner.ask(&graph.ctx, graph.project).await
}

/// A project made for a person carries their `Ownership` and opens by its UUID, and one that a daemon hosts
/// carries none.
#[tokio::test]
async fn a_project_made_for_a_person_names_them_and_one_a_daemon_hosts_names_no_one() -> Result<()> {
    let ctx = root().await?;
    let uuid = Uuid::new_v4();
    let owned = ProjectGraph::create_owned(ctx.clone(), uuid, "alpha", person(7)).await?;
    ProjectGraph::ensure(ctx.clone(), Uuid::new_v4(), "beta").await?;

    assert_eq!(ProjectGraph::open(ctx.clone(), uuid).await?.record(), owned.record());
    let every = ctx.fetch::<(Project, Ownership)>(selecting(Predicate::True)).await?;
    let named: Vec<_> = every.iter().map(|(p, o)| Ok((p.id(), p.name()?, o.owner()?.id()?))).collect::<Result<_>>()?;
    assert_eq!(named, [(owned.record(), "alpha".to_string(), person(7))]);
    Ok(())
}

/// A graph got with the project's record in hand knows from it whom the project belongs to, and one
/// got by the record's id alone does not know yet.
#[tokio::test]
async fn a_graph_knows_the_owner_from_a_project_it_read_and_from_nothing_else() -> Result<()> {
    let ctx = root().await?;
    let (owned, hosted) = (Uuid::new_v4(), Uuid::new_v4());
    let known = |graph: &ProjectGraph| graph.owner.0.get().copied();

    let made = ProjectGraph::create_owned(ctx.clone(), owned, "alpha", person(7)).await?;
    assert_eq!(known(&made), Some(Some(person(7))), "made for them");
    assert_eq!(known(&ProjectGraph::open(ctx.clone(), owned).await?), Some(Some(person(7))), "opened");
    let renamed = ProjectGraph::ensure(ctx.clone(), owned, "alpha, renamed").await?;
    assert_eq!(known(&renamed), Some(Some(person(7))), "found and renamed");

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

/// Graphs made from one another before either knows its project's owner each find their own project's,
/// whichever is asked first.
#[tokio::test]
async fn graphs_made_from_one_another_each_find_their_own_projects_owner() -> Result<()> {
    let ctx = root().await?;
    let alpha = ProjectGraph::create_owned(ctx.clone(), Uuid::new_v4(), "alpha", person(7)).await?;
    let beta = ProjectGraph::create_owned(ctx, Uuid::new_v4(), "beta", person(8)).await?;

    for alpha_first in [true, false] {
        let of_alpha = beta.graph_of_project(&listed(&alpha));
        let of_beta = of_alpha.graph_of_project(&listed(&beta));
        let mut asked = [(&of_alpha, person(7)), (&of_beta, person(8))];
        if !alpha_first {
            asked.reverse();
        }
        for (graph, owner) in asked {
            assert_eq!(owner_found_by(graph).await?, Some(owner), "alpha first: {alpha_first}");
        }
    }
    Ok(())
}

/// A graph whose project's record is not there to read is told so, and takes it neither for no one's nor
/// for good: once the record is there, the same graph finds its owner.
#[tokio::test]
async fn an_owner_that_could_not_be_read_is_read_the_next_time() -> Result<()> {
    let ctx = root().await?;
    let hosted = ProjectGraph::ensure(ctx.clone(), Uuid::new_v4(), "beta").await?;
    let trx = ctx.begin();
    let project = Project { uuid: Uuid::new_v4().to_string(), name: "alpha".into() };
    let project = create_owned_by(&trx, person(7), project).await?.id();
    let graph = hosted.graph_of_project(&ProjectRecord { record: project, ..listed(&hosted) });

    let refused = owner_found_by(&graph).await.expect_err("the project is not committed");
    assert!(
        matches!(&refused, ProjectGraphError::Retrieval(e) if matches!(**e, RetrievalError::EntityNotFound(id) if id == project)),
        "{refused:?}"
    );
    trx.commit().await?;
    assert_eq!(owner_found_by(&graph).await?, Some(person(7)));
    Ok(())
}

/// A project that carries `Ownership` with no owner that reads opens, since reading it needs none, and is
/// never taken for one that belongs to no one.
#[tokio::test]
async fn a_project_whose_owner_does_not_read_is_not_taken_for_no_ones() -> Result<()> {
    let ctx = root().await?;
    let uuid = Uuid::new_v4();
    let trx = ctx.begin();
    let project = trx.create(&Project { uuid: uuid.to_string(), name: "alpha".into() }).await?;
    let ownership = Ownership::descriptor().explicit_id.expect("the Commons' build has it");
    project.entity().add_membership(ComponentId::EntityId(ownership))?;
    trx.commit().await?;

    let graph = ProjectGraph::open(ctx, uuid).await?;
    let refused = owner_found_by(&graph).await.expect_err("it names no one");
    assert!(matches!(refused, ProjectGraphError::Property(_)), "{refused:?}");
    Ok(())
}
