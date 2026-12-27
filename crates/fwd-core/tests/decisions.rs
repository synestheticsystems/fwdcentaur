//! A decision, one record of fwd's `Decision` and the Commons' `Title`: it is found with its title
//! by each of the five reads a record of several components has, whatever it leaves out; it prints
//! the keys it printed while its title was a field of its own; it is made, and its title changed, in
//! its own project alone; its lists have an order of their own, since a read promises none; and its
//! number goes by its own component alone, so that one which lacks its title keeps its number. How a
//! decision is made, moved, cited and named under the rules of the command line is tested in
//! `ops.rs`.

#[path = "common/two.rs"]
mod two;
#[path = "common/untitled.rs"]
mod untitled;

use ankurah::changes::ChangeSet;
use ankurah::error::RetrievalError;
use ankurah::property::PropertyAccessError;
use ankurah::signals::{Peek, Subscribe};
use ankurah::{EntityId, LiveQuery, Ref, View};
use ankurah_commons::records::{Title, TitleView};
use anyhow::Result;
use fwd_core::decision_log;
use fwd_core::model::{Decision, DecisionStatus, DecisionView, Project, RelationView, ScopeView, TaskView};
use fwd_core::ops::{self, CreateDecision, CreateScope, CreateTask, Kind};
use fwd_core::project_graph::{Followed, ProjectGraph, ProjectGraphError, Whose};
use serde_json::json;
use std::collections::BTreeSet;
use std::time::Duration;
use tokio::sync::mpsc;
use two::two;

/// A decision as a read takes it whole.
type Whole = (DecisionView, TitleView);

/// A decision proposed under `title`, with no text, no area and no scope, ruled on by no one: every
/// value it may leave out left out.
fn bare(title: &str) -> CreateDecision {
    CreateDecision { title: title.into(), propose: true, ..Default::default() }
}

/// fwd's own component of a decision proposed in `project` under `number` by `person`.
fn proposal(project: Ref<Project>, number: i64, person: EntityId) -> Decision {
    Decision {
        project,
        number,
        status: DecisionStatus::Proposed,
        area: None,
        scope: None,
        context: String::new(),
        decision: String::new(),
        consequences: String::new(),
        author: Ref::new(person),
        decided_by: None,
        created: 1,
        decided: None,
        closed_by: None,
        closed: None,
        closed_reason: None,
        closed_reason_message: None,
    }
}

/// fwd's own component of a decision by the name a store knows it by, with no number.
mod unnumbered {
    use ankurah::{Component, EntityId, Ref};
    use fwd_core::model::{DecisionStatus, Project};
    use serde::{Deserialize, Serialize};

    #[derive(Component, Debug, Clone, Serialize, Deserialize)]
    #[component(no_ffi)]
    pub struct Decision {
        pub project: Ref<Project>,
        #[active_type(LWW)]
        pub status: DecisionStatus,
        pub author: EntityId,
        pub created: i64,
    }
}

/// The id and the title of each decision of `decisions`, in their order.
fn named(decisions: &[Whole]) -> Result<Vec<(EntityId, String)>> {
    decisions.iter().map(|(d, title)| Ok((d.id(), title.title()?))).collect()
}

/// The id and the title of each decision `query` holds now.
fn held(query: &LiveQuery<Whole>) -> Result<BTreeSet<(EntityId, String)>> {
    Ok(named(&query.peek())?.into_iter().collect())
}

/// Gives the decision `id` of `graph` the title `title`, which no command does.
async fn retitle(graph: &ProjectGraph, id: EntityId, title: &str) -> Result<()> {
    let decision: DecisionView = graph.get(id).await?;
    let trx = graph.begin();
    trx.edit_part::<Title>(&decision).await?.title()?.set(&title.to_string())?;
    Ok(trx.commit().await?)
}

