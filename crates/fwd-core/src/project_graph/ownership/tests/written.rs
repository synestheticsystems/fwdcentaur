//! What a transaction holds its records to at its commit, whatever was done to them by the borrows that the
//! graph gave out: the project they were written in, and its owner.

use super::*;
use ankurah::component::MutableBorrow;
use ankurah::property::backend::LWWBackend;
use ankurah::{PropertyId, Value};

/// A person's project, another person's, and one of no one's, on one node.
struct Projects {
    ctx: Context,
    adas: ProjectGraph,
    iness: ProjectGraph,
    no_ones: ProjectGraph,
}

const ADA: u8 = 7;
const INES: u8 = 8;

async fn projects() -> Result<Projects> {
    let ctx = root().await?;
    let adas = ProjectGraph::create_owned(ctx.clone(), Uuid::new_v4(), "ada's", person(ADA)).await?;
    let iness = ProjectGraph::create_owned(ctx.clone(), Uuid::new_v4(), "ines's", person(INES)).await?;
    let no_ones = ProjectGraph::ensure(ctx.clone(), Uuid::new_v4(), "no one's").await?;
    Ok(Projects { ctx, adas, iness, no_ones })
}

impl Projects {
    /// Every placed record of the node, with the events it now ends in: a record more, or one changed, makes
    /// this another value.
    async fn placed(&self) -> Result<BTreeSet<(EntityId, String)>> {
        let every = self.ctx.fetch::<Placement>(selecting(Predicate::True)).await?;
        Ok(every.iter().map(|p| (p.id(), format!("{:?}", p.entity().head()))).collect())
    }
}

/// Makes `new` the owner in the `Ownership` that the record of `placed` carries, past every operation.
fn give_to(placed: &MutableBorrow<'_, PlacementMut>, new: EntityId) -> Result<()> {
    let owner = Ownership::descriptor().properties[0].explicit_id.expect("the Commons' build has it");
    placed.entity().get_backend::<LWWBackend>()?.set(PropertyId::EntityId(owner), Some(Value::Ref(new)));
    Ok(())
}

/// A record begun in a project of no one's and then named into a person's, and one begun in one person's and
/// named into another's, end the transaction: nothing of it is written, the untouched record beside it
/// neither. The first would belong to no one in the person's project, or, where it is given the `Ownership`
/// too, belong to them from its second event alone; the second would belong to one person in the other's.
#[tokio::test]
async fn a_record_named_into_another_project_after_it_was_begun_is_not_written() -> Result<()> {
    let projects = projects().await?;
    let Projects { adas, iness, no_ones, .. } = &projects;
    let before = projects.placed().await?;

    for (begun_in, named_into, given) in
        [(no_ones, adas, None), (no_ones, adas, Some(ADA)), (adas, iness, None), (adas, no_ones, None)]
    {
        let trx = begun_in.begin();
        trx.create(&Placement { project: trx.project() }).await?;
        let made = trx.create(&Placement { project: trx.project() }).await?;
        made.project()?.set(&named_into.project())?;
        if let Some(owner) = given {
            made.add_components(Ownership { owner: Ref::new(person(owner)) }).await?;
        }
        let refused = trx.commit().await.expect_err("it names another project");
        assert!(
            matches!(refused, ProjectGraphError::OtherProject { named, bound }
                if named == named_into.record() && bound == begun_in.record()),
            "{refused:?}"
        );
        assert_eq!(projects.placed().await?, before);
    }
    Ok(())
}

/// A record made in a project of no one's whose id was asked for, which ends its first event, and that is
/// given `Ownership` after, is not written; nor is one made in a person's project that was given to another.
#[tokio::test]
async fn a_record_whose_owner_is_not_its_projects_is_not_written() -> Result<()> {
    let projects = projects().await?;
    let before = projects.placed().await?;

    let trx = projects.no_ones.begin();
    let made = trx.create(&Placement { project: trx.project() }).await?;
    let late = made.id();
    made.add_components(Ownership { owner: Ref::new(person(ADA)) }).await?;
    let refused = trx.commit().await.expect_err("it belongs to someone in a project of no one's");
    assert!(matches!(refused, ProjectGraphError::NotItsProjectsOwner { record } if record == late), "{refused:?}");

    let trx = projects.adas.begin();
    let made = trx.create(&Placement { project: trx.project() }).await?;
    give_to(&made, person(INES))?;
    let given = made.id();
    let refused = trx.commit().await.expect_err("it belongs to another than its project does");
    assert!(matches!(refused, ProjectGraphError::NotItsProjectsOwner { record } if record == given), "{refused:?}");

    assert_eq!(projects.placed().await?, before);
    Ok(())
}

