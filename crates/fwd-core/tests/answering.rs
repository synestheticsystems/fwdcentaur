//! Who answers for a question once it is asked (`answering::Answering`): its asker, whoever carries
//! on the asker's job or its session's, no one, or that it could not be read, among the principals of
//! several projects, over a store in memory.

use ankurah::property::value::LWWMut;
use ankurah::{policy::DEFAULT_CONTEXT, Context, EntityId, Property, Ref, Value};
use ankurah_storage_sqlite::SqliteStorageEngine;
use anyhow::Result;
use fwd_core::answering::{Answerer, AnswererNotKnown, Answering, PrincipalField};
use fwd_core::model::{AgentRole, Principal, PrincipalKind, PrincipalView};
use fwd_core::project_graph::ProjectGraph;
use fwd_core::subject::Issuer;
use fwd_core::{durable, ops};

/// Three projects over one store, and the node's context.
struct Projects {
    node: Context,
    widgets: ProjectGraph,
    gadgets: ProjectGraph,
    sprockets: ProjectGraph,
}

async fn projects() -> Result<Projects> {
    let node =
        durable::open(SqliteStorageEngine::open_in_memory().await?).await?.context_async(DEFAULT_CONTEXT).await?;
    let named = |name: &'static str| ProjectGraph::ensure(node.clone(), uuid::Uuid::new_v4(), name);
    Ok(Projects {
        node: node.clone(),
        widgets: named("widgets").await?,
        gadgets: named("gadgets").await?,
        sprockets: named("sprockets").await?,
    })
}

/// An agent of `graph`'s project, bound to `subject` where it gives one.
async fn agent(graph: &ProjectGraph, name: &str, subject: Option<&str>) -> Result<EntityId> {
    ops::add_principal(graph, name, Some(AgentRole::Implementer), None, None, None, subject).await
}

/// Two principals of `graph`'s project bound to one `subject`, the one with the lesser id first.
async fn two_bound_to(graph: &ProjectGraph, subject: &str) -> Result<[EntityId; 2]> {
    let mut two = [agent(graph, "lead-1", Some(subject)).await?, agent(graph, "lead-2", None).await?];
    let trx = graph.begin();
    trx.edit(&graph.get::<PrincipalView>(two[1]).await?)?.subject()?.set(&Some(subject.to_string()))?;
    trx.commit().await?;
    two.sort();
    Ok(two)
}

/// The subject of `agent` of the Claude Code session `session`.
fn claude(session: &str, agent: &str) -> Result<String> {
    Ok(Issuer::new("claude-code").agent(session, agent)?.to_string())
}

impl Projects {
    /// The three by the id of their records, the least first.
    fn by_id(&self) -> [&ProjectGraph; 3] {
        let mut graphs = [&self.widgets, &self.gadgets, &self.sprockets];
        graphs.sort_by_key(|graph| graph.record());
        graphs
    }

    /// Every project's principals.
    async fn principals(&self) -> Result<Vec<PrincipalView>> {
        let mut all = Vec::new();
        for graph in [&self.widgets, &self.gadgets, &self.sprockets] {
            all.extend(ops::principals(graph).await?);
        }
        Ok(all)
    }

    /// Who answers for what `asker` asked, the same in whatever order the principals are given.
    async fn answerer(&self, asker: EntityId) -> Result<Answerer> {
        let principals = self.principals().await?;
        let answerer = Answering::among(&principals).answers_for(asker)?;
        assert_eq!(
            Answering::among(principals.iter().rev()).answers_for(asker)?,
            answerer,
            "given the other way round"
        );
        Ok(answerer)
    }
}

/// Stores in `property` a value of another type than it has, as no writer of fwd's leaves one.
fn mistype<T: Property>(property: LWWMut<T>) {
    property.backend.set(property.property, Some(Value::I32(7)));
}

const FIELDS: [PrincipalField; 4] =
    [PrincipalField::Active, PrincipalField::SucceededBy, PrincipalField::Subject, PrincipalField::Project];

/// Makes `field` of the record of `principal` one that does not read. It writes through the context of the
/// node, since a project's graph writes no record that does not name its project.
async fn spoil(node: &Context, principal: EntityId, field: PrincipalField) -> Result<()> {
    let trx = node.begin();
    let record = node.get::<Principal>(principal).await?.edit(&trx)?;
    match field {
        PrincipalField::Active => mistype(record.active()?),
        PrincipalField::SucceededBy => mistype(record.succeeded_by()?),
        PrincipalField::Subject => mistype(record.subject()?),
        PrincipalField::Project => mistype(record.project()?),
    }
    trx.commit().await?;
    Ok(())
}

