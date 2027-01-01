//! A project's record in the daemon's store (`fwd_core::project_graph`): the daemon makes one per
//! project as it first hosts it, and finds that one again at every later start, with the name the
//! index gives; a client finds it by the project's UUID, and a UUID the store holds no record of is
//! refused. And the reads a project's graph makes beyond its own records: an id a record holds,
//! followed into whichever project its record is in, a message with no text among them; the
//! relations that touch a record, whichever project made them, which only that project changes; the
//! ids of every project, and the former ids that start with what someone types, which an id someone
//! types may name; a read of the project's own, its former ids that start with an id, which answers
//! on a store too large to read whole, with none of another project's; every record of one kind a
//! project holds, more than one read takes among them, in parts; and last, the record that an
//! id from before a renumbering names now, the project's own before another's, and none, by any read
//! and also on such a store, where no project keeps a former id.

// What this suite shares with others of the crate: a store too large to read whole.
mod common;

use ankurah::{policy::DEFAULT_CONTEXT, Context, EntityId};
use ankurah_storage_sqlite::{SqliteConnectionManager, SqliteStorageEngine};
use anyhow::Result;
use fwd_core::durable;
use fwd_core::model::Project;
use fwd_core::project_graph::{Followed, ProjectGraph, ProjectGraphError, RECORDS_PER_READ};
use std::sync::Mutex;

/// A context on a store in memory.
async fn store() -> Result<Context> {
    let node = durable::open(SqliteStorageEngine::open_in_memory().await?).await?;
    Ok(node.context_async(DEFAULT_CONTEXT).await?)
}

/// Every project record the store holds, by name.
async fn named(ctx: &Context) -> Result<Vec<String>> {
    let mut names =
        ctx.fetch::<Project>("uuid != ''").await?.iter().map(|p| p.name()).collect::<Result<Vec<_>, _>>()?;
    names.sort();
    Ok(names)
}

#[tokio::test]
async fn the_daemon_makes_one_record_per_project_and_finds_it_again_under_the_indexs_name() -> Result<()> {
    let ctx = store().await?;
    let uuid = uuid::Uuid::new_v4();
    let first = ProjectGraph::ensure(ctx.clone(), uuid, "fwdcentaur").await?;
    let again = ProjectGraph::ensure(ctx.clone(), uuid, "fwd centaur").await?;
    assert_eq!(first.project(), again.project(), "a later start finds the record the first made");
    assert_eq!(named(&ctx).await?, vec!["fwd centaur"], "one record, under the name the index has now");
    ProjectGraph::ensure(ctx.clone(), uuid::Uuid::new_v4(), "another").await?;
    assert_eq!(named(&ctx).await?, vec!["another", "fwd centaur"]);

    again.rename("fwd").await?;
    assert_eq!(named(&ctx).await?, vec!["another", "fwd"], "a rename while the daemon runs");
    Ok(())
}

#[tokio::test]
async fn a_client_finds_the_project_by_its_uuid_and_no_project_the_store_has_no_record_of() -> Result<()> {
    let ctx = store().await?;
    let uuid = uuid::Uuid::new_v4();
    let hosted = ProjectGraph::ensure(ctx.clone(), uuid, "fwdcentaur").await?;
    let opened = ProjectGraph::open(ctx.clone(), uuid).await?;
    assert_eq!(opened.project(), hosted.project());
    let unknown = uuid::Uuid::new_v4();
    let refused = ProjectGraph::open(ctx, unknown).await.map(|g| g.project()).expect_err("no record");
    assert!(matches!(refused, ProjectGraphError::NotHosted(id) if id == unknown), "{refused:?}");
    Ok(())
}

/// Two projects' graphs over one store in memory.
async fn two() -> Result<(ProjectGraph, ProjectGraph)> {
    let ctx = store().await?;
    let alpha = ProjectGraph::ensure(ctx.clone(), uuid::Uuid::new_v4(), "alpha").await?;
    let beta = ProjectGraph::ensure(ctx, uuid::Uuid::new_v4(), "beta").await?;
    Ok((alpha, beta))
}

