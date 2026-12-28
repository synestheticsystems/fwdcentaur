//! A record of several components through its project's graph (`fwd_core::project_graph`,
//! `record`), shown on an intention, which is built on the Commons' components and placed in its
//! project by fwd's `Placement`: one creation makes it whole, by one event, as it makes a
//! quotation, a repository, a scope, a decision, a task and a message, and none makes a record of
//! another project; the reads that serve a record of one component list it in its project alone,
//! read it by its id and follow it from another project, through its placement and its other
//! components, and none of them finds a record that lacks a component the read names; a second node
//! of the same SQLite store reads it, and changes a component it has not read through the view that
//! names the project, and none the record does not carry; a change aimed at another project's record
//! is refused, and nothing of its transaction is written, as is one aimed at a record that leaves
//! the project while the change waits; the two live reads a page keeps hold it through each of its
//! views; and one no project placed is no record of fwd's. That each read finds an intention
//! whatever it leaves out is tested in `intention_reads.rs`.

// What this suite shares with intention_reads.rs: an intention read whole.
#[path = "common/whole.rs"]
mod whole;

use ankurah::changes::ChangeSet;
use ankurah::error::{MutationError, RetrievalError};
use ankurah::signals::{Peek, Subscribe};
use ankurah::{policy::DEFAULT_CONTEXT, property::Ref, Context, EntityId, LiveQuery, View};
use ankurah_commons::cognition::Intention;
use ankurah_commons::property::Timestamp;
use ankurah_commons::records::{Closed, Created, Description, Title, TitleView};
use ankurah_storage_sqlite::SqliteStorageEngine;
use anyhow::Result;
use fwd_core::anchoring::git;
use fwd_core::durable;
use fwd_core::intentions;
use fwd_core::memories::{self, Actor, NewMemory};
use fwd_core::model::{MessagePriority, Placement, PlacementView, PrincipalKind, Project, TaskView};
use fwd_core::ops::{self, CreateDecision, CreateScope, CreateTask, MessageContext};
use fwd_core::project::Paths;
use fwd_core::project_graph::{Followed, ProjectGraph, ProjectGraphError, Whose};
use fwd_core::rules::{DecisionMove, Verb};
use fwd_core::task_move::{self, Destination, MoveLock};
use fwd_core::working_set::Holder;
use std::collections::BTreeSet;
use std::future::{poll_fn, Future};
use std::path::Path;
use std::pin::pin;
use std::task::Poll;
use std::time::Duration;
use tokio::sync::mpsc;
use whole::{held, Whole};

/// A context on a durable node over the SQLite file at `path`, made new when it does not exist.
async fn node_on(path: &Path) -> Result<Context> {
    let node = durable::open(SqliteStorageEngine::open(path).await?).await?;
    Ok(node.context_async(DEFAULT_CONTEXT).await?)
}

/// An intention whole, as one creation makes it: in `project`, titled `title`, described by `words`
/// and written down by `person` at `at`.
fn intention_of(
    project: Ref<Project>,
    title: &str,
    words: &str,
    person: EntityId,
    at: i64,
) -> (Placement, Intention, Title, Description, Created) {
    (
        Placement { project },
        Intention {},
        Title { title: title.into() },
        Description { description: words.into() },
        Created { created: Timestamp::from_unix_millis(at), by: Ref::new(person) },
    )
}

/// What `graph` lists of the intentions titled "Readers keep their place": each one's id, title and
/// who wrote it down.
async fn listed(graph: &ProjectGraph) -> Result<Vec<(EntityId, String, EntityId)>> {
    let listed: Vec<Whole> = graph.fetch("title = 'Readers keep their place'").await?;
    listed.iter().map(|(p, (_, title, _, c))| Ok((p.id(), title.title()?, c.by()?.id()?))).collect()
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
        let words = "When I come back, the list is where I left it.";
        let whole = intention_of(trx.project(), "Readers keep their place", words, person, 1_700_000_000_000);
        let (made, ..) = trx.create(&whole).await?;
        let twice = made.add_components(Created { created: whole.4.created, by: Ref::new(agent) }).await.map(|_| ());
        assert!(matches!(twice, Err(MutationError::DuplicateComponent(_))), "a component it carries: {twice:?}");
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
    let (p, (_, _, words, created)): Whole = alpha.get(intention).await?;
    assert_eq!(
        (p.id(), words.description()?.as_str(), created.created()?.unix_millis()),
        (intention, "When I come back, the list is where I left it.", 1_700_000_000_000)
    );
    let (p, (_, its_title, ..)): Whole = alpha.get(other).await?;
    assert_eq!((p.id(), its_title.title()?.as_str()), (other, "Builds stay under a minute"));
    let refused = beta.get::<Whole>(intention).await.map(|_| ()).expect_err("alpha's record");
    assert!(
        matches!(refused, ProjectGraphError::InAnotherProject { record, .. } if record == intention),
        "{refused:?}"
    );
    match beta.follow::<(PlacementView, TitleView)>(intention).await? {
        Followed::Held { project: Whose::Other(p), found: (_, its_title), .. } => {
            assert_eq!((p.name.as_str(), its_title.title()?), ("alpha", title))
        }
        other => panic!("alpha's intention, followed from beta: {other:?}"),
    }
    Ok(())
}