/// Whoever asked a question answers for it while it is at work: a subagent whose lead is at work too,
/// an agent that acts by a name alone and is bound to nothing, and a person.
#[tokio::test]
async fn the_asker_answers_for_its_question_while_it_is_at_work() -> Result<()> {
    let p = projects().await?;
    agent(&p.widgets, "lead-1", Some(&claude("s1", "main")?)).await?;
    let subagent = agent(&p.widgets, "impl-a", Some(&claude("s1", "a1")?)).await?;
    let unbound = agent(&p.widgets, "impl-b", None).await?;
    let person = ops::ensure_principal(&p.widgets, "tester", "tester", PrincipalKind::Human, None).await?;
    for asker in [subagent, unbound, person] {
        let answerer = p.answerer(asker).await?;
        assert_eq!(answerer, Answerer::Asker(asker));
        assert_eq!(answerer.principal(), Some(asker));
    }
    Ok(())
}

/// The last of the principals that succeeded an asker in turn answers for it, before the own thread of
/// the asker's session. Once that last one has retired, those between it and the asker answer for
/// nothing, and the question passes to the own thread.
#[tokio::test]
async fn the_last_of_its_successors_answers_for_an_asker_that_was_succeeded() -> Result<()> {
    let p = projects().await?;
    let own_thread = agent(&p.widgets, "lead-1", Some(&claude("s1", "main")?)).await?;
    let first = agent(&p.widgets, "impl-a", Some(&claude("s1", "a1")?)).await?;
    let second = agent(&p.widgets, "impl-b", Some(&claude("s2", "a2")?)).await?;
    ops::succeed_principal(&p.widgets, "impl-a", second).await?;
    let third = agent(&p.widgets, "impl-c", Some(&claude("s3", "a3")?)).await?;
    ops::succeed_principal(&p.widgets, "impl-b", third).await?;
    for asker in [first, second] {
        let answerer = p.answerer(asker).await?;
        assert_eq!(answerer, Answerer::Successor(third));
        assert_eq!(answerer.principal(), Some(third));
    }
    ops::retire_principal(&p.widgets, "impl-c").await?;
    assert_eq!(p.answerer(first).await?, Answerer::OwnThread(own_thread));
    Ok(())
}

/// The own thread of its session answers for a subagent that has finished, a Claude Code session's, a
/// Codex one's and that of an issuer no source holds alike, and never another session's, though its
/// key is the same under another issuer.
#[tokio::test]
async fn the_own_thread_of_its_session_answers_for_a_finished_subagent() -> Result<()> {
    let p = projects().await?;
    let of_claude_code = agent(&p.widgets, "lead-1", Some(&claude("s1", "main")?)).await?;
    let codex = |agent: &str| anyhow::Ok(Issuer::new("codex").agent("s1", agent)?.to_string());
    let of_codex = agent(&p.widgets, "lead-2", Some(&codex("s1")?)).await?;
    let unknown = |agent: &str| anyhow::Ok(Issuer::new("zed9").agent("s1", agent)?.to_string());
    let of_an_unknown_issuer = agent(&p.widgets, "lead-4", Some(&unknown("main")?)).await?;
    agent(&p.widgets, "lead-3", Some(&claude("s2", "main")?)).await?;
    agent(&p.widgets, "impl-c", Some(&claude("s1", "a2")?)).await?;
    let of_a_claude_code_session = agent(&p.widgets, "impl-a", Some(&claude("s1", "a1")?)).await?;
    let of_a_codex_session = agent(&p.widgets, "impl-b", Some(&codex("t1")?)).await?;
    let of_an_unknown_issuers_session = agent(&p.widgets, "impl-d", Some(&unknown("a1")?)).await?;
    for finished in ["impl-a", "impl-b", "impl-d"] {
        ops::retire_principal(&p.widgets, finished).await?;
    }
    for (asker, own_thread) in [
        (of_a_claude_code_session, of_claude_code),
        (of_a_codex_session, of_codex),
        (of_an_unknown_issuers_session, of_an_unknown_issuer),
    ] {
        let answerer = p.answerer(asker).await?;
        assert_eq!(answerer, Answerer::OwnThread(own_thread));
        assert_eq!(answerer.principal(), Some(own_thread));
    }
    Ok(())
}