/// A task of `graph`'s project, made by `by`, titled `title`.
async fn task(graph: &ProjectGraph, by: ankurah::EntityId, title: &str) -> Result<ankurah::EntityId> {
    fwd_core::ops::create_task(graph, by, fwd_core::ops::CreateTask { title: title.into(), ..Default::default() }).await
}

#[tokio::test]
async fn following_an_id_reads_its_record_in_whichever_project_with_that_projects_name() -> Result<()> {
    use ankurah_commons::records::TitleView;
    use fwd_core::model::{FormerId, PrincipalKind, TaskView};
    use fwd_core::project_graph::{Followed, Whose};
    let (alpha, beta) = two().await?;
    let person = fwd_core::ops::ensure_principal(&beta, "dnorman", "Daniel", PrincipalKind::Human, None).await?;
    let theirs = task(&beta, person, "Retry on disconnect").await?;
    let ours = task(&alpha, person, "Cap the retry delay").await?;

    match alpha.follow::<(TaskView, TitleView)>(theirs).await? {
        Followed::Held { record, project: Whose::Other(p), found: (_, title) } => {
            assert_eq!((record, p.name.as_str(), title.title()?), (theirs, "beta", "Retry on disconnect".into()));
        }
        other => panic!("beta's task, followed from alpha: {other:?}"),
    }
    assert!(matches!(alpha.follow::<TaskView>(ours).await?, Followed::Held { project: Whose::This, .. }));
    let nothing = EntityId::random();
    assert!(
        matches!(alpha.follow::<TaskView>(nothing).await?, Followed::NotHeld),
        "an id the node holds no record for"
    );
    assert!(matches!(alpha.follow::<TaskView>(person).await?, Followed::NotHeld), "a record of another component");

    // An id beta's task had before it was renumbered, which beta keeps, names the task it is now.
    let former = EntityId::random();
    let trx = beta.begin();
    trx.create(&FormerId { project: beta.project(), former: former.to_base64(), record: theirs }).await?;
    trx.commit().await?;
    assert!(matches!(alpha.follow::<TaskView>(former).await?, Followed::Held { record, .. } if record == theirs));
    assert!(matches!(alpha.follow_any(former).await?, Followed::Held { record, .. } if record == theirs));
    Ok(())
}

/// A message with no text, as `fwd comment <task> ""` posts one, reads as missing its text: what
/// names it is given a message of no words, not a read that fails.
#[tokio::test]
async fn a_message_with_no_text_is_followed_as_a_message_of_no_words() -> Result<()> {
    use fwd_core::model::{MessagePriority, MessageStatus, PrincipalKind};
    use fwd_core::ops::{self, MessageContext};
    use fwd_core::project_graph::{Followed, Referent};
    let (alpha, _) = two().await?;
    let person = ops::ensure_principal(&alpha, "dnorman", "Daniel", PrincipalKind::Human, None).await?;
    let about =
        MessageContext { task_id: Some(task(&alpha, person, "Cap the retry delay").await?), ..Default::default() };
    let message = ops::post_message(&alpha, person, "", MessagePriority::Next, about).await?;
    match alpha.follow_any(message).await? {
        Followed::Held { record, found: Referent::Message { words, status }, .. } => {
            assert_eq!((record, words.as_str(), status), (message, "", MessageStatus::Active));
        }
        other => panic!("the message, followed: {other:?}"),
    }
    Ok(())
}

