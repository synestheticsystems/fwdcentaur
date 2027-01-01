//! What each of two people on one node lists, reads, hears and changes: what is theirs, and nothing of the
//! other's.

use super::*;
use crate::ops::CreateTask;
use ankurah::changes::ChangeSet;
use ankurah::signals::{Subscribe, SubscriptionGuard};
use ankurah::LiveQuery;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};

/// How long a test waits for a live query before it fails as one that never told.
const NEVER: std::time::Duration = std::time::Duration::from_secs(60);

/// Two people on `shared`, each with a project and its work.
async fn two_people(shared: &SharedNode) -> Result<[Person; 2]> {
    let checkout = Checkout::make()?;
    Ok([shared.with_a_project("ada", &checkout).await?, shared.with_a_project("ines", &checkout).await?])
}

/// The ids of the records that `ctx` lists as `C`, of whichever project.
async fn listed_as<C: Component>(ctx: &Context) -> Result<BTreeSet<EntityId>> {
    Ok(ctx.fetch::<C>(selecting(Predicate::True)).await?.iter().map(View::id).collect())
}

/// Fails unless `person` lists some records as `C`, all of them among `theirs`.
async fn lists_their_own_alone<C: Component>(person: &Person, theirs: &BTreeSet<EntityId>) -> Result<()> {
    let listed = listed_as::<C>(&person.ctx).await?;
    let kind = C::descriptor().name;
    assert!(!listed.is_empty(), "they list none of their own as {kind}");
    assert!(listed.is_subset(theirs), "as {kind} they list {:?}", listed.difference(theirs));
    Ok(())
}

/// Each of two people lists every record that is theirs and none of the other's, whatever kind they ask
/// for and however wide; does not open the other's project; and is refused each of the other's records by
/// its id, which its owner reads by it.
#[tokio::test]
async fn each_person_lists_and_reads_what_is_theirs_and_nothing_of_the_others() -> Result<()> {
    let shared = SharedNode::in_memory(&policy()).await?;
    let [ada, ines] = two_people(&shared).await?;

    for (me, other) in [(&ada, &ines), (&ines, &ada)] {
        let (mine, theirs) = (shared.records_of(me.id).await?, shared.records_of(other.id).await?);
        assert!(mine.is_disjoint(&theirs));

        assert_eq!(listed_as::<Ownership>(&me.ctx).await?, mine, "every record of theirs, and no more");
        lists_their_own_alone::<identity::Principal>(me, &mine).await?;
        lists_their_own_alone::<Project>(me, &mine).await?;
        lists_their_own_alone::<Principal>(me, &mine).await?;
        lists_their_own_alone::<Task>(me, &mine).await?;
        lists_their_own_alone::<Relation>(me, &mine).await?;
        lists_their_own_alone::<CodeAnchor>(me, &mine).await?;
        lists_their_own_alone::<Notification>(me, &mine).await?;
        lists_their_own_alone::<Scope>(me, &mine).await?;
        lists_their_own_alone::<Decision>(me, &mine).await?;
        lists_their_own_alone::<SessionConversation>(me, &mine).await?;
        lists_their_own_alone::<ActiveHour>(me, &mine).await?;
        lists_their_own_alone::<Placement>(me, &mine).await?;
        lists_their_own_alone::<Memory>(me, &mine).await?;
        lists_their_own_alone::<Message>(me, &mine).await?;
        lists_their_own_alone::<Intention>(me, &mine).await?;
        lists_their_own_alone::<Title>(me, &mine).await?;

        // By a selection that names the other's project or record.
        let id = other.task.to_base64();
        assert_eq!(other.graph.ids_in_every_project::<TaskView>(&id, &[]).await?, [(other.task, other.graph.record())]);
        assert_eq!(me.graph.ids_in_every_project::<TaskView>(&id, &[]).await?, []);
        assert_eq!(ids(&other.graph.all::<TaskView>().await?), [other.task]);
        assert_eq!(ids(&me.reaching_into(other).all::<TaskView>().await?), []);
        assert_eq!(ProjectGraph::open(other.ctx.clone(), other.uuid).await?.record(), other.graph.record());
        let opened = ProjectGraph::open(me.ctx.clone(), other.uuid).await.map(|graph| graph.record());
        assert!(matches!(opened, Err(ProjectGraphError::NotHosted(uuid)) if uuid == other.uuid), "{opened:?}");

        // By its id.
        for record in theirs {
            other.ctx.get::<Ownership>(record).await?;
            refused(me.ctx.get::<Ownership>(record).await.map_err(Into::into), "a record by its id");
        }
        refused(me.graph.get::<TaskView>(other.task).await, "a task, through one's own project");
        refused(me.reaching_into(other).get::<TaskView>(other.task).await, "a task, through its own");
        other.graph.get::<TaskView>(other.task).await?;
    }
    Ok(())
}

fn ids(records: &[impl View]) -> Vec<EntityId> {
    records.iter().map(View::id).collect()
}

