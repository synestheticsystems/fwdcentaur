//! A record of several components through its project's graph (`fwd_core::project_graph`,
//! `record`), shown on an intention, which is built on the Commons' models and placed in its
//! project by fwd's `Placement`: one transaction makes it with who wrote it down and where it is
//! placed; the reads that serve a record of one component list it in its project alone, read it by
//! its id and follow it from another project, through its placement and its other components, and
//! none of them finds a record that lacks a component the read names; a second node of the same
//! SQLite store reads it, and changes a component it has not read through the view that names the
//! project, and none the record does not carry; a change aimed at another project's record is
//! refused, and nothing of its transaction is written; the two live reads a page keeps hold it
//! through each of its views; and one no project placed is no record of fwd's.

use ankurah::changes::ChangeSet;
use ankurah::error::RetrievalError;
use ankurah::signals::{Peek, Subscribe};
use ankurah::{policy::DEFAULT_CONTEXT, property::Ref, Context, EntityId, LiveQuery};
use ankurah_commons::cognition::{Intention, IntentionView};
use ankurah_commons::property::Timestamp;
use ankurah_commons::records::{Closed, Created};
use ankurah_storage_sqlite::SqliteStorageEngine;
use anyhow::Result;
use fwd_core::durable;
use fwd_core::intentions::{self, IntentionParts};
use fwd_core::model::{PlacementView, PrincipalKind};
use fwd_core::ops;
use fwd_core::project_graph::{Followed, ProjectGraph, ProjectGraphError, Whose};
use std::collections::BTreeSet;
use std::path::Path;
use std::time::Duration;
use tokio::sync::mpsc;

/// An intention as a read takes it whole: its placement beside the views every intention carries.
type Whole = (PlacementView, IntentionParts);

/// A context on a durable node over the SQLite file at `path`, made new when it does not exist.
async fn node_on(path: &Path) -> Result<Context> {
    let node = durable::open(SqliteStorageEngine::open(path).await?).await?;
    Ok(node.context_async(DEFAULT_CONTEXT).await?)
}

/// What `graph` lists of the intentions titled "Readers keep their place": each one's id, title and
/// who wrote it down.
async fn listed(graph: &ProjectGraph) -> Result<Vec<(EntityId, String, EntityId)>> {
    let listed: Vec<Whole> = graph.fetch("title = 'Readers keep their place'").await?;
    listed.iter().map(|(_, (i, c))| Ok((i.id(), i.title()?, *c.by()?))).collect()
}

/// Whether `read` found no record, as a read by an id that names nothing finds none.
fn not_found<T>(read: Result<T, ProjectGraphError>) -> bool {
    match read {
        Err(ProjectGraphError::Retrieval(e)) => {
            matches!(*e, RetrievalError::EntityNotFound(_) | RetrievalError::MissingComponent { .. })
        }
        _ => false,
    }
}