#[tokio::test]
async fn a_records_relations_are_read_by_its_id_whichever_project_made_them_and_a_list_by_project() -> Result<()> {
    use fwd_core::model::{PrincipalKind, RelationKind, RelationView};
    use fwd_core::ops;
    use fwd_core::project_graph::ProjectGraphError;
    let (alpha, beta) = two().await?;
    let person = ops::ensure_principal(&alpha, "dnorman", "Daniel", PrincipalKind::Human, None).await?;
    let ours = task(&alpha, person, "Cap the retry delay").await?;
    let theirs = task(&beta, person, "Retry on disconnect").await?;
    let made_in_beta =
        ops::link(&beta, person, RelationKind::DependsOn, theirs, ours, None, false, serde_json::json!({})).await?;

    let to_ours = alpha.relations_to(ours, Some(RelationKind::DependsOn)).await?;
    assert_eq!(to_ours.iter().map(ankurah::View::id).collect::<Vec<_>>(), vec![made_in_beta]);
    assert_eq!(alpha.relations_from(theirs, None).await?.len(), 1, "read on beta's task through alpha's graph too");
    assert_eq!(alpha.relation(made_in_beta).await?.from_id()?, theirs);
    let listed: Vec<RelationView> = alpha.all().await?;
    assert!(listed.is_empty(), "alpha's list of relations holds those alpha made: {}", listed.len());
    assert_eq!(beta.all::<RelationView>().await?.len(), 1);

    // It is beta's record: beta's transactions change it, and alpha's refuse it.
    assert!(!alpha.owns(&to_ours[0]) && beta.owns(&to_ours[0]));
    let trx = alpha.begin();
    let refused = trx.edit(&to_ours[0]).map(|_| ()).expect_err("beta's relation");
    assert!(matches!(refused, ProjectGraphError::OfAnotherProject { record, .. } if record == made_in_beta));
    Ok(())
}

#[tokio::test]
async fn the_ids_a_typed_id_may_name_are_every_projects_with_their_project() -> Result<()> {
    use fwd_core::model::{PrincipalKind, TaskView};
    use fwd_core::project_graph::Whose;
    let (alpha, beta) = two().await?;
    let person = fwd_core::ops::ensure_principal(&alpha, "dnorman", "Daniel", PrincipalKind::Human, None).await?;
    let ours = task(&alpha, person, "Cap").await?;
    let theirs = task(&beta, person, "Retry").await?;
    let (alpha_record, beta_record) = (alpha.record(), beta.record());
    for (task, project) in [(ours, alpha_record), (theirs, beta_record)] {
        let found = alpha.ids_in_every_project::<TaskView>(&task.to_base64()[..6], &[]).await?;
        assert_eq!(found, vec![(task, project)]);
    }
    let named = alpha.projects_named(&[alpha_record, beta_record]).await?;
    assert_eq!(named[0], (alpha_record, Whose::This));
    assert!(matches!(&named[1], (record, Whose::Other(p)) if *record == beta_record && p.name == "beta"));
    Ok(())
}

/// The former ids a typed prefix may name are read as a range of their text, from the prefix to
/// the text whose last character comes after the prefix's, which holds exactly the former ids that
/// start with the prefix, in either project, whichever character of an id's alphabet the prefix ends
/// with: the store orders text by its bytes, where `-` comes before the digits, the digits before
/// the capitals, `_` after them and the small letters last.
#[tokio::test]
async fn the_former_ids_a_prefix_may_name_are_those_of_every_project_that_start_with_it() -> Result<()> {
    use fwd_core::model::FormerId;
    let (alpha, beta) = two().await?;
    let formers = [
        "Retry-a", "Retry_b", "Retryz", "RetryZ", "Retry9", "Retrz", "Retra", "RetrY", "Retr-", "Retr_", "Retr9x",
        "Retr0",
    ];
    for (i, former) in formers.iter().enumerate() {
        let graph = if i % 2 == 0 { &alpha } else { &beta };
        let trx = graph.begin();
        let kept = FormerId { project: graph.project(), former: former.to_string(), record: EntityId::random() };
        trx.create(&kept).await?;
        trx.commit().await?;
    }
    for (prefix, expected) in [
        ("Retry", vec!["Retry-a", "Retry9", "RetryZ", "Retry_b", "Retryz"]),
        ("Retrz", vec!["Retrz"]),
        ("Retr_", vec!["Retr_"]),
        ("Retr-", vec!["Retr-"]),
        ("Retr9", vec!["Retr9x"]),
        ("RetrY", vec!["RetrY"]),
        ("Retq", vec![]),
    ] {
        let mut found =
            alpha.former_ids_starting(prefix).await?.iter().map(|f| f.former()).collect::<Result<Vec<_>, _>>()?;
        found.sort();
        assert_eq!(found, expected, "the former ids that start with `{prefix}`");
    }
    assert!(alpha.former_ids_starting("Retré").await?.is_empty(), "no id's text holds a character outside ASCII");
    Ok(())
}