/// An own thread that works in several projects answers as its principal in the asker's project, though
/// that project's id is the greatest; where it has none at work there, as the one of the other project
/// with the lesser id; and of two in one project, as the one with the lesser id.
#[tokio::test]
async fn the_own_thread_answers_as_its_principal_in_the_askers_project_and_else_as_one_of_another() -> Result<()> {
    let p = projects().await?;
    let [lesser, greater, askers] = p.by_id();
    let own_thread = claude("s1", "main")?;
    let asker = agent(askers, "impl-a", Some(&claude("s1", "a1")?)).await?;
    ops::retire_principal(askers, "impl-a").await?;
    let mut in_order = vec![(askers, agent(askers, "lead-1", Some(&own_thread)).await?)];
    for graph in [lesser, greater] {
        in_order.extend(two_bound_to(graph, &own_thread).await?.map(|id| (graph, id)));
    }
    for (graph, principal) in in_order {
        assert_eq!(p.answerer(asker).await?, Answerer::OwnThread(principal));
        ops::retire_principal(graph, &principal.to_base64()).await?;
    }
    assert_eq!(p.answerer(asker).await?, Answerer::NoOne);
    Ok(())
}

/// An own thread that was succeeded in the asker's project, as a lead is after a hand-over, is answered
/// for by the last of its successors there, though it has another principal at work in that project and
/// is at work in others. Once that successor has retired the question passes to the own thread's next
/// principal, and then to that one's last successor, before the one after it is asked for.
#[tokio::test]
async fn an_own_thread_succeeded_in_the_askers_project_is_answered_for_by_its_successor_there() -> Result<()> {
    let p = projects().await?;
    let [lesser, greater, askers] = p.by_id();
    let asker = agent(askers, "impl-a", Some(&claude("s1", "a1")?)).await?;
    ops::retire_principal(askers, "impl-a").await?;
    let mut in_order = Vec::new();
    for graph in [askers, lesser, greater] {
        in_order.extend(two_bound_to(graph, &claude("s1", "main")?).await?.map(|id| (graph, id)));
    }
    for (n, (graph, own_thread)) in in_order.into_iter().enumerate() {
        assert_eq!(p.answerer(asker).await?, Answerer::OwnThread(own_thread));
        let second = agent(graph, &format!("second-{n}"), None).await?;
        ops::succeed_principal(graph, &own_thread.to_base64(), second).await?;
        let third = agent(graph, &format!("third-{n}"), None).await?;
        ops::succeed_principal(graph, &second.to_base64(), third).await?;
        let answerer = p.answerer(asker).await?;
        assert_eq!(answerer, Answerer::OwnThreadsSuccessor(third));
        assert_eq!(answerer.principal(), Some(third));
        ops::retire_principal(graph, &third.to_base64()).await?;
    }
    assert_eq!(p.answerer(asker).await?, Answerer::NoOne);
    Ok(())
}

/// Where a record that says whether the own thread, or its successor, answers in the asker's project
/// does not read, that is what is answered, though the own thread is at work in another project: it is
/// not known that no one answers in the asker's.
#[tokio::test]
async fn an_own_thread_at_work_elsewhere_is_not_taken_where_the_one_in_the_askers_project_does_not_read() -> Result<()>
{
    use PrincipalField::*;
    const OWN_THREAD: usize = 0;
    const ITS_SUCCESSOR: usize = 1;
    for (whose, field) in
        [(OWN_THREAD, Active), (OWN_THREAD, SucceededBy), (ITS_SUCCESSOR, Active), (ITS_SUCCESSOR, SucceededBy)]
    {
        let p = projects().await?;
        let asker = agent(&p.widgets, "impl-a", Some(&claude("s1", "a1")?)).await?;
        let own_thread = agent(&p.widgets, "lead-1", Some(&claude("s1", "main")?)).await?;
        let successor = agent(&p.widgets, "lead-2", None).await?;
        ops::succeed_principal(&p.widgets, "lead-1", successor).await?;
        let elsewhere = agent(&p.gadgets, "lead-1", Some(&claude("s1", "main")?)).await?;
        for finished in ["impl-a", "lead-2"] {
            ops::retire_principal(&p.widgets, finished).await?;
        }
        assert_eq!(p.answerer(asker).await?, Answerer::OwnThread(elsewhere));

        let principal = [own_thread, successor][whose];
        spoil(&p.node, principal, field).await?;
        let principals = p.principals().await?;
        let not_read = AnswererNotKnown::FieldNotRead { principal, field };
        assert_eq!(Answering::among(&principals).answers_for(asker), Err(not_read), "{whose}: {field}");
    }
    Ok(())
}