/// Made in one transaction, with who wrote it down and where it is placed, an intention is listed
/// in its project and not in another, and reads the same to a second node of its store: listed, read
/// by its id beside another of its project, each id giving its own record, refused by its id in
/// another project, and followed from there.
#[tokio::test]
async fn an_intention_made_in_one_transaction_is_listed_in_its_project_alone_and_read_by_a_second_node() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("fwd.sqlite");
    let (alpha_uuid, beta_uuid) = (uuid::Uuid::new_v4(), uuid::Uuid::new_v4());

    let (intention, other, person) = {
        let ctx = node_on(&path).await?;
        let alpha = ProjectGraph::ensure(ctx.clone(), alpha_uuid, "alpha").await?;
        let beta = ProjectGraph::ensure(ctx, beta_uuid, "beta").await?;
        let person = ops::ensure_principal(&alpha, "ines", "Ines", PrincipalKind::Human, None).await?;
        let agent = ops::ensure_principal(&alpha, "impl-tide", "impl-tide", PrincipalKind::Agent, None).await?;

        let trx = alpha.begin();
        let made = trx
            .create_placed(&Intention {
                title: "Readers keep their place".into(),
                description: "When I come back, the list is where I left it.".into(),
            })
            .await?;
        let record = ankurah::component::Mutable::entity(&*made);
        let written = Timestamp::from_unix_millis(1_700_000_000_000);
        trx.add(record, &Created { created: written, by: Ref::new(person) }).await?;
        let twice = trx.add(record, &Created { created: written, by: Ref::new(agent) }).await;
        assert!(matches!(twice, Err(ProjectGraphError::AlreadyCarried { .. })), "a component it carries: {twice:?}");
        let intention = made.id();
        trx.commit().await?;

        let title = "Readers keep their place".to_string();
        assert_eq!(listed(&alpha).await?, vec![(intention, title, person)], "alpha lists it");
        assert_eq!(listed(&beta).await?, vec![], "beta does not");
        // A second one of alpha's, which a read by the first one's id must not give.
        let other = intentions::create(&alpha, person, "Builds stay under a minute", "A minute.".into(), None).await?;
        (intention, other.0.id(), person)
    };

    // The same file as a second node, which holds nothing in memory from the first.
    let ctx = node_on(&path).await?;
    let alpha = ProjectGraph::open(ctx.clone(), alpha_uuid).await?;
    let beta = ProjectGraph::open(ctx, beta_uuid).await?;
    let title = "Readers keep their place".to_string();
    assert_eq!(listed(&alpha).await?, vec![(intention, title.clone(), person)]);
    assert_eq!(listed(&beta).await?, vec![]);
    let every: BTreeSet<EntityId> = alpha.all::<Whole>().await?.iter().map(|(p, _)| p.id()).collect();
    assert_eq!(every, BTreeSet::from([intention, other]), "every intention of alpha's");
    assert!(beta.all::<Whole>().await?.is_empty());

    // Read by its id: each id reads its own record, through every view the read names.
    let (p, (i, c)): Whole = alpha.get(intention).await?;
    assert_eq!(
        (p.id(), i.description()?.as_str(), c.created()?.unix_millis()),
        (intention, "When I come back, the list is where I left it.", 1_700_000_000_000)
    );
    let (p, (i, _)): Whole = alpha.get(other).await?;
    assert_eq!((p.id(), i.title()?.as_str()), (other, "Builds stay under a minute"));
    let refused = beta.get::<Whole>(intention).await.map(|_| ()).expect_err("alpha's record");
    assert!(
        matches!(refused, ProjectGraphError::InAnotherProject { record, .. } if record == intention),
        "{refused:?}"
    );
    match beta.follow::<(PlacementView, IntentionView)>(intention).await? {
        Followed::Held { project: Whose::Other(p), found: (_, i), .. } => {
            assert_eq!((p.name.as_str(), i.title()?), ("alpha", title))
        }
        other => panic!("alpha's intention, followed from beta: {other:?}"),
    }
    Ok(())
}

/// A record must carry every component a read names to be found by it: the quotation of an
/// intention's words, placed in alpha as the intention is, carries no `Intention`, so that no list
/// of intentions holds it, no intention is found by its id, and followed as one it is not held.
#[tokio::test]
async fn a_record_that_lacks_a_component_a_read_names_is_not_listed_found_or_held_by_that_read() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let ctx = node_on(&dir.path().join("fwd.sqlite")).await?;
    let alpha = ProjectGraph::ensure(ctx, uuid::Uuid::new_v4(), "alpha").await?;
    let ines = ops::ensure_principal(&alpha, "ines", "Ines", PrincipalKind::Human, None).await?;
    let it = intentions::create(&alpha, ines, "Readers keep their place", "The list stays.".into(), None).await?;
    let quotation = intentions::joined_to(&alpha, it.0.id()).await?[0];

    let placed: BTreeSet<EntityId> = alpha.all::<PlacementView>().await?.iter().map(|p| p.id()).collect();
    assert_eq!(placed, BTreeSet::from([it.0.id(), quotation]), "both are records of alpha's");
    let intentions: Vec<EntityId> = alpha.all::<Whole>().await?.iter().map(|(p, _)| p.id()).collect();
    assert_eq!(intentions, [it.0.id()]);
    assert_eq!(alpha.get::<PlacementView>(quotation).await?.id(), quotation);
    assert!(not_found(alpha.get::<Whole>(quotation).await), "it carries no `Intention`");
    assert_eq!(alpha.follow::<Whole>(quotation).await?, Followed::NotHeld);
    Ok(())
}