/// The event and the memberships the store at `path` holds of the record `id`: how many events made
/// and changed it, and how many components it carries.
fn events_and_components(path: &Path, id: EntityId) -> Result<(i64, i64)> {
    let store = rusqlite::Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let count = |table: &str| {
        let counting = format!(r#"SELECT count(*) FROM "{table}" WHERE "entity_id" = ?"#);
        store.query_row(&counting, [id.to_base64()], |row| row.get(0))
    };
    Ok((count("_ankurah_event")?, count("_ankurah_entity_model")?))
}

/// Each maker of a record of several components makes it by one event, which carries them all: an
/// intention its five; a quotation of its recorder's own words three, and one of someone else's
/// words an `Attribution` beside them; a memory its six; a repository its two; a scope and a decision
/// each its two; and a task its seven. A component given after a record's id was asked for would be in a
/// second event, an update of the record.
#[tokio::test]
async fn each_maker_makes_its_record_by_one_event_that_carries_every_component() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("fwd.sqlite");
    let alpha = ProjectGraph::ensure(node_on(&path).await?, uuid::Uuid::new_v4(), "alpha").await?;
    let ines = ops::ensure_principal(&alpha, "ines", "Ines", PrincipalKind::Human, None).await?;
    let tide = ops::ensure_principal(&alpha, "impl-tide", "impl-tide", PrincipalKind::Agent, None).await?;
    let own = intentions::create(&alpha, ines, "Readers keep their place", "The list stays.".into(), None).await?;
    let hers = intentions::create(&alpha, tide, "Builds stay under a minute", "A minute.".into(), Some(ines)).await?;
    let checkout = dir.path().join("simulator");
    std::fs::create_dir(&checkout)?;
    git(&checkout, &["init", "-q"])?;
    git(&checkout, &["remote", "add", "origin", "git@example.com:acme/simulator.git"])?;
    let repository = ops::ensure_repo(&alpha, &checkout).await?;
    let scope = ops::create_scope(&alpha, ines, CreateScope { title: "Reading".into(), ..Default::default() }).await?;
    let ruling = CreateDecision { title: "Lists load whole".into(), ..Default::default() };
    let decision = ops::create_decision(&alpha, ines, ruling).await?;

    for (record, components) in [(&own, 3), (&hers, 4)] {
        assert_eq!(events_and_components(&path, record.0.id())?, (1, 5), "an intention");
        let [quotation] = intentions::joined_to(&alpha, record.0.id()).await?[..] else { panic!("one quotation") };
        assert_eq!(events_and_components(&path, quotation)?, (1, components), "a quotation");
    }
    let writer = Actor::read(&alpha, tide, Holder::Principal(tide)).await?;
    let new = NewMemory { title: "The list keeps its place by id", why: "a reader lost its place", description: "" };
    let memory = memories::create(&alpha, &writer, new).await?.memory;
    assert_eq!(events_and_components(&path, memory.0.id())?, (1, 6), "a memory");
    assert_eq!(events_and_components(&path, repository)?, (1, 2), "a repository");
    assert_eq!(events_and_components(&path, scope)?, (1, 2), "a scope");
    assert_eq!(events_and_components(&path, decision)?, (1, 2), "a decision");
    let task =
        ops::create_task(&alpha, ines, CreateTask { title: "Cap the backoff".into(), ..Default::default() }).await?;
    assert_eq!(events_and_components(&path, task)?, (1, 7), "a task");
    Ok(())
}