/// A decision that leaves out all it may is found with its title by the five reads: listed in its
/// project alone, whole and by a selection, read by its id, followed from another project, held by
/// its project's live query, and held by the live read of the records another project's page names,
/// which hears its title change and gives the decision up once the page no longer names it. As many
/// decisions are found by fwd's own component as by the whole read.
#[tokio::test]
async fn a_decision_is_found_with_its_title_by_the_five_reads_whatever_it_leaves_out() -> Result<()> {
    let t = two().await?;
    let id = ops::create_decision(&t.alpha, t.ines, bare("Retries back off")).await?;
    let theirs = ops::create_decision(&t.beta, t.omar, bare("Bill per seat")).await?;
    let ours = BTreeSet::from([(id, "Retries back off".to_string())]);

    assert_eq!(BTreeSet::from_iter(named(&t.alpha.all::<Whole>().await?)?), ours, "listed");
    assert_eq!(t.alpha.all::<DecisionView>().await?.len(), 1, "as many as fwd's own component finds");
    let selected: Vec<Whole> = t.alpha.fetch("status = 'proposed' AND title = 'Retries back off'").await?;
    assert_eq!(BTreeSet::from_iter(named(&selected)?), ours, "selected by a value of each component");
    let (decision, title): Whole = t.alpha.get(id).await?;
    assert_eq!((decision.id(), title.title()?.as_str()), (id, "Retries back off"), "read by its id");
    assert_eq!((decision.area()?, decision.decided()?, decision.closed()?), (None, None, None));
    match t.beta.follow::<Whole>(id).await? {
        Followed::Held { record, project: Whose::Other(project), found: (_, title) } => {
            assert_eq!((record, project.name.as_str(), title.title()?), (id, "alpha", "Retries back off".into()))
        }
        other => panic!("alpha's decision, followed from beta: {other:?}"),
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
        for (decision, _) in changes.updated() {
            let _ = tx.send(decision.id());
        }
    });
    retitle(&t.alpha, id, "Retries jitter").await?;
    // The minute only detects a change that never comes.
    assert_eq!(tokio::time::timeout(Duration::from_secs(60), changed.recv()).await?, Some(id));
    assert_eq!(held(page.live())?, BTreeSet::from([(id, "Retries jitter".to_string())]));
    page.follow_ids(&BTreeSet::from([theirs]))?;
    page.live().wait_initialized().await?;
    assert_eq!(held(page.live())?, BTreeSet::from([(theirs, "Bill per seat".to_string())]), "no longer named");
    Ok(())
}

/// A record that holds a decision's id names the decision by its number and its title, wherever the
/// decision is.
#[tokio::test]
async fn a_reference_to_a_decision_names_it_by_its_number_and_title() -> Result<()> {
    let t = two().await?;
    let id = ops::create_decision(&t.alpha, t.ines, bare("Retries back off")).await?;
    let here = "D1 (Retries back off)".to_string();
    assert_eq!(ops::describe(&t.beta, id).await?, Some((Kind::Decision, format!("{here} in alpha"))));
    assert_eq!(ops::describe(&t.alpha, id).await?, Some((Kind::Decision, here)));
    Ok(())
}

/// What the command line prints of a decision has the keys it had while the title was the decision's
/// own field, `title` among them.
#[tokio::test]
async fn a_decision_prints_its_title_beside_its_other_fields() -> Result<()> {
    let t = two().await?;
    let id = ops::create_decision(&t.alpha, t.ines, bare("Retries back off")).await?;
    let printed = ops::json_of_decision(&t.alpha.get(id).await?)?;
    let created = printed["created"].clone();
    assert!(created.is_i64());
    let expected = json!({
        "id": id.to_base64(),
        "number": 1,
        "ref": "D1",
        "title": "Retries back off",
        "status": "proposed",
        "area": null,
        "scope": null,
        "context": "",
        "decision": "",
        "consequences": "",
        "author": t.ines.to_base64(),
        "decided_by": null,
        "created": created,
        "decided": null,
        "closed_by": null,
        "closed": null,
        "closed_reason": null,
        "closed_reason_message": null,
    });
    assert_eq!(printed, expected);
    Ok(())
}

/// A decision is made in the transaction's project alone, and its title changed there alone. A
/// creation that names another project makes nothing, and an edit of the title of another project's
/// decision is refused before anything is staged; the transaction, dropped as a command's is when it
/// returns the refusal, leaves neither the decision it had made nor its changes to both components
/// of another.
#[tokio::test]
async fn a_decision_is_made_and_retitled_in_its_own_project_alone_and_a_dropped_transaction_leaves_nothing(
) -> Result<()> {
    let t = two().await?;
    let ours = ops::create_decision(&t.alpha, t.ines, bare("Retries back off")).await?;
    let theirs = ops::create_decision(&t.beta, t.omar, bare("Bill per seat")).await?;
    let (our_ruling, their_ruling): (DecisionView, DecisionView) =
        (t.alpha.get(ours).await?, t.beta.get(theirs).await?);
    let log_retries = |project| (proposal(project, 2, t.ines), Title { title: "Log every retry".into() });

    let trx = t.alpha.begin();
    let misplaced = trx.create(&log_retries(t.beta.project())).await.map(|_| ());
    assert!(matches!(misplaced, Err(ProjectGraphError::OtherProject { .. })), "{misplaced:?}");
    let never_made = trx.create(&log_retries(trx.project())).await?.0.id();
    trx.edit_part::<Title>(&our_ruling).await?.title()?.set(&"Retries jitter".to_string())?;
    trx.edit(&our_ruling)?.status()?.set(&DecisionStatus::Accepted)?;
    let refused = trx.edit_part::<Title>(&their_ruling).await.map(|_| ());
    assert!(
        matches!(refused, Err(ProjectGraphError::OfAnotherProject { record, .. }) if record == theirs),
        "{refused:?}"
    );
    drop(trx);

    let of = async |graph: &ProjectGraph| named(&graph.all::<Whole>().await?);
    assert_eq!(of(&t.alpha).await?, [(ours, "Retries back off".to_string())]);
    assert_eq!(of(&t.beta).await?, [(theirs, "Bill per seat".to_string())]);
    assert_eq!(t.alpha.get::<DecisionView>(ours).await?.status()?, DecisionStatus::Proposed);
    assert_eq!(t.alpha.follow::<DecisionView>(never_made).await?, Followed::NotHeld);
    let read = t.alpha.get::<Whole>(never_made).await;
    assert!(
        matches!(&read, Err(ProjectGraphError::Retrieval(e)) if matches!(**e, RetrievalError::EntityNotFound(_))),
        "{read:?}"
    );
    Ok(())
}

