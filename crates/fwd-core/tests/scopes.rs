//! A scope, one record of fwd's `Scope` and the Commons' `Title`: it is found with its title by each
//! of the five reads a record of several components has, whatever it leaves out; it prints the keys
//! it printed while its title was a field of its own; it is made, and its title changed, in its own
//! project alone; and its lists have an order of their own, since a read promises none. How a scope's
//! fields are made and edited under the rules of the command line is tested in `ops.rs`.

#[path = "common/two.rs"]
mod two;
#[path = "common/untitled.rs"]
mod untitled;

use ankurah::changes::ChangeSet;
use ankurah::error::RetrievalError;
use ankurah::property::{Json, PropertyAccessError};
use ankurah::signals::{Peek, Subscribe};
use ankurah::{EntityId, LiveQuery, Ref, View};
use ankurah_commons::records::{Title, TitleView};
use anyhow::Result;
use fwd_core::model::{Project, Scope, ScopeStatus, ScopeView};
use fwd_core::ops::{self, CreateScope};
use fwd_core::project_graph::{Followed, ProjectGraph, ProjectGraphError, Whose};
use serde_json::json;
use std::collections::BTreeSet;
use std::time::Duration;
use tokio::sync::mpsc;
use two::two;

/// A scope as a read takes it whole.
type Whole = (ScopeView, TitleView);

/// A scope planned under `title`, with no intention and no repository, and so with no start and no
/// end: every value it may leave out left out.
fn bare(title: &str) -> CreateScope {
    CreateScope { title: title.into(), status: ScopeStatus::Planned, ..Default::default() }
}

/// A scope as one creation makes it: in `project`, titled `title`, made by `person` at `at`.
fn scope_of(project: Ref<Project>, title: &str, person: EntityId, at: i64) -> (Scope, Title) {
    let scope = Scope {
        project,
        status: ScopeStatus::Active,
        intention: String::new(),
        context: Json::new(json!({})),
        started: Some(at),
        ended: None,
        created_by: Ref::new(person),
        created: at,
    };
    (scope, Title { title: title.into() })
}

/// The id and the title of each scope of `scopes`, in their order.
fn named(scopes: &[Whole]) -> Result<Vec<(EntityId, String)>> {
    scopes.iter().map(|(s, title)| Ok((s.id(), title.title()?))).collect()
}

/// The id and the title of each scope `query` holds now.
fn held(query: &LiveQuery<Whole>) -> Result<BTreeSet<(EntityId, String)>> {
    Ok(named(&query.peek())?.into_iter().collect())
}

/// A scope that leaves out all it may is found with its title by the five reads: listed in its
/// project alone, whole and by a selection, read by its id, followed from another project, held by
/// its project's live query, and held by the live read of the records another project's page names,
/// which hears its title change and gives the scope up once the page no longer names it. As many
/// scopes are found by fwd's own component as by the whole read.
#[tokio::test]
async fn a_scope_is_found_with_its_title_by_the_five_reads_whatever_it_leaves_out() -> Result<()> {
    let t = two().await?;
    let id = ops::create_scope(&t.alpha, t.ines, bare("Replication")).await?;
    let theirs = ops::create_scope(&t.beta, t.omar, bare("Hosting")).await?;
    let ours = BTreeSet::from([(id, "Replication".to_string())]);

    assert_eq!(BTreeSet::from_iter(named(&t.alpha.all::<Whole>().await?)?), ours, "listed");
    assert_eq!(t.alpha.all::<ScopeView>().await?.len(), 1, "as many as fwd's own component finds");
    let selected: Vec<Whole> = t.alpha.fetch("status = 'planned' AND title = 'Replication'").await?;
    assert_eq!(BTreeSet::from_iter(named(&selected)?), ours, "selected by a value of each component");
    let (scope, title): Whole = t.alpha.get(id).await?;
    assert_eq!((scope.id(), title.title()?.as_str()), (id, "Replication"), "read by its id");
    assert_eq!((scope.started()?, scope.ended()?), (None, None));
    match t.beta.follow::<Whole>(id).await? {
        Followed::Held { record, project: Whose::Other(project), found: (_, title) } => {
            assert_eq!((record, project.name.as_str(), title.title()?), (id, "alpha", "Replication".into()))
        }
        other => panic!("alpha's scope, followed from beta: {other:?}"),
    }

    let project = t.alpha.query_all::<Whole>()?;
    let page = t.beta.follow_live::<Whole>(&BTreeSet::from([id]))?;
    for query in [&project, page.live()] {
        query.wait_initialized().await?;
        assert_eq!(held(query)?, ours);
    }
    // A view reads its record as it is now, so what the read holds would show the new title without
    // the change that has a page draw it again.
    let (tx, mut changed) = mpsc::unbounded_channel();
    let _hearing = page.live().subscribe(move |changes: ChangeSet<Whole>| {
        for (scope, _) in changes.updated() {
            let _ = tx.send(scope.id());
        }
    });
    ops::rename_scope(&t.alpha, id, "Replicas").await?;
    // The minute only detects a change that never comes.
    assert_eq!(tokio::time::timeout(Duration::from_secs(60), changed.recv()).await?, Some(id));
    assert_eq!(held(page.live())?, BTreeSet::from([(id, "Replicas".to_string())]));
    page.follow_ids(&BTreeSet::from([theirs]))?;
    page.live().wait_initialized().await?;
    assert_eq!(held(page.live())?, BTreeSet::from([(theirs, "Hosting".to_string())]), "no longer named");
    Ok(())
}