/// A creation whose first component names another project is refused before anything is made: the
/// transaction it was asked of, committed all the same, writes what else it made and nothing of it.
#[tokio::test]
async fn a_creation_that_names_another_project_is_refused_and_makes_nothing() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let ctx = node_on(&dir.path().join("fwd.sqlite")).await?;
    let alpha = ProjectGraph::ensure(ctx.clone(), uuid::Uuid::new_v4(), "alpha").await?;
    let beta = ProjectGraph::ensure(ctx, uuid::Uuid::new_v4(), "beta").await?;
    let ines = ops::ensure_principal(&alpha, "ines", "Ines", PrincipalKind::Human, None).await?;

    let trx = alpha.begin();
    let misplaced = intention_of(beta.project(), "Builds stay under a minute", "", ines, 1);
    let refused = trx.create(&misplaced).await.map(|_| ()).expect_err("beta's");
    assert!(
        matches!(refused, ProjectGraphError::OtherProject { named, bound }
            if named == beta.record() && bound == alpha.record()),
        "{refused:?}"
    );
    let ours = trx.create(&intention_of(trx.project(), "Readers keep their place", "", ines, 1)).await?.0.id();
    trx.commit().await?;
    let placed: Vec<EntityId> = alpha.all::<PlacementView>().await?.iter().map(|p| p.id()).collect();
    assert_eq!(placed, [ours]);
    assert!(beta.all::<PlacementView>().await?.is_empty());
    Ok(())
}

/// A record of another project is refused as that project's only where the read finds which project
/// it is in: a task names its own itself and carries no `Placement`, so beta's task, its id given
/// where an intention is read, is no record there, as alpha's own task is none.
#[tokio::test]
async fn a_task_read_as_an_intention_is_not_found_whichever_project_it_is_in() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let ctx = node_on(&dir.path().join("fwd.sqlite")).await?;
    let alpha = ProjectGraph::ensure(ctx.clone(), uuid::Uuid::new_v4(), "alpha").await?;
    let beta = ProjectGraph::ensure(ctx, uuid::Uuid::new_v4(), "beta").await?;
    for graph in [&alpha, &beta] {
        let person = ops::ensure_principal(graph, "ines", "Ines", PrincipalKind::Human, None).await?;
        let made = CreateTask { title: "Retry on disconnect".into(), ..Default::default() };
        let task = ops::create_task(graph, person, made).await?;
        let read = alpha.get::<Whole>(task).await;
        assert!(not_found(read), "a task has no `Placement`");
        assert_eq!(graph.get::<TaskView>(task).await?.id(), task, "it is a task all the same");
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
        let written = ours.1 .3.created()?.unix_millis();

        let trx = alpha.begin();
        let never_made = trx.create(&intention_of(trx.project(), "Never written", "", ines, 1)).await?.0.id();
        trx.edit_part::<Title>(&ours.0).await?.title()?.set(&"Retitled".to_string())?;
        trx.edit_part::<Created>(&ours.0).await?.created()?.set(&Timestamp::from_unix_millis(1))?;
        let refused = trx.edit_part::<Title>(&theirs.0).await.map(|_| ()).expect_err("beta's record");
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
    let [(placement, (_, title, _, created))] = &held[..] else { panic!("alpha's one intention: {}", held.len()) };
    assert_eq!(placement.id(), ours);
    assert_eq!(title.title()?, "Readers keep their place");
    assert_eq!(created.created()?.unix_millis(), written, "when it was written down, as it was");
    assert_eq!(alpha.follow::<PlacementView>(never_made).await?, Followed::NotHeld);
    let (_, (_, title, ..)): Whole = beta.get(theirs).await?;
    assert_eq!(title.title()?, "Builds stay under a minute");
    Ok(())
}

/// A component this suite declares, which no store has held or bound before a test asks for it.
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
/// carries no `Closed`, which is not there to change, nor a component the node has never bound,
/// which is bound for the edit and refused in the same way.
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
    trx.edit_part::<Title>(&placement).await?.title()?.set(&"Readers keep their places".to_string())?;
    let open = trx.edit_part::<Closed>(&placement).await.map(|_| ()).expect_err("it is still open");
    let unheard_of = trx.edit_part::<unheld::Shelved>(&placement).await.map(|_| ()).expect_err("nothing carries it");
    for absent in [open, unheard_of] {
        assert!(
            matches!(&absent, ProjectGraphError::Retrieval(e) if matches!(**e, RetrievalError::MissingComponent { .. })),
            "{absent:?}"
        );
    }
    trx.commit().await?;
    let (_, (_, title, ..)): Whole = alpha.get(intention).await?;
    assert_eq!(title.title()?, "Readers keep their places");
    Ok(())
}