/// A component other than the one that names the project is changed through the view that names
/// it, and in the record's own project alone. An edit aimed at another project's record is refused
/// before anything is staged, and its transaction, dropped as a command's is when it returns the
/// refusal, writes nothing: not the record it had made, nor its changes to two components of a
/// record of its own project.
#[tokio::test]
async fn an_edit_through_the_view_of_another_projects_record_is_refused_and_its_transaction_writes_nothing(
) -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("fwd.sqlite");
    let (alpha_uuid, beta_uuid) = (uuid::Uuid::new_v4(), uuid::Uuid::new_v4());
    let (ours, written, theirs, never_made) = {
        let ctx = node_on(&path).await?;
        let alpha = ProjectGraph::ensure(ctx.clone(), alpha_uuid, "alpha").await?;
        let beta = ProjectGraph::ensure(ctx, beta_uuid, "beta").await?;
        let ines = ops::ensure_principal(&alpha, "ines", "Ines", PrincipalKind::Human, None).await?;
        let omar = ops::ensure_principal(&beta, "omar", "Omar", PrincipalKind::Human, None).await?;
        let ours = intentions::create(&alpha, ines, "Readers keep their place", "The list stays.".into(), None).await?;
        let theirs = intentions::create(&beta, omar, "Builds stay under a minute", "A minute.".into(), None).await?;
        let written = ours.1 .1.created()?.unix_millis();

        let trx = alpha.begin();
        let made = trx.create_placed(&Intention { title: "Never written".into(), description: String::new() }).await?;
        let never_made = made.id();
        trx.edit_part::<Intention>(&ours.0).await?.title()?.set(&"Retitled".to_string())?;
        trx.edit_part::<Created>(&ours.0).await?.created()?.set(&Timestamp::from_unix_millis(1))?;
        let refused = trx.edit_part::<Intention>(&theirs.0).await.map(|_| ()).expect_err("beta's record");
        assert!(
            matches!(refused, ProjectGraphError::OfAnotherProject { record, project }
                if record == theirs.0.id() && project == beta.record()),
            "{refused:?}"
        );
        drop(trx);
        (ours.0.id(), written, theirs.0.id(), never_made)
    };

    // The same file as a second node: what the store holds, and nothing a transaction staged.
    let ctx = node_on(&path).await?;
    let alpha = ProjectGraph::open(ctx.clone(), alpha_uuid).await?;
    let beta = ProjectGraph::open(ctx, beta_uuid).await?;
    let held: Vec<Whole> = alpha.all().await?;
    let [(placement, (intention, created))] = &held[..] else { panic!("alpha's one intention: {}", held.len()) };
    assert_eq!(placement.id(), ours);
    assert_eq!(intention.title()?, "Readers keep their place");
    assert_eq!(created.created()?.unix_millis(), written, "when it was written down, as it was");
    assert_eq!(alpha.follow::<PlacementView>(never_made).await?, Followed::NotHeld);
    let (_, (intention, _)): Whole = beta.get(theirs).await?;
    assert_eq!(intention.title()?, "Builds stay under a minute");
    Ok(())
}

/// A component of a model this suite declares, which no store holds before a test asks for it.
mod unheld {
    use ankurah::Component;
    use serde::{Deserialize, Serialize};

    #[derive(Component, Debug, Clone, Serialize, Deserialize)]
    #[component(no_ffi)]
    pub struct Shelved {
        pub shelf: String,
    }
}

/// A node that has read a record through the view that names its project alone changes another of
/// its components through that view, and none the record does not carry: an intention still open
/// carries no `Closed`, which is not there to change, and no component of a model the store has
/// never held, which is refused in the same way.
#[tokio::test]
async fn a_node_that_read_a_record_by_its_placement_alone_changes_a_component_it_carries_and_no_other() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("fwd.sqlite");
    let uuid = uuid::Uuid::new_v4();
    let intention = {
        let alpha = ProjectGraph::ensure(node_on(&path).await?, uuid, "alpha").await?;
        let ines = ops::ensure_principal(&alpha, "ines", "Ines", PrincipalKind::Human, None).await?;
        intentions::create(&alpha, ines, "Readers keep their place", "The list stays.".into(), None).await?.0.id()
    };

    // The same file as a second node, which reads the intention by its placement and nothing else.
    let alpha = ProjectGraph::open(node_on(&path).await?, uuid).await?;
    let placement: PlacementView = alpha.get(intention).await?;
    let trx = alpha.begin();
    trx.edit_part::<Intention>(&placement).await?.title()?.set(&"Readers keep their places".to_string())?;
    let open = trx.edit_part::<Closed>(&placement).await.map(|_| ()).expect_err("it is still open");
    let unheard_of = trx.edit_part::<unheld::Shelved>(&placement).await.map(|_| ()).expect_err("nothing carries it");
    for absent in [open, unheard_of] {
        assert!(
            matches!(&absent, ProjectGraphError::Retrieval(e) if matches!(**e, RetrievalError::MissingComponent { .. })),
            "{absent:?}"
        );
    }
    trx.commit().await?;
    let (_, (read, _)): Whole = alpha.get(intention).await?;
    assert_eq!(read.title()?, "Readers keep their places");
    Ok(())
}

/// The ids of the records `query` holds now.
fn held(query: &LiveQuery<Whole>) -> BTreeSet<EntityId> {
    query.peek().iter().map(|(placement, _)| placement.id()).collect()
}

/// The titles of the intentions `query` holds now.
fn titles(query: &LiveQuery<Whole>) -> Result<BTreeSet<String>> {
    Ok(query.peek().iter().map(|(_, (intention, _))| intention.title()).collect::<Result<_, _>>()?)
}