/// A record that holds a scope's id names the scope by its title, wherever the scope is.
#[tokio::test]
async fn a_reference_to_a_scope_names_it_by_its_title() -> Result<()> {
    let t = two().await?;
    let id = ops::create_scope(&t.alpha, t.ines, bare("Replication")).await?;
    assert_eq!(ops::describe(&t.alpha, id).await?, Some((ops::Kind::Scope, "Replication".to_string())));
    assert_eq!(ops::describe(&t.beta, id).await?, Some((ops::Kind::Scope, "Replication in alpha".to_string())));
    Ok(())
}

/// What the command line prints of a scope has the keys it had while the title was the scope's own
/// field, `title` among them.
#[tokio::test]
async fn a_scope_prints_its_title_beside_its_other_fields() -> Result<()> {
    let t = two().await?;
    let id = ops::create_scope(&t.alpha, t.ines, bare("Replication")).await?;
    let printed = ops::json_of_scope(&t.alpha.get(id).await?)?;
    let created = printed["created"].clone();
    assert!(created.is_i64());
    let expected = json!({
        "id": id.to_base64(),
        "title": "Replication",
        "status": "planned",
        "intention": "",
        "context": {"repo": null, "branches": []},
        "branches": [],
        "started": null,
        "ended": null,
        "created_by": t.ines.to_base64(),
        "created": created,
    });
    assert_eq!(printed, expected);
    Ok(())
}

/// A scope is made in the transaction's project alone, and its title changed there alone. A creation
/// that names another project makes nothing, and an edit of the title of another project's scope is
/// refused before anything is staged; the transaction, dropped as a command's is when it returns the
/// refusal, leaves neither the scope it had made nor its changes to both components of another.
#[tokio::test]
async fn a_scope_is_made_and_retitled_in_its_own_project_alone_and_a_dropped_transaction_leaves_nothing() -> Result<()>
{
    let t = two().await?;
    let ours = ops::create_scope(&t.alpha, t.ines, bare("Replication")).await?;
    let theirs = ops::create_scope(&t.beta, t.omar, bare("Hosting")).await?;
    let (our_scope, their_scope): (ScopeView, ScopeView) = (t.alpha.get(ours).await?, t.beta.get(theirs).await?);

    let trx = t.alpha.begin();
    let misplaced = trx.create(&scope_of(t.beta.project(), "Search", t.ines, 1)).await.map(|_| ());
    assert!(matches!(misplaced, Err(ProjectGraphError::OtherProject { .. })), "{misplaced:?}");
    let never_made = trx.create(&scope_of(trx.project(), "Search", t.ines, 1)).await?.0.id();
    trx.edit_part::<Title>(&our_scope).await?.title()?.set(&"Replicas".to_string())?;
    trx.edit(&our_scope)?.status()?.set(&ScopeStatus::Active)?;
    let refused = trx.edit_part::<Title>(&their_scope).await.map(|_| ());
    assert!(
        matches!(refused, Err(ProjectGraphError::OfAnotherProject { record, .. }) if record == theirs),
        "{refused:?}"
    );
    drop(trx);

    let of = async |graph: &ProjectGraph| named(&graph.all::<Whole>().await?);
    assert_eq!(of(&t.alpha).await?, [(ours, "Replication".to_string())]);
    assert_eq!(of(&t.beta).await?, [(theirs, "Hosting".to_string())]);
    assert_eq!(t.alpha.get::<ScopeView>(ours).await?.status()?, ScopeStatus::Planned);
    assert_eq!(t.alpha.follow::<ScopeView>(never_made).await?, Followed::NotHeld);
    let read = t.alpha.get::<Whole>(never_made).await;
    assert!(
        matches!(&read, Err(ProjectGraphError::Retrieval(e)) if matches!(**e, RetrievalError::EntityNotFound(_))),
        "{read:?}"
    );
    Ok(())
}