/// The first change of a component the node has never bound waits while it is bound. A record that
/// another writer moves to beta meanwhile is refused as beta's: whose it is, is looked at after the
/// wait. The store is a file, since one in memory has a single connection, which the waiting change
/// holds.
#[tokio::test]
async fn a_record_that_leaves_the_project_while_a_change_of_it_waits_is_refused() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let ctx = node_on(&dir.path().join("fwd.sqlite")).await?;
    let alpha = ProjectGraph::ensure(ctx.clone(), uuid::Uuid::new_v4(), "alpha").await?;
    let beta = ProjectGraph::ensure(ctx.clone(), uuid::Uuid::new_v4(), "beta").await?;
    let ines = ops::ensure_principal(&alpha, "ines", "Ines", PrincipalKind::Human, None).await?;
    let (placement, _) =
        intentions::create(&alpha, ines, "Readers keep their place", "The list stays.".into(), None).await?;

    let trx = alpha.begin();
    let mut change = pin!(trx.edit_part::<unheld::Shelved>(&placement));
    let begun = poll_fn(|cx| Poll::Ready(change.as_mut().poll(cx).is_pending())).await;
    assert!(begun, "the change did not wait for the component");
    let moving = ctx.begin();
    moving.edit::<Placement>(placement.entity())?.project()?.set(&beta.project())?;
    moving.commit().await?;

    let refused = change.await.map(|_| ()).expect_err("beta's record");
    assert!(
        matches!(refused, ProjectGraphError::OfAnotherProject { record, project }
            if record == placement.id() && project == beta.record()),
        "{refused:?}"
    );
    Ok(())
}

/// The titles of the intentions `query` holds now.
fn titles(query: &LiveQuery<Whole>) -> Result<BTreeSet<String>> {
    Ok(query.peek().iter().map(|(_, (_, title, ..))| title.title()).collect::<Result<_, _>>()?)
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

/// An intention no project placed, as another application of the Commons' components may write one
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
    let (_, intention, title, description, created) =
        intention_of(alpha.project(), "Builds stay under a minute", "", person, 1);
    let unplaced = trx.create(&(intention, title, description, created)).await?.0.id();
    trx.commit().await?;
    assert!(matches!(ops::reference(&alpha, placed).await?, ops::Reference::Followed { .. }));
    assert_eq!(ops::reference(&alpha, unplaced).await?, ops::Reference::NotFollowed);
    Ok(())
}

/// Each of the four that make a message makes it by one event, which carries its four components,
/// whatever its text names: a post, the comment that says why a task moved, a hold's among them, the one
/// that says why a decision moved, and the one that says a task moved to another project.
#[tokio::test]
async fn each_maker_of_a_message_makes_it_by_one_event_that_carries_its_four_components() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("fwd.sqlite");
    let ctx = node_on(&path).await?;
    let alpha = ProjectGraph::ensure(ctx.clone(), uuid::Uuid::new_v4(), "alpha").await?;
    ProjectGraph::ensure(ctx, uuid::Uuid::new_v4(), "beta").await?;
    let ines = ops::ensure_principal(&alpha, "ines", "Ines", PrincipalKind::Human, None).await?;
    let task = CreateTask { title: "Cap the backoff".into(), ..Default::default() };
    let task = ops::create_task(&alpha, ines, task).await?;
    let ruling = CreateDecision { title: "Cap retries at 30s".into(), propose: true, ..Default::default() };
    let ruling = ops::create_decision(&alpha, ines, ruling).await?;

    let on_task = MessageContext { task_id: Some(task), ..Default::default() };
    ops::post_message(&alpha, ines, "@ines looks at it", MessagePriority::Next, on_task).await?;
    ops::hold(&alpha, ines, task, "waits for @ines").await?;
    ops::transition(&alpha, ines, task, Verb::Cancel, Some("@ines dropped it")).await?;
    ops::move_decision(&alpha, ines, ruling, DecisionMove::Reject, "@ines wants no cap").await?;
    let on_the_task = ops::messages_about(&alpha, "task", task).await?;
    let on_the_ruling = ops::messages_about(&alpha, "decision", ruling).await?;
    assert_eq!(
        (on_the_task.len(), on_the_ruling.len()),
        (3, 1),
        "the post, the hold's, the cancellation's; the ruling's"
    );
    for (comment, _) in on_the_task.iter().chain(&on_the_ruling) {
        assert_eq!(events_and_components(&path, comment.id())?, (1, 4));
    }

    let paths = Paths { runtime_dir: dir.path().join("run"), data_dir: dir.path().join("data") };
    paths.ensure()?;
    let lock = MoveLock::take(&paths, || panic!("no other move holds the lock")).await?;
    let beta = Destination::named(&alpha, "beta", None).await?;
    let moved = task_move::place(&alpha, &[task], beta, lock).await?.make(&alpha, ines, Some("@ines asked")).await?;
    let comment = moved[0].comment.expect("the move's comment");
    assert_eq!(events_and_components(&path, comment)?, (1, 4), "the move's to another project");
    Ok(())
}