/// A project's own former ids that start with an id, whole or by its first six characters, are
/// read as a range too, which selects only what starts so: it answers where the project keeps more
/// former ids than one statement takes values (`common`) and a read of them all fails, with the
/// project's own that start so and none that another project keeps, the same id among them. The
/// page reads a name typed into a picker so (crates/fwd-web/src/store/former_id_lookups.rs).
#[tokio::test]
async fn a_projects_own_former_ids_are_read_by_their_start_where_it_keeps_more_than_one_read_takes() -> Result<()> {
    use fwd_core::model::{FormerId, FormerIdView};
    let (store, cap) = common::store_to_cap().await?;
    let ctx = durable::open(store).await?.context_async(DEFAULT_CONTEXT).await?;
    let alpha = ProjectGraph::ensure(ctx.clone(), uuid::Uuid::new_v4(), "alpha").await?;
    let beta = ProjectGraph::ensure(ctx, uuid::Uuid::new_v4(), "beta").await?;

    // The id people cited, and another that starts with its first six characters.
    let cited = EntityId::random().to_base64();
    let start = &cited[..6];
    let alike = format!("{start}{}", &EntityId::random().to_base64()[6..]);
    // Ids that start otherwise, more of them than one statement takes values.
    let apart = if cited.starts_with('A') { 'B' } else { 'A' };
    let others =
        (0..common::VALUES_PER_STATEMENT + 8).map(|_| format!("{apart}{}", &EntityId::random().to_base64()[1..]));
    let (ours, also_ours, theirs) = (EntityId::random(), EntityId::random(), EntityId::random());
    let trx = alpha.begin();
    trx.create(&FormerId { project: alpha.project(), former: cited.clone(), record: ours }).await?;
    trx.create(&FormerId { project: alpha.project(), former: alike.clone(), record: also_ours }).await?;
    for former in others {
        trx.create(&FormerId { project: alpha.project(), former, record: EntityId::random() }).await?;
    }
    trx.commit().await?;
    // beta keeps the cited id too, for a record of its own.
    let trx = beta.begin();
    trx.create(&FormerId { project: beta.project(), former: cited.clone(), record: theirs }).await?;
    trx.commit().await?;
    cap.lower().await?;

    let refused = alpha.all::<FormerIdView>().await.map(|all| all.len()).expect_err("more than one read takes");
    assert!(refused.to_string().contains("too many SQL variables"), "{refused}");
    let read = async |graph: &ProjectGraph, start: &str| {
        let found = graph.own_former_ids_starting(start).await?;
        let mut kept = found.iter().map(|f| Ok((f.former()?, f.record()?))).collect::<Result<Vec<_>>>()?;
        kept.sort();
        anyhow::Ok(kept)
    };
    assert_eq!(read(&alpha, &cited).await?, vec![(cited.clone(), ours)], "the whole id: alpha's, and not beta's");
    let mut started = vec![(cited.clone(), ours), (alike, also_ours)];
    started.sort();
    assert_eq!(read(&alpha, start).await?, started, "its first six characters: alpha's two that start so");
    assert_eq!(read(&beta, &cited).await?, vec![(cited, theirs)], "beta's own");
    Ok(())
}

/// The statements that the stores under [`trace`] have run, each with its values written in.
static STATEMENTS: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Keeps every statement that `store` runs from now on in [`STATEMENTS`].
async fn trace(store: &bb8::Pool<SqliteConnectionManager>) -> Result<()> {
    let connection = store.get().await?;
    connection
        .with_connection_mut(|c| {
            c.trace(Some(|statement| STATEMENTS.lock().unwrap().push(statement.to_string())));
            Ok(())
        })
        .await?;
    Ok(())
}

