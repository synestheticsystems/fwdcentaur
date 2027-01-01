//! As which principal a person signed in to the node acts in a project of theirs.

use super::*;
use crate::{ops, signed_in};
use std::future::{poll_fn, Future};
use std::pin::pin;
use std::task::Poll;

/// A project made for a person has their principal in it from the first, which carries the id of their record
/// as its sign-in and belongs to them; whoever asks for the principal then, whatever handle and name they give,
/// finds that one and makes no other.
#[tokio::test]
async fn a_project_made_for_a_person_has_their_principal() -> Result<()> {
    let shared = SharedNode::in_memory(&policy()).await?;
    let ada = shared.new_person("ada").await?;
    let ctx = shared.signed_in(ada, Role::Person).await?;
    let uuid = Uuid::new_v4();
    ProjectGraph::create_owned(ctx.clone(), uuid, "alpha", ada, "ada", "Ada Lovelace").await?;

    let graph = ProjectGraph::open(ctx, uuid).await?;
    let sign_in = ada.to_base64();
    let made = signed_in::principal(&graph, &sign_in).await?.expect("it is there");
    assert_eq!((made.handle()?, made.display_name()?), ("ada".into(), "Ada Lovelace".into()));
    assert_eq!((made.kind()?, made.active()?, made.member()?), (PrincipalKind::Human, true, Some(false)));
    assert_eq!(owner_of(&shared.root, &shared.root.get::<Principal>(made.id()).await?)?, Some(ada));

    let again = signed_in::ensure_principal(&graph, &sign_in, "ada-l", "A. Lovelace").await?;
    assert_eq!(again.id(), made.id());
    assert_eq!(ops::principals(&graph).await?.len(), 1);
    Ok(())
}

/// What `making` comes to; none where it had to wait more than `waits` times, and was dropped.
async fn cut_off<F: Future>(making: F, mut waits: usize) -> Option<F::Output> {
    let mut making = pin!(making);
    poll_fn(|cx| match making.as_mut().poll(cx) {
        Poll::Ready(made) => Poll::Ready(Some(made)),
        Poll::Pending if waits == 0 => Poll::Ready(None),
        Poll::Pending => {
            waits -= 1;
            Poll::Pending
        }
    })
    .await
}

/// A project is never there without its person's principal, wherever the making of it is cut off, as a server
/// drops what it does for a request whose connection closes. What was cut off may still have been written
/// after, so the store is read once a project is made whole. It is one in a file, since a store in memory has
/// one connection, which what was cut off may still hold.
#[tokio::test]
async fn a_project_whose_making_is_cut_off_is_there_with_its_principal_or_not_at_all() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let store = SqliteStorageEngine::open(dir.path().join("fwd.sqlite")).await?;
    let shared = SharedNode::open(store, &policy()).await?;
    let ada = shared.new_person("ada").await?;
    let ctx = shared.signed_in(ada, Role::Person).await?;

    let mut waits = 0;
    let made = |waits| {
        let making = ProjectGraph::create_owned(ctx.clone(), Uuid::new_v4(), "alpha", ada, "ada", "Ada");
        cut_off(making, waits)
    };
    while made(waits).await.transpose()?.is_none() {
        // Not at each of its waits, of which there are some hundred.
        waits += 7;
    }
    assert!(waits > 0, "nothing was cut off");

    let projects = shared.root.fetch::<Project>(selecting(Predicate::True)).await?;
    let principals = shared.root.fetch::<Principal>(selecting(Predicate::True)).await?;
    let projects: BTreeSet<_> = projects.iter().map(View::id).collect();
    let with_one = principals.iter().map(|p| p.project_id()).collect::<Result<Vec<_>, _>>()?;
    assert_eq!(with_one.len(), projects.len());
    assert_eq!(BTreeSet::from_iter(with_one), projects);
    Ok(())
}