/// The two live reads a page keeps, of its project's records and of the records it names by their
/// ids wherever they are, over a record of several components: each holds a record through every
/// view the read names, the project's holds its own project's alone, a selection over it among
/// them, and gains a record made after it was opened, and the one by ids hears a record it holds
/// change.
#[tokio::test]
async fn a_projects_live_query_and_a_live_read_by_ids_hold_a_record_through_each_of_its_views() -> Result<()> {
    let node = durable::open(SqliteStorageEngine::open_in_memory().await?).await?;
    let ctx = node.context_async(DEFAULT_CONTEXT).await?;
    let alpha = ProjectGraph::ensure(ctx.clone(), uuid::Uuid::new_v4(), "alpha").await?;
    let beta = ProjectGraph::ensure(ctx, uuid::Uuid::new_v4(), "beta").await?;
    let ines = ops::ensure_principal(&alpha, "ines", "Ines", PrincipalKind::Human, None).await?;
    let omar = ops::ensure_principal(&beta, "omar", "Omar", PrincipalKind::Human, None).await?;
    let ours = intentions::create(&alpha, ines, "Readers keep their place", "The list stays.".into(), None).await?;
    let theirs = intentions::create(&beta, omar, "Builds stay under a minute", "A minute.".into(), None).await?;
    let (ours, their_id) = (ours.0.id(), theirs.0.id());
    let nothing = EntityId::from_bytes([7; 32]);

    let project = alpha.query_all::<Whole>()?;
    let selected = alpha.query::<Whole>("title = 'Readers keep their place'")?;
    let selecting_betas = alpha.query::<Whole>("title = 'Builds stay under a minute'")?;
    let named = alpha.follow_live::<Whole>(&BTreeSet::from([their_id, nothing]))?;
    for query in [&project, &selected, &selecting_betas, named.live()] {
        query.wait_initialized().await?;
    }
    assert_eq!(held(&project), BTreeSet::from([ours]), "alpha's intention, and not beta's");
    assert_eq!(held(&selected), BTreeSet::from([ours]));
    assert_eq!(held(&selecting_betas), BTreeSet::new(), "the selection matches beta's, which is not alpha's");
    assert_eq!(
        held(named.live()),
        BTreeSet::from([their_id]),
        "beta's, named by its id; an id the node lacks is absent"
    );
    assert_eq!(titles(named.live())?, BTreeSet::from(["Builds stay under a minute".to_string()]));

    // Made in alpha after the reads were opened: the project's query gains it, and the selection
    // does not.
    let later = intentions::create(&alpha, ines, "Lists load at once", String::new(), None).await?.0.id();
    assert_eq!(held(&project), BTreeSet::from([ours, later]));
    assert_eq!(held(&selected), BTreeSet::from([ours]));
    // Reworded in beta: the read that names it is told that its record changed. What the read holds
    // would show the new title without that, since a view reads its record as it is now.
    let (tx, mut changed) = mpsc::unbounded_channel();
    let _hearing = named.live().subscribe(move |changes: ChangeSet<Whole>| {
        for (placement, _) in changes.updated() {
            let _ = tx.send(placement.id());
        }
    });
    intentions::reword(&beta, omar, &theirs, Some("Builds stay under two minutes"), None, None, None).await?;
    // The minute only detects a change that never comes.
    let heard = tokio::time::timeout(Duration::from_secs(60), changed.recv()).await?;
    assert_eq!(heard, Some(their_id));
    assert_eq!(titles(named.live())?, BTreeSet::from(["Builds stay under two minutes".to_string()]));

    // Given other ids, the read holds their records alone.
    named.follow_ids(&BTreeSet::from([ours]))?;
    named.live().wait_initialized().await?;
    assert_eq!(held(named.live()), BTreeSet::from([ours]));
    Ok(())
}

/// An intention no project placed, as another application of the Commons' models may write one
/// into the node, is no record of fwd's: a reference to it is one that cannot be followed here,
/// not a read that fails, beside one that fwd placed, which is followed.
#[tokio::test]
async fn an_intention_no_project_placed_is_a_reference_that_cannot_be_followed() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let ctx = node_on(&dir.path().join("fwd.sqlite")).await?;
    let alpha = ProjectGraph::ensure(ctx.clone(), uuid::Uuid::new_v4(), "alpha").await?;
    let person = ops::ensure_principal(&alpha, "ines", "Ines", PrincipalKind::Human, None).await?;
    let placed = intentions::create(&alpha, person, "Readers keep their place", String::new(), None).await?.0.id();
    let trx = ctx.begin();
    let unplaced =
        trx.create(&Intention { title: "Builds stay under a minute".into(), description: String::new() }).await?.id();
    trx.commit().await?;
    assert!(matches!(ops::reference(&alpha, placed).await?, ops::Reference::Followed { .. }));
    assert_eq!(ops::reference(&alpha, unplaced).await?, ops::Reference::NotFollowed);
    Ok(())
}