/// Where the own thread of the asker's session has retired too, no one answers for the question, though
/// a subagent of that session and another session's own thread are at work; and no one does for an asker
/// that has retired and was bound to no session.
#[tokio::test]
async fn no_one_answers_where_the_own_thread_has_retired_too_and_no_other_sessions_does() -> Result<()> {
    let p = projects().await?;
    let own_thread = agent(&p.widgets, "lead-1", Some(&claude("s1", "main")?)).await?;
    let subagent = agent(&p.widgets, "impl-a", Some(&claude("s1", "a1")?)).await?;
    let unbound = agent(&p.widgets, "impl-b", None).await?;
    agent(&p.widgets, "impl-c", Some(&claude("s1", "a2")?)).await?;
    agent(&p.widgets, "lead-2", Some(&claude("s2", "main")?)).await?;
    for finished in ["lead-1", "impl-a", "impl-b"] {
        ops::retire_principal(&p.widgets, finished).await?;
    }
    for asker in [own_thread, subagent, unbound] {
        let answerer = p.answerer(asker).await?;
        assert_eq!(answerer, Answerer::NoOne);
        assert_eq!(answerer.principal(), None);
    }
    Ok(())
}

/// A reader that holds one project's principals does not know who answers for a question that moved
/// there from another, and is told so: it is not a question that no one answers for.
#[tokio::test]
async fn an_asker_that_is_not_among_the_principals_is_an_error_and_not_a_question_no_one_answers_for() -> Result<()> {
    let p = projects().await?;
    let asker = agent(&p.widgets, "impl-a", None).await?;
    let of_gadgets = ops::principals(&p.gadgets).await?;
    assert_eq!(Answering::among(&of_gadgets).answers_for(asker), Err(AnswererNotKnown::AskerNotAmong { asker }));
    Ok(())
}

/// A succession that comes round again, which no command makes, ends: each of its principals has
/// retired, so the question passes to the own thread of its asker's session.
#[tokio::test]
async fn a_succession_that_loops_ends() -> Result<()> {
    let p = projects().await?;
    let own_thread = agent(&p.widgets, "lead-1", Some(&claude("s1", "main")?)).await?;
    let first = agent(&p.widgets, "impl-a", Some(&claude("s1", "a1")?)).await?;
    let second = agent(&p.widgets, "impl-b", Some(&claude("s1", "a2")?)).await?;
    ops::succeed_principal(&p.widgets, "impl-a", second).await?;
    let trx = p.widgets.begin();
    let looped = trx.edit(&p.widgets.get::<PrincipalView>(second).await?)?;
    looped.active()?.set(&false)?;
    looped.succeeded_by()?.set(&Some(Ref::new(first)))?;
    trx.commit().await?;
    for asker in [first, second] {
        assert_eq!(p.answerer(asker).await?, Answerer::OwnThread(own_thread));
    }
    Ok(())
}

