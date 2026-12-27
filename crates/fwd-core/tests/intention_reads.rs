//! An intention found whole (`intentions::IntentionParts`), whatever it leaves out, by each of the
//! five reads a record of several components has: a list of its project's, a read by its id, one
//! followed from another project, a live query, and the live read of the records a page names. A
//! read finds only the records that carry every component it names, and says nothing of the
//! others, so an intention made without one of them would be missing with no error: every maker
//! gives every component, an empty description's among them, and what only some intentions carry,
//! `Edited` and `Closed`, is in no whole read. A count over a store of every placed kind holds the
//! same of quotations, repositories and messages.

use ankurah::signals::Peek;
use ankurah::{policy::DEFAULT_CONTEXT, Context, EntityId, LiveQuery};
use ankurah_commons::cognition::IntentionView;
use ankurah_commons::git::RepositoryView;
use ankurah_commons::records::{ClosedView, EditedView};
use ankurah_commons::text::QuotationView;
use ankurah_storage_sqlite::SqliteStorageEngine;
use anyhow::Result;
use fwd_core::anchoring::git;
use fwd_core::durable;
use fwd_core::intentions::{self, IntentionParts, Quoted};
use fwd_core::messages::MessageParts;
use fwd_core::model::{MessageRouting, PlacementView, PrincipalKind};
use fwd_core::ops;
use fwd_core::project_graph::{Followed, ProjectGraph, RecordViews};
use std::collections::BTreeSet;

/// An intention as a read takes it whole: its placement beside the views every intention carries.
type Whole = (PlacementView, IntentionParts);

/// alpha, whose person Ines records its intentions, and beta, over one store in memory, and the node's
/// context, through which a test reads one component alone.
struct Two {
    node: Context,
    alpha: ProjectGraph,
    beta: ProjectGraph,
    ines: EntityId,
}

async fn two() -> Result<Two> {
    let node = durable::open(SqliteStorageEngine::open_in_memory().await?).await?;
    let ctx = node.context_async(DEFAULT_CONTEXT).await?;
    let alpha = ProjectGraph::ensure(ctx.clone(), uuid::Uuid::new_v4(), "alpha").await?;
    let beta = ProjectGraph::ensure(ctx.clone(), uuid::Uuid::new_v4(), "beta").await?;
    let ines = ops::ensure_principal(&alpha, "ines", "Ines", PrincipalKind::Human, None).await?;
    Ok(Two { node: ctx, alpha, beta, ines })
}

/// Three intentions of alpha's, each leaving out what the others have: one with no description,
/// reworded and ended; one never reworded, described and ended; and one still open, described and
/// reworded.
struct Three {
    undescribed: Whole,
    never_reworded: Whole,
    open: Whole,
}

impl Three {
    async fn made(Two { alpha, ines, .. }: &Two) -> Result<Three> {
        let made = async |title: &str, words: &str| intentions::create(alpha, *ines, title, words.into(), None).await;
        let undescribed = made("Lists load at once", "").await?;
        let never_reworded = made("Builds stay under a minute", "A minute.").await?;
        let open = made("Readers keep their place", "The list stays.").await?;
        for reworded in [&undescribed, &open] {
            let title = format!("{} again", reworded.1 .1.title()?);
            assert!(intentions::reword(alpha, *ines, reworded, Some(&title), None, None, None).await?);
        }
        for ended in [&undescribed, &never_reworded] {
            intentions::fulfil(alpha, *ines, ended, None, None, None).await?;
        }
        Ok(Three { undescribed, never_reworded, open })
    }

    fn each(&self) -> [&Whole; 3] {
        [&self.undescribed, &self.never_reworded, &self.open]
    }

    fn ids(&self) -> BTreeSet<EntityId> {
        self.each().map(|(placement, _)| placement.id()).into()
    }
}

/// The ids of the records `query` holds now, each held through every view the read names.
fn held(query: &LiveQuery<Whole>) -> BTreeSet<EntityId> {
    query.peek().iter().map(|(placement, _)| placement.id()).collect()
}