/// How many statements a store under [`trace`] ran that name `id`: other tests' stores name none
/// of this one's.
fn statements_naming(id: EntityId) -> usize {
    STATEMENTS.lock().unwrap().iter().filter(|statement| statement.contains(&id.to_base64())).count()
}

/// Every record of one kind that a project holds is read in parts: in one read while that finds fewer
/// than a part takes, and once a part comes back full in two more, one for each half of its ids, so that
/// more than one statement takes values for (`common`), where one read of them all fails, are each given
/// once, and none of another project's.
#[tokio::test]
async fn a_part_that_comes_back_full_is_read_again_as_its_halves_and_gives_each_record_once() -> Result<()> {
    use fwd_core::model::{FormerId, FormerIdView};
    let (store, cap) = common::store_to_cap().await?;
    trace(store.pool()).await?;
    let ctx = durable::open(store).await?.context_async(DEFAULT_CONTEXT).await?;
    let alpha = ProjectGraph::ensure(ctx.clone(), uuid::Uuid::new_v4(), "alpha").await?;
    let beta = ProjectGraph::ensure(ctx, uuid::Uuid::new_v4(), "beta").await?;
    let keep = async |graph: &ProjectGraph, count: usize| {
        let trx = graph.begin();
        let mut kept = Vec::with_capacity(count);
        for _ in 0..count {
            let former = EntityId::random().to_base64();
            kept.push(trx.create(&FormerId { project: graph.project(), former, record: graph.record() }).await?.id());
        }
        trx.commit().await?;
        anyhow::Ok(kept)
    };
    // The records read, and in how many reads, each of which selects by alpha's id.
    let read = async || {
        let before = statements_naming(alpha.record());
        let found: Vec<FormerIdView> = alpha.all_in_parts().await?;
        let mut ids: Vec<EntityId> = found.iter().map(|f| f.id()).collect();
        ids.sort();
        anyhow::Ok((ids, statements_naming(alpha.record()) - before))
    };
    keep(&beta, 8).await?;
    let mut kept = keep(&alpha, RECORDS_PER_READ - 1).await?;
    kept.sort();
    assert!(read().await? == (kept.clone(), 1), "fewer than a part takes, in one read");

    kept.extend(keep(&alpha, 200).await?);
    kept.sort();
    cap.lower_to(RECORDS_PER_READ as i32 + 50).await?;
    let refused = alpha.all::<FormerIdView>().await.map(|all| all.len()).expect_err("more than one read takes");
    assert!(refused.to_string().contains("too many SQL variables"), "{refused}");
    let (found, reads) = read().await?;
    assert_eq!((found.len(), found == kept, reads), (kept.len(), true, 3), "the whole range, and its halves");
    Ok(())
}