/// A live query and every record it has told of.
struct Listening {
    query: LiveQuery<TaskView>,
    told: BTreeSet<EntityId>,
    telling: UnboundedReceiver<BTreeSet<EntityId>>,
    _guard: SubscriptionGuard,
}

impl Listening {
    /// Listens to `query`, once it has given what it finds at first.
    async fn to(query: LiveQuery<TaskView>) -> Result<Listening> {
        let (tell, telling) = unbounded_channel();
        let guard = query.subscribe(move |changes: ChangeSet<TaskView>| {
            // The test may be over.
            let _ = tell.send(changes.changes.iter().map(|change| change.entity().id()).collect());
        });
        query.wait_initialized().await?;
        let told = query.ids().into_iter().collect();
        Ok(Listening { query, told, telling, _guard: guard })
    }

    /// Waits until the query has told of `record`.
    async fn until(&mut self, record: EntityId) {
        while !self.told.contains(&record) {
            let next = tokio::time::timeout(NEVER, self.telling.recv()).await;
            self.told.extend(next.expect("the live query never told of the record").expect("it is open"));
        }
    }

    /// Everything the query has told of, or holds.
    fn told(&mut self) -> BTreeSet<EntityId> {
        while let Ok(more) = self.telling.try_recv() {
            self.told.extend(more);
        }
        self.told.extend(self.query.ids());
        self.told.clone()
    }
}

/// A live query that a person has open hears of what they write, and of nothing that the other makes or
/// changes meanwhile, though it asks for every task of the node, for the other's project's, or for the
/// other's own task by its id. The other's queries, open beside it, hear of each.
#[tokio::test]
async fn a_live_query_open_while_another_person_writes_hears_nothing_of_it() -> Result<()> {
    let shared = SharedNode::in_memory(&policy()).await?;
    let [ada, ines] = two_people(&shared).await?;

    for (me, other) in [(&ada, &ines), (&ines, &ada)] {
        let mut all = Listening::to(NodeGraph::new(me.ctx.clone()).query_all()?).await?;
        let mut in_their_project = Listening::to(me.reaching_into(other).query_all()?.into()).await?;
        let mut by_id = Listening::to(me.graph.query_followed(other.task)?).await?;
        let mut others_all = Listening::to(NodeGraph::new(other.ctx.clone()).query_all()?).await?;
        let mut others_by_id = Listening::to(other.graph.query_followed(other.task)?).await?;
        others_by_id.told.clear();

        let before = all.told();
        let by = other.graph.all::<PrincipalView>().await?[0].id();
        let theirs = CreateTask { title: "Written while the other listens".into(), ..Default::default() };
        let theirs = ops::create_task(&other.graph, by, theirs).await?;
        ops::start(&other.graph, by, other.task, None).await?;
        others_all.until(theirs).await;
        others_by_id.until(other.task).await;

        // Their own record, made after the other's, shows that the query was listening.
        let by = me.graph.all::<PrincipalView>().await?[0].id();
        let mine = CreateTask { title: "Written by the one who listens".into(), ..Default::default() };
        let mine = ops::create_task(&me.graph, by, mine).await?;
        all.until(mine).await;

        assert_eq!(all.told(), &before | &BTreeSet::from([mine]));
        assert_eq!(in_their_project.told(), BTreeSet::new());
        assert_eq!(by_id.told(), BTreeSet::new());
    }
    Ok(())
}

/// Each person changes a record of theirs. The other, who holds it as its owner's context read it, is
/// refused it by the policy: as an edit in its own project, as a principal to bind, and as a record to take for
/// themselves. A move into their own project is refused before the policy is asked, since the record belongs to
/// another than that project does. Nothing of the refused writes is there afterwards.
#[tokio::test]
async fn each_person_changes_their_own_record_and_is_refused_the_others() -> Result<()> {
    let shared = SharedNode::in_memory(&policy()).await?;
    let [ada, ines] = two_people(&shared).await?;

    for (me, other) in [(&ada, &ines), (&ines, &ada)] {
        let task: TaskView = other.graph.get(other.task).await?;
        let principal = other.graph.all::<PrincipalView>().await?.remove(0);
        let ownership = other.ctx.get::<Ownership>(other.task).await?;
        let before = shared.holds().await?;

        let trx = me.reaching_into(other).begin();
        refused(trx.edit(&task).map(|_| ()), "an edit of another's task");
        trx.commit().await?;
        let trx = me.graph.begin();
        let taken = trx.take_in(&task).await.map(|_| ()).expect_err("another's task moved into one's own project");
        assert!(matches!(taken, ProjectGraphError::NotItsProjectsOwner { record } if record == task.id()), "{taken:?}");
        refused(trx.rebind_of_any_project(&principal, "mine"), "a change to another's principal");
        trx.commit().await?;
        let trx = me.ctx.begin();
        refused(ownership.edit(&trx).map(|_| ()).map_err(Into::into), "taking another's task for one's own");
        trx.commit().await?;
        assert_eq!(shared.holds().await?, before, "nothing of it is there");

        // The same acts by the record's owner.
        let trx = other.graph.begin();
        trx.edit(&task)?.needs_review()?.set(&true)?;
        trx.take_in(&task).await?;
        trx.rebind_of_any_project(&principal, "theirs")?;
        trx.commit().await?;
        let trx = other.ctx.begin();
        ownership.edit(&trx)?.owner()?.set(&Ref::new(other.id))?;
        trx.commit().await?;
        let changed = shared.root.get::<Task>(other.task).await?;
        assert!(changed.needs_review()?);
        assert_eq!(shared.root.get::<Principal>(principal.id()).await?.subject()?.as_deref(), Some("theirs"));
    }
    Ok(())
}