/// Decisions are listed by number, two of one number the one made first first, and two of one number
/// made at the same moment by their ids, whatever order a read gave them in; and so the exported log
/// lists them, and the refusal of a number several decisions share.
#[tokio::test]
async fn decisions_are_listed_by_number_then_oldest_first_then_by_id() -> Result<()> {
    let t = two().await?;
    let mut ids = Vec::new();
    for title in ["Retries back off", "Retries jitter", "Retries give up", "Retries log"] {
        ids.push(ops::create_decision(&t.alpha, t.ines, bare(title)).await?);
    }
    // The one with the least id has the greatest number, and the next was made last of those that
    // share the other: no order of the ids alone, of the times alone or of the numbers alone is the
    // list's.
    ids.sort();
    let trx = t.alpha.begin();
    for (id, (number, at)) in ids.iter().zip([(2, 10), (1, 20), (1, 10), (1, 10)]) {
        let decision = trx.edit(&t.alpha.get::<DecisionView>(*id).await?)?;
        decision.number()?.set(&number)?;
        decision.created()?.set(&at)?;
    }
    trx.commit().await?;
    let expected = [ids[2], ids[3], ids[1], ids[0]];
    let ids_of = |decisions: &[Whole]| decisions.iter().map(|(d, _)| d.id()).collect::<Vec<_>>();

    let read: Vec<Whole> = t.alpha.all().await?;
    let reversed: Vec<Whole> = read.iter().rev().cloned().collect();
    for given in [read, reversed] {
        assert_eq!(ids_of(&ops::decisions_by_number(given)), expected);
    }
    let listed = ops::decisions(&t.alpha).await?;
    assert_eq!(ids_of(&listed), expected);
    let logged: Vec<String> = decision_log::entries(&t.alpha).await?.into_iter().map(|e| e.title).collect();
    let titles: Vec<String> = named(&listed)?.into_iter().map(|(_, title)| title).collect();
    assert_eq!(logged, titles, "the exported log");
    let refused = ops::resolve_id(&t.alpha, "D1", &[Kind::Decision]).await.unwrap_err().to_string();
    let sharing = expected[..3].iter().map(|id| id.to_base64()).collect::<Vec<_>>().join(", ");
    assert_eq!(refused, format!("D1 names 3 decisions ({sharing}); give one's id"));
    Ok(())
}

/// A decision's number is its own component's, and goes by no other: one whose record lacks its
/// title is in no list of decisions, yet `D<number>` names it, and the next decision takes the number
/// after it and not its own.
#[tokio::test]
async fn a_decision_that_lacks_its_title_keeps_its_number() -> Result<()> {
    let t = two().await?;
    let first = ops::create_decision(&t.alpha, t.ines, bare("Retries back off")).await?;
    let trx = t.alpha.begin();
    let untitled = trx.create(&proposal(trx.project(), 2, t.ines)).await?.id();
    trx.commit().await?;

    let next = ops::create_decision(&t.alpha, t.ines, bare("Retries jitter")).await?;
    assert_eq!(t.alpha.get::<DecisionView>(next).await?.number()?, 3, "the number after the one that lacks its title");
    for (typed, decision) in [("D1", first), ("D2", untitled), ("D3", next)] {
        assert_eq!(ops::resolve_id(&t.alpha, typed, &[Kind::Decision]).await?, decision, "{typed}");
    }
    let listed: Vec<EntityId> = ops::decisions(&t.alpha).await?.iter().map(|(d, _)| d.id()).collect();
    assert_eq!(listed, [first, next]);
    Ok(())
}