/// The record that an id from before a renumbering names now, for a page that shows alpha: the one
/// alpha's own former ids name, whatever another project keeps under the same id; where alpha keeps
/// none, the one another project does; and none for an id that no project keeps, by which other
/// projects name different records, or by which alpha's own do, whatever another project keeps
/// under it. Each costs one read, whichever project keeps the id and where none does. The read
/// selects what is kept of that id alone, so it answers also where the other projects keep more
/// former ids than one statement takes values (`common`) and a read of them all fails.
#[tokio::test]
async fn one_read_finds_the_record_a_former_id_names_the_projects_own_before_any_other_projects() -> Result<()> {
    use fwd_core::model::{FormerId, FormerIdView};
    use fwd_core::project_graph::NodeGraph;
    let (store, cap) = common::store_to_cap().await?;
    let pool = store.pool().clone();
    let ctx = durable::open(store).await?.context_async(DEFAULT_CONTEXT).await?;
    let node = NodeGraph::new(ctx.clone());
    let alpha = ProjectGraph::ensure(ctx.clone(), uuid::Uuid::new_v4(), "alpha").await?;
    let beta = ProjectGraph::ensure(ctx.clone(), uuid::Uuid::new_v4(), "beta").await?;
    let gamma = ProjectGraph::ensure(ctx, uuid::Uuid::new_v4(), "gamma").await?;
    let keeps = async |graph: &ProjectGraph, former: &[(EntityId, EntityId)]| {
        let trx = graph.begin();
        for (former, record) in former {
            trx.create(&FormerId { project: graph.project(), former: former.to_base64(), record: *record }).await?;
        }
        trx.commit().await?;
        anyhow::Ok(())
    };
    let [in_both, theirs, alike, apart, ours_apart, nobodys] = [(); 6].map(|()| EntityId::random());
    let [ours, a, b, c, d, e, f, g, h] = [(); 9].map(|()| EntityId::random());
    keeps(&alpha, &[(in_both, ours), (ours_apart, f), (ours_apart, g)]).await?;
    keeps(&beta, &[(in_both, a), (theirs, b), (alike, c), (apart, d), (ours_apart, h)]).await?;
    keeps(&gamma, &[(alike, c), (apart, e)]).await?;
    let others: Vec<_> =
        (0..common::VALUES_PER_STATEMENT + 8).map(|_| (EntityId::random(), EntityId::random())).collect();
    keeps(&beta, &others).await?;
    cap.lower().await?;

    let refused = node.all::<FormerIdView>().await.map(|all| all.len()).expect_err("more than one read takes");
    assert!(refused.to_string().contains("too many SQL variables"), "{refused}");
    trace(&pool).await?;
    for (former, names, case) in [
        (in_both, Some(ours), "alpha's own, and not beta's"),
        (theirs, Some(b), "beta's, where alpha keeps none"),
        (alike, Some(c), "two projects that name one record"),
        (apart, None, "two that name different ones"),
        (ours_apart, None, "alpha's own name different ones, whatever beta's names"),
        (nobodys, None, "an id no project keeps"),
    ] {
        assert_eq!(alpha.renumbered_own_first(former).await?, names, "{case}");
        assert_eq!(statements_naming(former), 1, "{case}: one read");
    }
    assert_eq!(beta.renumbered_own_first(in_both).await?, Some(a), "and in beta, beta's own");
    Ok(())
}

/// The record a followed id names, where the node holds one.
fn followed_to<T>(followed: Followed<T>) -> Option<EntityId> {
    match followed {
        Followed::Held { record, .. } => Some(record),
        Followed::NotHeld => None,
    }
}