/// A person cannot give a record of theirs to another, though they may change it: the policy looks at whose
/// the record would be as well as at whose it is, and nothing is written.
#[tokio::test]
async fn a_person_is_refused_giving_a_record_of_theirs_away() -> Result<()> {
    let shared = SharedNode::in_memory(&policy()).await?;
    let [ada, ines] = two_people(&shared).await?;
    let ownership = ada.ctx.get::<Ownership>(ada.task).await?;
    let before = shared.holds().await?;

    let trx = ada.ctx.begin();
    ownership.edit(&trx)?.owner()?.set(&Ref::new(ines.id))?;
    refused(trx.commit().await.map_err(Into::into), "a record of one's own given to another");
    assert_eq!(shared.holds().await?, before);
    assert_eq!(owner_of(&shared.root, &shared.root.get::<Task>(ada.task).await?)?, Some(ada.id));
    Ok(())
}

/// A record made in the other's project is refused, whether the graph has still to read whom the project
/// belongs to, which it is not given, or knows it; and the project's owner makes one there. Nothing of the
/// refused records is there afterwards.
#[tokio::test]
async fn a_person_makes_a_record_in_their_own_project_and_none_in_the_others() -> Result<()> {
    let shared = SharedNode::in_memory(&policy()).await?;
    let [ada, ines] = two_people(&shared).await?;

    for (me, other) in [(&ada, &ines), (&ines, &ada)] {
        let before = shared.holds().await?;
        let knowing = ProjectGraph::bound(me.ctx.clone(), other.graph.record(), Owner::person(other.id));
        for (graph, which) in [(me.reaching_into(other), "not knowing the owner"), (knowing, "knowing the owner")] {
            let trx = graph.begin();
            refused(trx.create(&Placement { project: trx.project() }).await.map(|_| ()), which);
        }
        assert_eq!(shared.holds().await?, before, "nothing of it is there");

        let made = make_one_in(&other.graph).await?;
        assert_eq!(owner_of(&shared.root, &shared.root.get::<Placement>(made.id()).await?)?, Some(other.id));
    }
    Ok(())
}

/// Once the store is closed and opened again under the same policy, each person signs in anew, reads every
/// record of theirs and none of the other's, and goes on writing.
#[test]
fn each_person_still_reads_their_own_alone_once_the_store_is_opened_again() -> Result<()> {
    // A runtime of its own for each opening, on one thread: with the first ends everything that ran on its
    // node, so that nothing the node had at hand is left to the second.
    fn on_one_thread<T>(opening: impl std::future::Future<Output = Result<T>>) -> Result<T> {
        tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(opening)
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("fwd.sqlite");

    let (people, held) = on_one_thread(async {
        let shared = SharedNode::open(SqliteStorageEngine::open(&path).await?, &policy()).await?;
        let [ada, ines] = two_people(&shared).await?;
        let mut people = Vec::new();
        for person in [&ada, &ines] {
            people.push((person.id, person.uuid, person.task, shared.records_of(person.id).await?));
        }
        Ok((people, shared.holds().await?))
    })?;

    on_one_thread(async {
        let shared = SharedNode::open(SqliteStorageEngine::open(&path).await?, &policy()).await?;
        assert_eq!(shared.holds().await?, held, "the store holds what it held");
        for (me, other) in [(&people[0], &people[1]), (&people[1], &people[0])] {
            let (id, uuid, task, mine) = me;
            let (_, others_uuid, _, theirs) = other;
            let ctx = shared.signed_in(*id, Role::Person).await?;
            assert_eq!(&listed_as::<Ownership>(&ctx).await?, mine);
            for record in theirs {
                refused(ctx.get::<Ownership>(*record).await.map_err(Into::into), "a record by its id");
            }
            let opened = ProjectGraph::open(ctx.clone(), *others_uuid).await.map(|_| ());
            assert!(matches!(opened, Err(ProjectGraphError::NotHosted(_))), "{opened:?}");

            let graph = ProjectGraph::open(ctx, *uuid).await?;
            assert_eq!(ids(&graph.all::<TaskView>().await?), [*task]);
            let made = make_one_in(&graph).await?;
            assert_eq!(owner_of(&shared.root, &shared.root.get::<Placement>(made.id()).await?)?, Some(*id));
        }
        Ok(())
    })
}