/// An intention with no description, one never reworded and one still open are each found by the
/// five reads: listed in their project, whole and by a selection, read by their ids, followed from
/// another project, held by their project's live query, and held by the live read of the records
/// another project's page names.
#[tokio::test]
async fn an_intention_is_found_by_the_five_reads_whatever_it_leaves_out() -> Result<()> {
    let t = two().await?;
    let three = Three::made(&t).await?;
    let (undescribed, never_reworded, open) = (&three.undescribed, &three.never_reworded, &three.open);
    assert_eq!(ops::text(undescribed.1 .2.description())?, "");
    assert!(t.alpha.component_of::<EditedView>(&never_reworded.0).await?.is_none());
    assert!(t.alpha.component_of::<ClosedView>(&open.0).await?.is_none());

    let listed: BTreeSet<EntityId> = t.alpha.all::<Whole>().await?.iter().map(|(p, _)| p.id()).collect();
    assert_eq!(listed, three.ids(), "listed");
    for (placement, (_, title, ..)) in three.each() {
        let (id, title) = (placement.id(), title.title()?);
        let selected: Vec<Whole> = t.alpha.fetch(format!("title = '{title}'").as_str()).await?;
        assert_eq!(selected.iter().map(|(p, _)| p.id()).collect::<Vec<_>>(), [id], "selected: {title}");
        let (_, (_, read, ..)): Whole = t.alpha.get(id).await?;
        assert_eq!(read.title()?, title, "read by its id");
        let followed = t.beta.follow::<Whole>(id).await?;
        assert!(matches!(followed, Followed::Held { record, .. } if record == id), "followed: {title}");
    }
    let project = t.alpha.query_all::<Whole>()?;
    project.wait_initialized().await?;
    assert_eq!(held(&project), three.ids(), "held by the project's live query");
    let named = t.beta.follow_live::<Whole>(&three.ids())?;
    named.live().wait_initialized().await?;
    assert_eq!(held(named.live()), three.ids(), "held by the live read of the records a page names");
    Ok(())
}

/// An intention's empty description, which reads as missing where it was made empty, is no
/// description to whoever rewords it, not a read that fails: given again empty it changes nothing,
/// and words given to it are its words, and taken out again they are none.
#[tokio::test]
async fn an_intention_with_no_description_is_given_one_and_has_it_taken_out() -> Result<()> {
    let t = two().await?;
    let it = intentions::create(&t.alpha, t.ines, "Lists load at once", String::new(), None).await?;
    let reworded = async |words: &str| intentions::reword(&t.alpha, t.ines, &it, None, Some(words), None, None).await;
    assert!(!reworded("").await?, "it had none");
    assert!(reworded("No spinner.").await?);
    assert_eq!(it.1 .2.description()?, "No spinner.");
    assert!(reworded("").await?);
    assert_eq!(ops::text(it.1 .2.description())?, "");
    Ok(())
}

/// How many of `graph`'s records the read `R` finds.
async fn found<R: RecordViews>(graph: &ProjectGraph) -> Result<usize> {
    Ok(graph.all::<R>().await?.len())
}

/// Every record of a placed kind carries every component of its kind: as many intentions are found
/// by the component that marks one, beside its placement, as by the intention's whole read, and so
/// with quotations and repositories; as many messages, the comments that say what was done to the
/// intentions, by fwd's own component alone, so that one with no placement would show; and the four
/// kinds are every record alpha placed.
#[tokio::test]
async fn as_many_records_of_a_placed_kind_are_found_by_what_marks_it_as_by_its_whole_read() -> Result<()> {
    let t = two().await?;
    Three::made(&t).await?;
    let checkouts = tempfile::tempdir()?;
    git(checkouts.path(), &["init", "-q"])?;
    git(checkouts.path(), &["remote", "add", "origin", "git@example.com:acme/simulator.git"])?;
    ops::ensure_repo(&t.alpha, checkouts.path()).await?;

    let marked = found::<(PlacementView, IntentionView)>(&t.alpha).await?;
    assert_eq!((marked, found::<Whole>(&t.alpha).await?), (3, 3), "intentions");
    let quotations = found::<(PlacementView, QuotationView)>(&t.alpha).await?;
    assert_eq!(quotations, found::<(PlacementView, Quoted)>(&t.alpha).await?, "quotations");
    let repositories = found::<(PlacementView, RepositoryView)>(&t.alpha).await?;
    let messages = t.node.fetch::<MessageRouting>("true").await?.len();
    assert_eq!(messages, found::<(PlacementView, MessageParts)>(&t.alpha).await?, "messages");
    assert_eq!((quotations, repositories, messages), (3, 1, 4));
    let placed = found::<PlacementView>(&t.alpha).await?;
    assert_eq!(placed, marked + quotations + repositories + messages, "every record placed");
    Ok(())
}