/// Scopes are listed the one made first first, and two made at the same moment by their ids,
/// whatever order a read gave them in; and so the refusal of a title several scopes share lists them.
#[tokio::test]
async fn scopes_are_listed_oldest_first_and_by_id_where_two_were_made_at_the_same_moment() -> Result<()> {
    let t = two().await?;
    let mut ids = Vec::new();
    for _ in 0..4 {
        ids.push(ops::create_scope(&t.alpha, t.ines, bare("Replication")).await?);
    }
    // The two with the greatest ids are the oldest, made at the same moment, and the one with the
    // least the youngest: no order of the ids alone, and no reversal of it, is the list's.
    ids.sort();
    let trx = t.alpha.begin();
    for (id, at) in ids.iter().zip([30, 20, 10, 10]) {
        trx.edit(&t.alpha.get::<ScopeView>(*id).await?)?.created()?.set(&at)?;
    }
    trx.commit().await?;
    let expected = [ids[2], ids[3], ids[1], ids[0]];

    let read: Vec<Whole> = t.alpha.all().await?;
    let reversed: Vec<Whole> = read.iter().rev().cloned().collect();
    for given in [read, reversed] {
        let listed: Vec<EntityId> = ops::scopes_oldest_first(given).iter().map(|(s, _)| s.id()).collect();
        assert_eq!(listed, expected);
    }
    let refused = ops::resolve_scope(&t.alpha, "replication").await.unwrap_err().to_string();
    let starts = expected.map(|id| id.to_base64()[..8].to_string()).join(", ");
    assert_eq!(
        refused,
        format!("4 scopes have the title `replication` ({starts}); give one's id or its first characters")
    );
    Ok(())
}

/// A name that fits no scope may be the title that does not read, so the answer is that read's error, not
/// that no scope has it; every other scope is named by its title all the same, and the one whose title
/// does not read by its id.
#[tokio::test]
async fn a_scope_whose_title_does_not_read_is_named_by_its_id_and_hides_no_other_scope() -> Result<()> {
    let t = two().await?;
    let spec = CreateScope { intention: "One log.".into(), ..bare("Replication") };
    let replication = ops::create_scope(&t.alpha, t.ines, spec).await?;
    let trx = t.node.begin();
    let scope = t.alpha.get::<ScopeView>(replication).await?.to_model()?;
    let unread = trx.create(&(scope, untitled::Title {})).await?.0.id();
    trx.commit().await?;

    assert_eq!(ops::resolve_scope(&t.alpha, "replication").await?, replication);
    assert_eq!(ops::resolve_scope(&t.alpha, &unread.to_base64()).await?, unread);
    let refused = ops::resolve_scope(&t.alpha, "Cloud Hosting").await.unwrap_err();
    assert!(refused.is::<PropertyAccessError>(), "{refused:?}");
    let refused = ops::resolve_scope(&t.beta, "Cloud Hosting").await.unwrap_err().to_string();
    assert_eq!(refused, "no scope has the title `Cloud Hosting` or an id starting with it", "beta reads each title");
    Ok(())
}