/// A decision whose number does not read may have any number: the next decision is not filed, since it
/// might take that one's, and a number that no decision is found under gives the read's error, not that
/// nothing has it; a decision whose number reads is named by it all the same.
#[tokio::test]
async fn a_decision_whose_number_does_not_read_gives_its_number_to_no_other() -> Result<()> {
    let t = two().await?;
    let first = ops::create_decision(&t.alpha, t.ines, bare("Retries back off")).await?;
    let trx = t.node.begin();
    let status = DecisionStatus::Proposed;
    let unnumbered = unnumbered::Decision { project: t.alpha.project(), status, author: t.ines, created: 1 };
    trx.create(&(unnumbered, Title { title: "Retries jitter".into() })).await?;
    trx.commit().await?;

    let refused = ops::create_decision(&t.alpha, t.ines, bare("Retries give up")).await.unwrap_err();
    assert!(refused.is::<PropertyAccessError>(), "{refused:?}");
    assert_eq!(t.alpha.all::<DecisionView>().await?.len(), 2, "nothing was made");
    assert_eq!(ops::resolve_id(&t.alpha, "D1", &[Kind::Decision]).await?, first);
    let unread = ops::resolve_id(&t.alpha, "D2", &[Kind::Decision]).await.unwrap_err();
    assert!(unread.is::<PropertyAccessError>(), "{unread:?}");
    Ok(())
}

/// The log is a file a project keeps, so a title that does not read fails it, of a decision, of the scope
/// a decision governs and of a task one was decided in; of a scope that governs no decision, it is not
/// read.
#[tokio::test]
async fn a_title_that_does_not_read_fails_the_log_and_is_never_a_blank_in_it() -> Result<()> {
    let read_by = async |log: &ProjectGraph| match decision_log::entries(log).await {
        Ok(entries) => Ok(entries.into_iter().map(|e| (e.title, e.decided_in)).collect::<Vec<_>>()),
        Err(e) if e.is::<PropertyAccessError>() => Err("a property that does not read"),
        Err(e) => panic!("{e:?}"),
    };
    let t = two().await?;
    let spec = CreateScope { title: "Replication".into(), intention: "One log.".into(), ..Default::default() };
    let scope = ops::create_scope(&t.alpha, t.ines, spec).await?;
    let trx = t.node.begin();
    let untitled_scope = trx.create(&(t.alpha.get::<ScopeView>(scope).await?.to_model()?, untitled::Title {})).await?;
    let untitled_scope = untitled_scope.0.id();
    trx.commit().await?;
    let ruled = ops::create_decision(&t.alpha, t.ines, bare("Retries back off")).await?;
    ops::attach_decision(&t.alpha, t.ines, ruled, scope).await?;
    assert_eq!(read_by(&t.alpha).await, Ok(vec![("Retries back off".to_string(), vec![])]));
    let trx = t.alpha.begin();
    trx.edit(&t.alpha.get::<DecisionView>(ruled).await?)?.scope()?.set(&Some(Ref::new(untitled_scope)))?;
    trx.commit().await?;
    assert!(read_by(&t.alpha).await.is_err(), "of the scope it governs");

    let task = ops::create_task(&t.beta, t.omar, CreateTask { title: "Bill".into(), ..Default::default() }).await?;
    let from = CreateDecision { from: vec![task], ..bare("Bill per seat") };
    ops::create_decision(&t.beta, t.omar, from).await?;
    let decided_in = vec!["task “Bill”".to_string()];
    assert_eq!(read_by(&t.beta).await, Ok(vec![("Bill per seat".to_string(), decided_in)]));
    let trx = t.node.begin();
    let untitled_task =
        trx.create(&(t.beta.get::<TaskView>(task).await?.to_model()?, untitled::Title {})).await?.0.id();
    trx.commit().await?;
    let trx = t.beta.begin();
    let cites = t.beta.fetch::<RelationView>("kind = 'cites'").await?.remove(0);
    trx.edit(&cites)?.to_id()?.set(&untitled_task)?;
    trx.commit().await?;
    assert!(read_by(&t.beta).await.is_err(), "of a task it was decided in");

    let gamma = ProjectGraph::ensure(t.node.clone(), uuid::Uuid::new_v4(), "gamma").await?;
    let trx = t.node.begin();
    trx.create(&(proposal(gamma.project(), 1, t.ines), untitled::Title {})).await?;
    trx.commit().await?;
    assert!(read_by(&gamma).await.is_err(), "of the decision itself");
    Ok(())
}