/// A record that is there already is held to its project and its owner as it is changed, also through a graph
/// that has not asked for its project's owner: a change of either ends the transaction, and another change
/// is written and leaves both.
#[tokio::test]
async fn a_change_leaves_a_record_its_project_and_its_owner() -> Result<()> {
    let projects = projects().await?;
    let Projects { ctx, adas, iness, no_ones } = &projects;

    for (graph, elsewhere, owner) in [(adas, iness, Some(person(ADA))), (no_ones, adas, None)] {
        let record = make_one_in(graph).await?;
        let graph = iness.graph_of_project(&listed(graph));
        let before = projects.placed().await?;

        let trx = graph.begin();
        trx.edit(&record)?.project()?.set(&elsewhere.project())?;
        let refused = trx.commit().await.expect_err("it names another project");
        assert!(matches!(refused, ProjectGraphError::OtherProject { .. }), "{refused:?}");

        let trx = graph.begin();
        let changed = trx.edit(&record)?;
        match owner {
            Some(_) => give_to(&changed, person(INES))?,
            None => drop(changed.add_components(Ownership { owner: Ref::new(person(INES)) }).await?),
        }
        let refused = trx.commit().await.expect_err("it belongs to another");
        assert!(
            matches!(refused, ProjectGraphError::NotItsProjectsOwner { record: named } if named == record.id()),
            "{refused:?}"
        );
        assert_eq!(projects.placed().await?, before);

        let trx = graph.begin();
        trx.edit(&record)?.add_components(Title { title: "Retry on disconnect".into() }).await?;
        trx.commit().await?;
        let record = graph.get::<PlacementView>(record.id()).await?;
        assert_eq!(ctx.get::<Title>(record.id()).await?.title()?, "Retry on disconnect");
        assert_eq!((record.project_id()?, owner_of(ctx, &record)?), (graph.record(), owner));
    }
    Ok(())
}

/// A record is taken into another project of its owner's, or from one of no one's into another, and keeps its
/// owner; into a project that belongs to someone else, or to no one, or from no one's into a person's, it is
/// refused before anything is staged, and stays where it is.
#[tokio::test]
async fn a_record_moves_between_projects_of_one_owner_alone() -> Result<()> {
    let projects = projects().await?;
    let Projects { ctx, adas, iness, no_ones } = &projects;
    let adas_other = ProjectGraph::create_owned(ctx.clone(), Uuid::new_v4(), "ada's other", person(ADA)).await?;
    let no_ones_other = ProjectGraph::ensure(ctx.clone(), Uuid::new_v4(), "no one's other").await?;

    for (from, to, taken) in [
        (adas, &adas_other, true),
        (no_ones, &no_ones_other, true),
        (adas, iness, false),
        (adas, no_ones, false),
        (no_ones, adas, false),
    ] {
        let record = make_one_in(from).await?;
        let owner = owner_of(ctx, &record)?;
        // A graph that has not asked yet whom its project belongs to.
        let trx = from.graph_of_project(&listed(to)).begin();
        let moved = trx.take_in(&record).await.map(|_| ());
        if !taken {
            assert!(
                matches!(moved, Err(ProjectGraphError::NotItsProjectsOwner { record: named }) if named == record.id()),
                "{moved:?}"
            );
        }
        trx.commit().await?;
        let now = ctx.get::<Placement>(record.id()).await?;
        let project = if taken { to } else { from };
        assert_eq!((now.project_id()?, owner_of(ctx, &now)?), (project.record(), owner));
    }
    Ok(())
}

/// A person's project's record, as the `Ownership` it carries, is not there to change, and is as it was.
#[tokio::test]
async fn the_ownership_of_a_record_is_not_changed_through_the_graph() -> Result<()> {
    let projects = projects().await?;
    let record = make_one_in(&projects.adas).await?;
    let before = projects.placed().await?;
    let trx = projects.adas.begin();
    let refused = trx.edit_part::<Ownership>(&record).await.map(|_| ()).expect_err("whose it is");
    assert!(
        matches!(refused, ProjectGraphError::OwnershipIsTheProjects { record: named } if named == record.id()),
        "{refused:?}"
    );
    trx.commit().await?;
    assert_eq!(projects.placed().await?, before);
    Ok(())
}