/// A question whose every step has retired is one that no one answers for. Where a field one of those
/// steps hangs on does not read, whosever record it is in, that is what is answered, and not that no
/// one answers.
#[tokio::test]
async fn a_step_that_does_not_read_is_never_taken_for_no_one_answering() -> Result<()> {
    use PrincipalField::*;
    // The asker and the agent that succeeded it; the own thread of its session, and the one that
    // succeeded that.
    const ASKER: usize = 0;
    const SUCCESSOR: usize = 1;
    const OWN_THREAD: usize = 2;
    const ITS_SUCCESSOR: usize = 3;
    let hung_on = [
        (ASKER, Active),
        (ASKER, SucceededBy),
        (SUCCESSOR, Active),
        (SUCCESSOR, SucceededBy),
        (ASKER, Subject),
        (ASKER, Project),
        (OWN_THREAD, Subject),
        (OWN_THREAD, Project),
        (OWN_THREAD, Active),
        (OWN_THREAD, SucceededBy),
        (ITS_SUCCESSOR, Active),
        (ITS_SUCCESSOR, SucceededBy),
    ];
    for (whose, field) in hung_on {
        let p = projects().await?;
        let chain = [
            agent(&p.widgets, "impl-a", Some(&claude("s1", "a1")?)).await?,
            agent(&p.widgets, "impl-b", Some(&claude("s1", "a2")?)).await?,
            agent(&p.widgets, "lead-1", Some(&claude("s1", "main")?)).await?,
            agent(&p.widgets, "lead-2", Some(&claude("s2", "main")?)).await?,
        ];
        ops::succeed_principal(&p.widgets, "impl-a", chain[SUCCESSOR]).await?;
        ops::succeed_principal(&p.widgets, "lead-1", chain[ITS_SUCCESSOR]).await?;
        for finished in ["impl-b", "lead-2"] {
            ops::retire_principal(&p.widgets, finished).await?;
        }
        assert_eq!(p.answerer(chain[ASKER]).await?, Answerer::NoOne);

        spoil(&p.node, chain[whose], field).await?;
        // By id, since a principal whose project does not read is in no project's list.
        let mut principals = Vec::new();
        for id in chain {
            principals.push(p.node.get::<Principal>(id).await?);
        }
        let not_read = AnswererNotKnown::FieldNotRead { principal: chain[whose], field };
        assert_eq!(Answering::among(&principals).answers_for(chain[ASKER]), Err(not_read), "{whose}: {field}");
    }
    Ok(())
}

/// A principal whose record does not read keeps no question from its answerer that does not hang on
/// it: those answered for by their asker, a successor or an own thread at work, and one that no one
/// answers for since its asker was of no session.
#[tokio::test]
async fn a_record_that_does_not_read_is_met_by_no_question_that_does_not_hang_on_it() -> Result<()> {
    for field in FIELDS {
        let p = projects().await?;
        let own_thread = agent(&p.widgets, "lead-1", Some(&claude("s1", "main")?)).await?;
        let at_work = agent(&p.widgets, "impl-a", Some(&claude("s1", "a1")?)).await?;
        let succeeded = agent(&p.widgets, "impl-b", Some(&claude("s1", "a2")?)).await?;
        let successor = agent(&p.widgets, "impl-c", Some(&claude("s1", "a3")?)).await?;
        ops::succeed_principal(&p.widgets, "impl-b", successor).await?;
        let finished = agent(&p.widgets, "impl-d", Some(&claude("s1", "a4")?)).await?;
        let unbound = agent(&p.widgets, "impl-e", None).await?;
        for name in ["impl-d", "impl-e"] {
            ops::retire_principal(&p.widgets, name).await?;
        }
        let outsider = agent(&p.widgets, "lead-2", Some(&claude("s2", "main")?)).await?;
        spoil(&p.node, outsider, field).await?;
        let mut principals = Vec::new();
        for id in [own_thread, at_work, succeeded, successor, finished, unbound, outsider] {
            principals.push(p.node.get::<Principal>(id).await?);
        }
        let answering = Answering::among(&principals);
        for (asker, answerer) in [
            (at_work, Answerer::Asker(at_work)),
            (succeeded, Answerer::Successor(successor)),
            (finished, Answerer::OwnThread(own_thread)),
            (unbound, Answerer::NoOne),
        ] {
            assert_eq!(answering.answers_for(asker), Ok(answerer), "{field}");
        }
    }
    Ok(())
}

/// A successor that is none of the principals given may be at work, so a question that hangs on it is
/// not one that no one answers for either.
#[tokio::test]
async fn a_successor_that_is_not_among_the_principals_is_an_error_too() -> Result<()> {
    let p = projects().await?;
    let asker = agent(&p.widgets, "impl-a", None).await?;
    let successor = agent(&p.widgets, "impl-b", None).await?;
    ops::succeed_principal(&p.widgets, "impl-a", successor).await?;
    let asker_alone = [p.node.get::<Principal>(asker).await?];
    let not_known = AnswererNotKnown::SuccessorNotAmong { successor };
    assert_eq!(Answering::among(&asker_alone).answers_for(asker), Err(not_known));
    Ok(())
}