/// Where no record was renumbered, no store has a column for a former id, and one that holds more
/// records than one statement takes values (`common`) refuses a read by one, which would load them
/// all. So each read of the former ids answers there that none is kept, and makes no such read, until
/// a project keeps one, which each then finds: the lookup of an id a page meets, and of one a record
/// holds; the start of an id someone types, among every project's or alpha's own; the id by which a
/// checkout's scope was bound; and the ids a record had, which it takes along to another project.
#[tokio::test]
async fn an_id_is_no_former_one_where_none_is_kept_also_on_a_store_too_large_to_read_whole() -> Result<()> {
    use fwd_core::former_ids::FormerIds;
    use fwd_core::model::{FormerId, PrincipalKind, PrincipalView};
    let (store, cap) = common::store_to_cap().await?;
    let ctx = durable::open(store).await?.context_async(DEFAULT_CONTEXT).await?;
    let alpha = ProjectGraph::ensure(ctx.clone(), uuid::Uuid::new_v4(), "alpha").await?;
    let beta = ProjectGraph::ensure(ctx.clone(), uuid::Uuid::new_v4(), "beta").await?;
    let record = fwd_core::ops::ensure_principal(&beta, "ines", "Ines", PrincipalKind::Human, None).await?;
    cap.lower().await?;

    let [nobodys, former] = [(); 2].map(|()| EntityId::random());
    let by_former = format!("former = '{}'", nobodys.to_base64());
    let refused = ctx.fetch::<FormerId>(by_former.as_str()).await.map(|found| found.len()).expect_err("a whole store");
    assert!(refused.to_string().contains("too many SQL variables"), "{refused}");

    // The record each read says `id` names, or why the read failed.
    let found = async |id: EntityId| {
        let whole = id.to_base64();
        let named = |kept: Vec<_>| FormerIds::from_views(&kept).named(&whole);
        [
            ("met", alpha.renumbered_own_first(id).await.map_err(|e| e.to_string())),
            ("held", alpha.follow::<PrincipalView>(id).await.map(followed_to).map_err(|e| e.to_string())),
            ("held, of any kind", alpha.follow_any(id).await.map(followed_to).map_err(|e| e.to_string())),
            ("typed", alpha.former_ids_starting(&whole[..8]).await.map(named).map_err(|e| e.to_string())),
            ("typed, alpha's", alpha.own_former_ids_starting(&whole[..8]).await.map(named).map_err(|e| e.to_string())),
            ("bound in alpha", FormerIds::named_in(&alpha, &whole).await.map_err(|e| e.to_string())),
        ]
    };
    let naming = |of_any_project: Option<EntityId>, alphas: Option<EntityId>| {
        [
            ("met", Ok(of_any_project)),
            ("held", Ok(of_any_project)),
            ("held, of any kind", Ok(of_any_project)),
            ("typed", Ok(of_any_project)),
            ("typed, alpha's", Ok(alphas)),
            ("bound in alpha", Ok(alphas)),
        ]
    };
    let had = async || alpha.former_ids_of(&[record]).await.map(|kept| kept.len()).map_err(|e| e.to_string());
    assert_eq!((found(former).await, had().await), (naming(None, None), Ok(0)));

    let keep = async |graph: &ProjectGraph| {
        let trx = graph.begin();
        trx.create(&FormerId { project: graph.project(), former: former.to_base64(), record }).await?;
        trx.commit().await?;
        anyhow::Ok(())
    };
    keep(&beta).await?;
    assert_eq!((found(former).await, had().await), (naming(Some(record), None), Ok(1)), "beta keeps the first");
    assert_eq!(found(nobodys).await, naming(None, None));
    keep(&alpha).await?;
    assert_eq!(found(former).await, naming(Some(record), Some(record)), "alpha keeps it too");
    Ok(())
}

/// A former id as no writer makes one: it names no project.
mod without_a_project {
    use ankurah::{Component, EntityId};
    use serde::{Deserialize, Serialize};

    #[derive(Component, Debug, Clone, Serialize, Deserialize)]
    #[component(no_ffi)]
    pub struct FormerId {
        pub former: String,
        pub record: EntityId,
    }
}

/// A former id whose project cannot be read may be alpha's own, whose say comes before any other
/// project's: the lookup fails, and neither takes it for another project's nor answers what beta
/// keeps under the same id.
#[tokio::test]
async fn a_former_id_whose_project_cannot_be_read_fails_the_lookup_of_the_record_it_names() -> Result<()> {
    use fwd_core::model::FormerId;
    let ctx = store().await?;
    let alpha = ProjectGraph::ensure(ctx.clone(), uuid::Uuid::new_v4(), "alpha").await?;
    let beta = ProjectGraph::ensure(ctx.clone(), uuid::Uuid::new_v4(), "beta").await?;
    let [alone, beside_betas] = [(); 2].map(|()| EntityId::random());
    let trx = ctx.begin();
    for former in [alone, beside_betas] {
        let kept = without_a_project::FormerId { former: former.to_base64(), record: EntityId::random() };
        trx.create(&kept).await?;
    }
    trx.commit().await?;
    let trx = beta.begin();
    let betas = FormerId { project: beta.project(), former: beside_betas.to_base64(), record: EntityId::random() };
    trx.create(&betas).await?;
    trx.commit().await?;
    for former in [alone, beside_betas] {
        let answered = alpha.renumbered_own_first(former).await;
        assert!(matches!(answered, Err(ProjectGraphError::Property(_))), "{answered:?}");
    }
    Ok(())
}
