//! A Claude Code session keyed by the desktop app's id for it, so that it outlives its
//! conversations (docs/DECISIONS.md, D276, D277 and D278; `session_key`): an agent named in one
//! conversation acts as the same principal in the next, whatever names a conversation finds its
//! session, principals bound under the ids of the conversations the app's record lists move to the
//! key by the rules that bind a principal, what stays is said, nothing joins a session the app's
//! record of it does not list, the back-out puts a session's principals back under its latest
//! conversation by the same rules and says what stays under the key, beside the commands of a
//! running session and after a run that was cut off too, and each of these answers on a store too
//! large to read whole that holds no record of a conversation yet. Two projects share one store, in
//! memory but where a test runs a command or reads the store beside a write it has paused, as the
//! daemon keeps every project; what the app's record lists is given to each call, as the CLI reads
//! it.

use ankurah::policy::DEFAULT_CONTEXT;
use ankurah::EntityId;
use ankurah_storage_sqlite::SqliteStorageEngine;
use anyhow::Result;
use fwd_core::dormancy;
use fwd_core::durable;
use fwd_core::model::*;
use fwd_core::ops;
use fwd_core::project_graph::ProjectGraph;
use fwd_core::session_key::{
    self, AppRecord, CaughtUp, Key, LeftBehind, LeftUnderKey, NotVouched, Origin, SessionsDisagree, Undone, Why,
};
use fwd_core::subject::{self, MAIN};
use std::future::Future;
use std::pin::Pin;
use std::task::Poll;

mod common;

/// The app's id for the session the tests' agents run in.
const X: &str = "local_0a0a0a0a-0a0a-4a0a-8a0a-0a0a0a0a0a0a";
/// The app's id for another session.
const Y: &str = "local_99999999-0000-4000-8000-000000000000";
/// The session's first conversation, the one a rewind started, a later one, and one an engine
/// started from inside it runs in.
const C1: &str = "11111111-1111-4111-8111-111111111111";
const C2: &str = "22222222-2222-4222-8222-222222222222";
const C3: &str = "33333333-3333-4333-8333-333333333333";
const NESTED: &str = "99999999-9999-4999-8999-999999999999";

/// alpha and beta over one store.
struct Two {
    alpha: ProjectGraph,
    beta: ProjectGraph,
}

/// alpha and beta over one store in memory.
async fn two() -> Result<Two> {
    two_over(SqliteStorageEngine::open_in_memory().await?).await
}

/// alpha and beta over `store`.
async fn two_over(store: SqliteStorageEngine) -> Result<Two> {
    let node = durable::open(store).await?;
    let ctx = node.context_async(DEFAULT_CONTEXT).await?;
    let alpha = ProjectGraph::ensure(ctx.clone(), uuid::Uuid::new_v4(), "alpha").await?;
    let beta = ProjectGraph::ensure(ctx, uuid::Uuid::new_v4(), "beta").await?;
    Ok(Two { alpha, beta })
}

/// alpha and beta over one store in a file in `folder`, which gives out several connections at
/// once, as the daemon's store does: a command or a reading gets one while a write that a test has
/// paused holds another, where a store in memory has the one.
async fn two_in(folder: &tempfile::TempDir) -> Result<Two> {
    two_over(SqliteStorageEngine::open(folder.path().join("store.sqlite")).await?).await
}

/// alpha and beta over one store in memory that holds more records than SQLite takes values in one
/// statement, and no record of a conversation (`common`): `before` makes what the store holds of
/// the models fwd had before the key, then the cap is lowered. Gives what `before` gives.
async fn two_over_the_cap<T>(before: impl AsyncFnOnce(&Two) -> Result<T>) -> Result<(Two, T)> {
    let (store, cap) = common::store_to_cap().await?;
    let t = two_over(store).await?;
    let made = before(&t).await?;
    cap.lower().await?;
    Ok((t, made))
}

/// What the app's record lists, the latest first.
fn lists(conversations: &[&str]) -> AppRecord {
    AppRecord::Lists(conversations.iter().map(|c| c.to_string()).collect())
}

/// The key of the session a command runs in that carries `conversation` and the app's id `app`, the
/// app's record listing what `record` says, and what recording it left behind, as the CLI finds and
/// writes it.
async fn command(
    graph: &ProjectGraph,
    conversation: &str,
    app: Option<&str>,
    record: AppRecord,
) -> Result<(Key, Vec<LeftBehind>)> {
    let found = session_key::find(graph, conversation, app, |_| record).await?;
    let left = match found.recording {
        Some(recording) => recording.write(graph).await?,
        None => Vec::new(),
    };
    Ok((found.key, left))
}

/// The key a command finds where the graph answers alone: reading the app's record would fail it.
async fn recorded_key(graph: &ProjectGraph, conversation: &str, app: Option<&str>) -> Result<Key> {
    let found = session_key::find(graph, conversation, app, |app| panic!("the app's record of {app} was read")).await?;
    assert!(found.recording.is_none(), "nothing to record");
    Ok(found.key)
}

fn app_key() -> Key {
    Key { id: X.into(), origin: Origin::App }
}

/// Names the agent `subject` runs as `name` in `graph`'s project, with `role`.
async fn name(graph: &ProjectGraph, subject: &str, name: &str, role: AgentRole) -> Result<EntityId> {
    ops::add_principal(graph, name, Some(role), None, None, None, Some(subject)).await
}

/// The principal a command carrying `subject` acts as in `graph`'s project.
async fn acting(graph: &ProjectGraph, subject: &str) -> Result<Option<EntityId>> {
    subject::caller(graph, subject, None).await
}

/// `fwd principal add <name>`, with `role` where one is given, as the agent `subject` runs it in
/// `graph`'s project, acting as the principal bound to it: how a retired principal comes back.
async fn add_as(graph: &ProjectGraph, subject: &str, name: &str, role: Option<AgentRole>) -> Result<EntityId> {
    let acting = acting(graph, subject).await?;
    ops::add_principal(graph, name, role, None, None, acting, Some(subject)).await
}

async fn bound_subject(graph: &ProjectGraph, principal: EntityId) -> Result<Option<String>> {
    Ok(graph.get::<PrincipalView>(principal).await?.subject()?)
}

/// Binds `principal`, of `graph`'s project, to `subject`, as a move does.
async fn bind(graph: &ProjectGraph, principal: EntityId, subject: &str) -> Result<()> {
    let trx = graph.begin();
    trx.edit(&graph.get::<PrincipalView>(principal).await?)?.subject()?.set(&Some(subject.to_string()))?;
    Ok(trx.commit().await?)
}

/// Undoes each record of `conversation`, as the back-out undoes one.
async fn undo_records(graph: &ProjectGraph, conversation: &str) -> Result<()> {
    for record in graph.sessions_of_conversation(conversation).await? {
        let trx = graph.graph_of(&record)?.begin();
        trx.edit(&record)?.undone()?.set(&Some(fwd_core::now_ms()))?;
        trx.commit().await?;
    }
    Ok(())
}

/// The principals of `graph`'s project bound to `subject`, in id order.
async fn bound_to(graph: &ProjectGraph, subject: &str) -> Result<Vec<EntityId>> {
    let principals = ops::principals(graph).await?;
    let mut bound: Vec<EntityId> = subject::bound_to(&principals, subject).iter().map(|p| p.id()).collect();
    bound.sort();
    Ok(bound)
}

/// How many conversations the node records, in every project, undone or not.
async fn records(t: &Two) -> Result<usize> {
    Ok(t.alpha.all::<SessionConversationView>().await?.len() + t.beta.all::<SessionConversationView>().await?.len())
}

fn under(key: &str, agent: &str) -> String {
    subject::claude_code(key, agent).expect("a subject")
}

/// Moves to `subject` what the catch-up finds for it in `graph`'s project, as a command that found
/// no principal under it does: whether it moved one.
async fn catch_up(graph: &ProjectGraph, subject: &str) -> Result<bool> {
    let found = session_key::catch_up(graph, subject, &ops::principals(graph).await?).await?;
    let moved = found.moves();
    found.commit(graph).await?;
    Ok(moved)
}

/// What the command says whose catch-up moves to `subject` what it finds for it in `graph`'s
/// project, once it has moved it.
async fn catch_up_says(graph: &ProjectGraph, subject: &str) -> Result<Vec<CaughtUp>> {
    session_key::catch_up(graph, subject, &ops::principals(graph).await?).await?.commit(graph).await
}

/// Runs `task` as far as its next pause, so that a test runs a command of a session beside it, as
/// a hook of a running session runs beside the back-out, or reads what the store holds meanwhile:
/// its answer, once it has ended.
async fn step<T>(task: &mut Pin<&mut impl Future<Output = T>>) -> Option<T> {
    match std::future::poll_fn(|cx| Poll::Ready(task.as_mut().poll(cx))).await {
        Poll::Ready(answer) => Some(answer),
        Poll::Pending => None,
    }
}

/// Waits a few milliseconds, the unit a conversation's first command and a principal's last write
/// are dated in, so that what is dated next is dated later.
async fn later() {
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
}

#[tokio::test]
async fn the_key_is_the_apps_id_where_its_record_lists_the_conversation_and_says_why_not_elsewhere() -> Result<()> {
    let t = two().await?;
    assert_eq!(command(&t.alpha, C1, Some(X), lists(&[C1])).await?.0, app_key());
    let not_listed = Origin::NotVouched { app_session: X.into(), why: NotVouched::NotListed, known: true };
    let nested = command(&t.alpha, NESTED, Some(X), lists(&[C1])).await?.0;
    assert_eq!(nested, Key { id: NESTED.into(), origin: not_listed });
    let unread = Origin::NotVouched { app_session: Y.into(), why: NotVouched::Unread, known: false };
    assert_eq!(command(&t.alpha, C2, Some(Y), AppRecord::Unread).await?.0, Key { id: C2.into(), origin: unread });
    let in_a_terminal = recorded_key(&t.alpha, C3, None).await?;
    assert_eq!(in_a_terminal, Key { id: C3.into(), origin: Origin::Conversation });
    assert_eq!(records(&t).await?, 1, "only the conversation the record lists is recorded");
    Ok(())
}

/// The rewind: an agent named in the first conversation acts as the same principal in the next, the
/// next is recorded once and the app's record is not read for it again, and whatever names either
/// conversation or the key finds the same session, kept across its conversations.
#[tokio::test]
async fn an_agent_named_in_one_conversation_acts_as_itself_in_the_next() -> Result<()> {
    let t = two().await?;
    command(&t.alpha, C1, Some(X), lists(&[C1])).await?;
    let lead = name(&t.alpha, &under(X, MAIN), "lead-sam", AgentRole::Lead).await?;
    assert_eq!(command(&t.alpha, C2, Some(X), lists(&[C2, C1])).await?.0, app_key());
    assert_eq!(acting(&t.alpha, &under(X, MAIN)).await?, Some(lead));
    assert_eq!(records(&t).await?, 2);
    assert_eq!(recorded_key(&t.alpha, C2, Some(X)).await?, app_key());
    assert_eq!(records(&t).await?, 2, "a conversation is recorded once");
    for named in [C1, C2, X] {
        assert_eq!(session_key::named(&t.alpha, named).await?, app_key(), "{named}");
    }
    Ok(())
}

/// A subagent is an identity of its own under its session (D212): named in one conversation, it
/// acts as itself in the next, and the session's own thread does not act as it.
#[tokio::test]
async fn a_subagent_named_in_one_conversation_acts_as_itself_in_the_next() -> Result<()> {
    let t = two().await?;
    command(&t.alpha, C1, Some(X), lists(&[C1])).await?;
    let sub = name(&t.alpha, &under(X, "a7b8a42"), "impl-ana", AgentRole::Implementer).await?;
    command(&t.alpha, C2, Some(X), lists(&[C2, C1])).await?;
    assert_eq!(acting(&t.alpha, &under(X, "a7b8a42")).await?, Some(sub));
    assert_eq!(acting(&t.alpha, &under(X, MAIN)).await?, None);
    Ok(())
}

/// A recorded conversation is the session's for a command that carries no app id, as an older
/// stamp does; one no command recorded keeps its own id, as an address naming it does.
#[tokio::test]
async fn a_recorded_conversation_without_the_apps_id_is_the_sessions_and_an_unknown_one_is_its_own() -> Result<()> {
    let t = two().await?;
    command(&t.alpha, C1, Some(X), lists(&[C1])).await?;
    assert_eq!(recorded_key(&t.alpha, C1, None).await?, app_key());
    let unknown = Key { id: NESTED.into(), origin: Origin::Conversation };
    assert_eq!(recorded_key(&t.alpha, NESTED, None).await?, unknown);
    assert_eq!(session_key::named(&t.alpha, NESTED).await?, unknown);
    Ok(())
}

/// Principals bound under a conversation's id, as every principal was before the app's id was read,
/// move to the key once, in every project, as the first command that carries the conversation with
/// the key records it; a second command reads the graph alone and writes nothing. A retired
/// principal moves too, and a Codex thread's subject is no Claude Code agent's.
#[tokio::test]
async fn principals_bound_under_a_conversations_id_move_to_the_key_once_in_every_project() -> Result<()> {
    let t = two().await?;
    let lead = name(&t.alpha, &under(C1, MAIN), "lead-sam", AgentRole::Lead).await?;
    let sub = name(&t.alpha, &under(C1, "a7b8a42"), "impl-ana", AgentRole::Implementer).await?;
    let gone = name(&t.alpha, &under(C1, "a0ld"), "impl-gone", AgentRole::Implementer).await?;
    ops::retire_principal(&t.alpha, "impl-gone").await?;
    let their_lead = name(&t.beta, &under(C1, MAIN), "lead-sam", AgentRole::Lead).await?;
    let codex = name(&t.alpha, &format!("codex:{C1}/{C1}"), "lead-codex", AgentRole::Lead).await?;

    assert_eq!(command(&t.alpha, C1, Some(X), lists(&[C1])).await?, (app_key(), Vec::new()));
    assert_eq!(bound_subject(&t.alpha, lead).await?, Some(under(X, MAIN)));
    assert_eq!(bound_subject(&t.alpha, sub).await?, Some(under(X, "a7b8a42")));
    assert_eq!(bound_subject(&t.beta, their_lead).await?, Some(under(X, MAIN)), "in the other project too");
    assert_eq!(bound_subject(&t.alpha, gone).await?, Some(under(X, "a0ld")), "a retired principal moves too");
    assert_eq!(bound_subject(&t.alpha, codex).await?, Some(format!("codex:{C1}/{C1}")));
    assert_eq!(records(&t).await?, 1);

    assert_eq!(recorded_key(&t.alpha, C1, Some(X)).await?, app_key());
    assert_eq!(recorded_key(&t.beta, C1, Some(X)).await?, app_key());
    assert_eq!(records(&t).await?, 1, "nothing was recorded again");
    Ok(())
}

/// A session that met this build only after a rewind: its agent was named in the earlier
/// conversation, which the app's record lists and no command carried with the key. The first
/// command records it with its own conversation and moves its principal; a listed conversation
/// recorded for another session is left alone.
#[tokio::test]
async fn a_principal_under_an_earlier_listed_conversation_moves_at_first_contact() -> Result<()> {
    let t = two().await?;
    let lead = name(&t.alpha, &under(C1, MAIN), "lead-sam", AgentRole::Lead).await?;
    assert_eq!(command(&t.alpha, C2, Some(X), lists(&[C2, C1])).await?, (app_key(), Vec::new()));
    assert_eq!(bound_subject(&t.alpha, lead).await?, Some(under(X, MAIN)));
    assert_eq!(session_key::named(&t.alpha, C1).await?, app_key(), "the earlier conversation is recorded too");
    command(&t.beta, NESTED, Some(Y), lists(&[NESTED])).await?;
    command(&t.alpha, C3, Some(X), lists(&[C3, NESTED])).await?;
    assert_eq!(recorded_key(&t.alpha, NESTED, None).await?, Key { id: Y.into(), origin: Origin::App });
    // So is one two other sessions claim, whose refusal is for a command that carries it.
    let claimed = "55555555-5555-4555-8555-555555555555";
    for (graph, session) in [(&t.alpha, Y), (&t.beta, "local_third")] {
        let trx = graph.begin();
        let record = SessionConversation {
            project: graph.project(),
            conversation: claimed.into(),
            session: session.into(),
            first_carried: Some(1),
            undone: None,
        };
        trx.create(&record).await?;
        trx.commit().await?;
    }
    let later = "66666666-6666-4666-8666-666666666666";
    assert_eq!(command(&t.alpha, later, Some(X), lists(&[later, claimed])).await?.0, app_key());
    Ok(())
}

/// Where a principal that is not retired holds the agent's place under the key, the one under the
/// conversation stays, and what stays is said: naming both, and that the agent acts as the one
/// under the key.
#[tokio::test]
async fn a_principal_beside_an_active_one_under_the_key_stays_and_is_said() -> Result<()> {
    let t = two().await?;
    let sam = name(&t.alpha, &under(X, MAIN), "lead-sam", AgentRole::Lead).await?;
    let other = name(&t.alpha, &under(C2, MAIN), "impl-other", AgentRole::Implementer).await?;
    let (_, left) = command(&t.alpha, C2, Some(X), lists(&[C2])).await?;
    let expected = LeftBehind {
        project: "alpha".into(),
        principal: "impl-other".into(),
        subject: under(C2, MAIN),
        kept_out_by: "lead-sam".into(),
        why: Why::AgentTaken,
    };
    assert_eq!(left, vec![expected.clone()]);
    assert_eq!(
        expected.to_string(),
        format!("in project alpha, @impl-other stays bound to {}, since @lead-sam is bound to the same agent under its session's key and is not retired: the agent acts as @lead-sam", under(C2, MAIN))
    );
    assert_eq!(bound_subject(&t.alpha, other).await?, Some(under(C2, MAIN)));
    assert_eq!(acting(&t.alpha, &under(X, MAIN)).await?, Some(sam));
    Ok(())
}

/// A principal the move to the key left behind is its agent's again once the one that kept it out
/// is retired, and the command that moves it says so. The thread named itself before the key, was
/// rewound, and named itself anew without succeeding the first: the first command of the later
/// conversation moved the later principal to the key and left the earlier one behind, saying that
/// the thread acts as the later. The thread retires the later one. Its next command moves the
/// earlier one to the key, and says which principal, the conversation it was bound under, and that
/// the thread acts as it now.
#[tokio::test]
async fn a_principal_left_behind_moves_once_the_one_that_kept_it_out_is_retired_and_the_command_says_so() -> Result<()>
{
    let t = two().await?;
    let old = name(&t.alpha, &under(C1, MAIN), "impl-old", AgentRole::Implementer).await?;
    let sam = name(&t.alpha, &under(C2, MAIN), "lead-sam", AgentRole::Lead).await?;
    let (_, left) = command(&t.alpha, C2, Some(X), lists(&[C2, C1])).await?;
    let said: Vec<(&str, &str)> = left.iter().map(|l| (l.principal.as_str(), l.kept_out_by.as_str())).collect();
    assert_eq!(said, vec![("impl-old", "lead-sam")]);
    assert_eq!(acting(&t.alpha, &under(X, MAIN)).await?, Some(sam));

    ops::retire_principal(&t.alpha, "lead-sam").await?;
    let moved = CaughtUp {
        project: "alpha".into(),
        principal: "impl-old".into(),
        conversation: C1.into(),
        subject: under(X, MAIN),
    };
    assert_eq!(catch_up_says(&t.alpha, &under(X, MAIN)).await?, vec![moved.clone()]);
    assert_eq!(
        moved.to_string(),
        format!("in project alpha, @impl-old was bound under the conversation {C1} of its session, and is bound to {} now, the same agent under the session's key, where no principal that is not retired was bound: the agent acts as @impl-old now", under(X, MAIN))
    );
    assert_eq!(acting(&t.alpha, &under(X, MAIN)).await?, Some(old));
    Ok(())
}

/// The window before the app writes a new conversation down: the agent, keyed by the conversation,
/// named itself as its principal's successor, which retired that one. A retired principal holds no
/// place, so once the app lists the conversation the successor moves to the key and the agent acts
/// as it, not as the one it retired. Its job done, the successor retires too: both principals bound
/// to the agent are retired, and it is still named, as the successor, which wrote last.
#[tokio::test]
async fn a_successor_named_before_the_app_listed_its_conversation_is_the_one_the_agent_acts_as() -> Result<()> {
    let t = two().await?;
    command(&t.alpha, C1, Some(X), lists(&[C1])).await?;
    name(&t.alpha, &under(X, MAIN), "lead-sam", AgentRole::Lead).await?;
    let (early, _) = command(&t.alpha, C2, Some(X), lists(&[C1])).await?;
    assert_eq!(early.id, C2, "not listed yet");
    // The successor is named a moment after lead-sam, so that it is the one that wrote last.
    later().await;
    let done =
        ops::add_successor(&t.alpha, "lead-sam2", None, None, None, None, Some(&under(C2, MAIN)), "lead-sam").await?;
    assert_eq!(command(&t.alpha, C2, Some(X), lists(&[C2, C1])).await?, (app_key(), Vec::new()));
    assert_eq!(acting(&t.alpha, &under(X, MAIN)).await?, Some(done.successor));
    ops::retire_principal(&t.alpha, "lead-sam2").await?;
    assert_eq!(acting(&t.alpha, &under(X, MAIN)).await?, Some(done.successor));
    Ok(())
}

/// A session has one lead (D119): a lead bound under a conversation's id stays there when another
/// lead of the session is bound under the key, and what stays is said; a second lead named in a
/// later conversation is refused as before.
#[tokio::test]
async fn no_move_and_no_naming_gives_a_session_a_second_lead() -> Result<()> {
    let t = two().await?;
    name(&t.alpha, &under(X, MAIN), "lead-sam", AgentRole::Lead).await?;
    let other = name(&t.alpha, &under(C2, "a1"), "lead-other", AgentRole::Lead).await?;
    let (_, left) = command(&t.alpha, C2, Some(X), lists(&[C2])).await?;
    assert_eq!(left.len(), 1);
    let first = &left[0];
    assert_eq!(
        (first.principal.as_str(), first.kept_out_by.as_str(), first.why),
        ("lead-other", "lead-sam", Why::SecondLead)
    );
    assert_eq!(
        first.to_string(),
        format!("in project alpha, @lead-other stays bound to {}, since it holds lead and its session has a lead already, @lead-sam, and a session has one lead: its agent does not act as @lead-other under the session's key", under(C2, "a1"))
    );
    assert_eq!(bound_subject(&t.alpha, other).await?, Some(under(C2, "a1")));
    let refused = name(&t.alpha, &under(X, "a2"), "lead-two", AgentRole::Lead).await.expect_err("a second lead");
    assert!(format!("{refused:#}").contains("has a lead already, @lead-sam"), "{refused:#}");
    Ok(())
}

/// A subagent retired its principal when its job ended, in the conversation it was named in; the
/// session met this build after a rewind. The first command moves the retired principal to the key,
/// so that the subagent, resumed in the later conversation, acts as it, retired, as a build from
/// before the key has it act in its own conversation, and `fwd principal add`, run as it, brings it
/// back there, bound under the key.
#[tokio::test]
async fn a_subagents_retired_principal_moves_to_the_key_and_comes_back_there() -> Result<()> {
    let t = two().await?;
    let done = name(&t.alpha, &under(C1, "a1"), "impl-done", AgentRole::Implementer).await?;
    ops::retire_principal(&t.alpha, "impl-done").await?;
    assert_eq!(command(&t.alpha, C2, Some(X), lists(&[C2, C1])).await?, (app_key(), Vec::new()));
    assert_eq!(bound_subject(&t.alpha, done).await?, Some(under(X, "a1")));
    assert_eq!(acting(&t.alpha, &under(X, "a1")).await?, Some(done));
    assert_eq!(add_as(&t.alpha, &under(X, "a1"), "impl-done", Some(AgentRole::Implementer)).await?, done);
    let back = t.alpha.get::<PrincipalView>(done).await?;
    assert!(back.active()?, "brought back");
    assert_eq!(back.subject()?, Some(under(X, "a1")));
    Ok(())
}

/// A retired principal holds no agent's place against one that is not retired. An agent with a
/// retired principal under the conversation the command carries and one that is not retired under
/// another listed conversation acts as the one that is not retired, which moves to the key, while
/// the retired one stays where it is, unsaid. Nor does a retired principal move where any principal,
/// retired or not, is bound to its agent under the key. A retired one with no rival moves.
#[tokio::test]
async fn a_retired_principal_never_takes_the_place_of_one_that_is_not_retired() -> Result<()> {
    let t = two().await?;
    let gone = name(&t.alpha, &under(C1, "a1"), "impl-gone", AgentRole::Implementer).await?;
    ops::retire_principal(&t.alpha, "impl-gone").await?;
    let here = name(&t.alpha, &under(C2, "a1"), "impl-here", AgentRole::Implementer).await?;
    let held = name(&t.alpha, &under(X, "a2"), "impl-held", AgentRole::Implementer).await?;
    ops::retire_principal(&t.alpha, "impl-held").await?;
    let stale = name(&t.alpha, &under(C2, "a2"), "impl-stale", AgentRole::Implementer).await?;
    ops::retire_principal(&t.alpha, "impl-stale").await?;
    let alone = name(&t.alpha, &under(C1, "a3"), "impl-alone", AgentRole::Implementer).await?;
    ops::retire_principal(&t.alpha, "impl-alone").await?;

    // The command carries C1, an earlier conversation resumed, so the retired one is reached first.
    assert_eq!(command(&t.alpha, C1, Some(X), lists(&[C2, C1])).await?, (app_key(), Vec::new()));
    assert_eq!(bound_subject(&t.alpha, here).await?, Some(under(X, "a1")));
    assert_eq!(bound_subject(&t.alpha, gone).await?, Some(under(C1, "a1")));
    assert_eq!(acting(&t.alpha, &under(X, "a1")).await?, Some(here));
    assert_eq!(bound_subject(&t.alpha, stale).await?, Some(under(C2, "a2")));
    assert_eq!(acting(&t.alpha, &under(X, "a2")).await?, Some(held));
    assert_eq!(bound_subject(&t.alpha, alone).await?, Some(under(X, "a3")));
    Ok(())
}

/// A session's own thread whose lead was succeeded after a rewind, and whose successor retired in
/// turn, has a retired principal under each of its earlier conversations and none that is not
/// retired. The one under the latest conversation the app's record lists moves to the key, and the
/// thread acts as it, as a build from before the key had it act in that conversation; the earlier
/// one stays where it is, unsaid.
#[tokio::test]
async fn an_own_thread_with_only_retired_principals_acts_as_the_one_under_its_latest_conversation() -> Result<()> {
    let t = two().await?;
    let first = name(&t.alpha, &under(C1, MAIN), "lead-one", AgentRole::Lead).await?;
    let second =
        ops::add_successor(&t.alpha, "lead-two", None, None, None, None, Some(&under(C2, MAIN)), "lead-one").await?;
    ops::retire_principal(&t.alpha, "lead-two").await?;
    assert_eq!(command(&t.alpha, C3, Some(X), lists(&[C3, C2, C1])).await?, (app_key(), Vec::new()));
    assert_eq!(bound_subject(&t.alpha, second.successor).await?, Some(under(X, MAIN)));
    assert_eq!(bound_subject(&t.alpha, first).await?, Some(under(C1, MAIN)));
    assert_eq!(acting(&t.alpha, &under(X, MAIN)).await?, Some(second.successor));
    Ok(())
}

/// A subagent with a retired principal under each of two conversations, resumed in the earlier one:
/// the principal under the conversation the command carries moves to the key, ahead of the one
/// under the later conversation, which the app's record lists first and which stays where it is.
/// The subagent acts as the one a build from before the key had it act as in the conversation it
/// runs in.
#[tokio::test]
async fn of_an_agents_retired_principals_the_one_under_the_carried_conversation_moves() -> Result<()> {
    let t = two().await?;
    let carried = name(&t.alpha, &under(C1, "a1"), "impl-carried", AgentRole::Implementer).await?;
    ops::retire_principal(&t.alpha, "impl-carried").await?;
    let other = name(&t.alpha, &under(C2, "a1"), "impl-other", AgentRole::Implementer).await?;
    ops::retire_principal(&t.alpha, "impl-other").await?;
    assert_eq!(command(&t.alpha, C1, Some(X), lists(&[C2, C1])).await?, (app_key(), Vec::new()));
    assert_eq!(bound_subject(&t.alpha, carried).await?, Some(under(X, "a1")));
    assert_eq!(bound_subject(&t.alpha, other).await?, Some(under(C2, "a1")));
    assert_eq!(acting(&t.alpha, &under(X, "a1")).await?, Some(carried));
    Ok(())
}

/// Two retired principals bound to one agent under one conversation, as two `fwd principal add`s at
/// once, both retired since, leave them: the one the agent acts as there, the one that wrote last,
/// moves to the key, though the other's name sorts first, and the other stays where it is.
#[tokio::test]
async fn of_retired_principals_bound_to_one_agent_under_one_conversation_the_one_it_acts_as_moves() -> Result<()> {
    let t = two().await?;
    let first = name(&t.alpha, &under(C1, "a1"), "impl-a", AgentRole::Implementer).await?;
    later().await;
    let last = name(&t.alpha, &under(C1, "a1"), "impl-b", AgentRole::Implementer).await?;
    ops::retire_principal(&t.alpha, "impl-a").await?;
    ops::retire_principal(&t.alpha, "impl-b").await?;
    assert_eq!(acting(&t.alpha, &under(C1, "a1")).await?, Some(last), "keyed by its conversation");
    assert_eq!(command(&t.alpha, C1, Some(X), lists(&[C1])).await?, (app_key(), Vec::new()));
    assert_eq!(bound_to(&t.alpha, &under(X, "a1")).await?, vec![last]);
    assert_eq!(bound_to(&t.alpha, &under(C1, "a1")).await?, vec![first]);
    assert_eq!(acting(&t.alpha, &under(X, "a1")).await?, Some(last));
    Ok(())
}

/// A session has one lead (D119), and a retired lead leads nothing: moved to the key beside the
/// session's lead, a retired lead gives the session no second one, and brought back it holds lead
/// again only where the session has no other, as any principal coming back does; it comes back with
/// another role.
#[tokio::test]
async fn a_retired_lead_moved_to_the_key_comes_back_as_lead_only_where_its_session_has_none() -> Result<()> {
    let t = two().await?;
    let old = name(&t.alpha, &under(C1, MAIN), "lead-old", AgentRole::Lead).await?;
    ops::retire_principal(&t.alpha, "lead-old").await?;
    name(&t.alpha, &under(C2, "a1"), "lead-sub", AgentRole::Lead).await?;
    assert_eq!(command(&t.alpha, C2, Some(X), lists(&[C2, C1])).await?, (app_key(), Vec::new()));
    assert_eq!(acting(&t.alpha, &under(X, MAIN)).await?, Some(old));
    let refused = add_as(&t.alpha, &under(X, MAIN), "lead-old", None).await.expect_err("a second lead");
    assert!(format!("{refused:#}").contains("has a lead already, @lead-sub"), "{refused:#}");
    assert_eq!(add_as(&t.alpha, &under(X, MAIN), "lead-old", Some(AgentRole::Implementer)).await?, old);
    Ok(())
}

/// A conversation recorded for one session that the app's record of another lists is refused,
/// naming both; one that record does not list keeps its own id, the recorded session's principal
/// out of reach; and a principal under a conversation the record does not list stays.
#[tokio::test]
async fn no_session_takes_another_sessions_principals() -> Result<()> {
    let t = two().await?;
    command(&t.alpha, C1, Some(X), lists(&[C1])).await?;
    let lead = name(&t.alpha, &under(X, MAIN), "lead-sam", AgentRole::Lead).await?;
    let refused = command(&t.alpha, C1, Some(Y), lists(&[C1])).await.expect_err("two sessions");
    let disagree = refused.downcast_ref::<SessionsDisagree>().expect("the typed refusal");
    assert_eq!(disagree.sessions.len(), 2);
    assert!(refused.to_string().contains(X) && refused.to_string().contains(Y), "{refused}");
    let (stranger, _) = command(&t.alpha, C1, Some(Y), lists(&[NESTED])).await?;
    let not_listed = Origin::NotVouched { app_session: Y.into(), why: NotVouched::NotListed, known: false };
    assert_eq!(stranger, Key { id: C1.into(), origin: not_listed });
    assert_eq!(acting(&t.alpha, &under(&stranger.id, MAIN)).await?, None);
    assert_eq!(acting(&t.alpha, &under(X, MAIN)).await?, Some(lead));
    let left = name(&t.alpha, &under(NESTED, "a1"), "impl-left", AgentRole::Implementer).await?;
    command(&t.alpha, C2, Some(X), lists(&[C2, C1])).await?;
    assert_eq!(bound_subject(&t.alpha, left).await?, Some(under(NESTED, "a1")));
    Ok(())
}

/// A conversation recorded in one project finds the session in every other.
#[tokio::test]
async fn a_conversation_recorded_in_one_project_finds_the_sessions_principal_in_another() -> Result<()> {
    let t = two().await?;
    command(&t.beta, C1, Some(X), lists(&[C1])).await?;
    let their_lead = name(&t.beta, &under(X, MAIN), "lead-sam", AgentRole::Lead).await?;
    command(&t.alpha, C2, Some(X), lists(&[C2, C1])).await?;
    assert_eq!(t.alpha.all::<SessionConversationView>().await?.len(), 1, "C2 was recorded in alpha");
    let hook = recorded_key(&t.beta, C2, None).await?;
    assert_eq!(acting(&t.beta, &under(&hook.id, MAIN)).await?, Some(their_lead));
    Ok(())
}

/// A conversation recorded for two sessions, as two commands recording it at once with different
/// keys could leave it, belongs to neither: fwd refuses to guess, naming both.
#[tokio::test]
async fn a_conversation_recorded_for_two_sessions_is_refused_naming_both() -> Result<()> {
    let t = two().await?;
    for (graph, session) in [(&t.alpha, X), (&t.beta, Y)] {
        let trx = graph.begin();
        let record = SessionConversation {
            project: graph.project(),
            conversation: C1.into(),
            session: session.into(),
            first_carried: Some(1),
            undone: None,
        };
        trx.create(&record).await?;
        trx.commit().await?;
    }
    let refused = session_key::named(&t.alpha, C1).await.expect_err("refused");
    let several = refused.downcast_ref::<SessionsDisagree>().expect("the typed refusal");
    assert_eq!(several.sessions.len(), 2);
    assert!(refused.to_string().contains(&format!("{X}, for which fwd records it and {Y}")), "{refused}");
    Ok(())
}

/// A principal bound under a recorded conversation's id after the conversation was recorded, by an
/// older build or in the window before the app listed it, is moved by the agent's next command that
/// finds no principal under the key, in the project it runs in; another agent's straggler is its own
/// agent's to catch up.
#[tokio::test]
async fn a_straggler_bound_after_its_conversation_was_recorded_is_moved_by_the_agents_next_command() -> Result<()> {
    let t = two().await?;
    command(&t.alpha, C1, Some(X), lists(&[C1])).await?;
    let late = name(&t.alpha, &under(C1, MAIN), "lead-late", AgentRole::Lead).await?;
    assert!(catch_up(&t.alpha, &under(X, MAIN)).await?);
    assert_eq!(acting(&t.alpha, &under(X, MAIN)).await?, Some(late));
    assert!(!catch_up(&t.alpha, &under(X, MAIN)).await?);
    let sub = name(&t.alpha, &under(C1, "a1"), "impl-late", AgentRole::Implementer).await?;
    assert!(!catch_up(&t.alpha, &under(X, MAIN)).await?);
    assert_eq!(bound_subject(&t.alpha, sub).await?, Some(under(C1, "a1")));
    // A subagent that never named itself has no principal of its id anywhere: nothing to move.
    assert!(!catch_up(&t.alpha, &under(X, "a2")).await?);
    Ok(())
}

/// The catch-up takes those of a session's conversations that no command has carried, which
/// nothing dates, by their ids, the greater first, in whatever order their records are read. An
/// older build bound a principal to one subagent under each of five such conversations, recorded
/// in neither order of their ids. The subagent's next command moves the principal under the
/// conversation with the greatest id, and leaves the other four behind in the order it came to
/// them, their conversations' ids descending: an answer that only one of the 120 orders five
/// records can be read in gives.
#[tokio::test]
async fn the_catch_up_takes_conversations_no_command_carried_by_their_ids() -> Result<()> {
    let t = two().await?;
    let (fourth, fifth) = ("44444444-4444-4444-8444-444444444444", "55555555-5555-4555-8555-555555555555");
    let carried = "66666666-6666-4666-8666-666666666666";
    command(&t.alpha, carried, Some(X), lists(&[carried, C3, C1, fifth, C2, fourth])).await?;
    let under_each = [(C1, "impl-1"), (C2, "impl-2"), (C3, "impl-3"), (fourth, "impl-4"), (fifth, "impl-5")];
    for (conversation, handle) in under_each {
        name(&t.alpha, &under(conversation, "a1"), handle, AgentRole::Implementer).await?;
    }
    let found = session_key::catch_up(&t.alpha, &under(X, "a1"), &ops::principals(&t.alpha).await?).await?;
    let left: Vec<&str> = found.left.iter().map(|behind| behind.principal.as_str()).collect();
    assert_eq!(left, ["impl-4", "impl-3", "impl-2", "impl-1"]);
    let moved: Vec<String> = found.commit(&t.alpha).await?.into_iter().map(|moved| moved.principal).collect();
    assert_eq!(moved, ["impl-5"]);
    Ok(())
}

/// A principal an older build bound under a recorded conversation's id, after the conversation was
/// recorded, and retired there is moved by its agent's next command that finds no principal under
/// the key, as one that is not retired is, and the command says nothing of it. Where a retired
/// principal is bound to the agent under the key already, the command moves nothing: the one under
/// the conversation stays, and the agent acts as the one under the key.
#[tokio::test]
async fn a_retired_straggler_is_moved_by_its_agents_next_command_where_nothing_holds_its_place() -> Result<()> {
    let t = two().await?;
    command(&t.alpha, C1, Some(X), lists(&[C1])).await?;
    let late = name(&t.alpha, &under(C1, "a1"), "impl-late", AgentRole::Implementer).await?;
    ops::retire_principal(&t.alpha, "impl-late").await?;
    assert_eq!(catch_up_says(&t.alpha, &under(X, "a1")).await?, Vec::new());
    assert_eq!(bound_subject(&t.alpha, late).await?, Some(under(X, "a1")));
    assert_eq!(acting(&t.alpha, &under(X, "a1")).await?, Some(late));
    let held = name(&t.alpha, &under(X, "a2"), "impl-held", AgentRole::Implementer).await?;
    ops::retire_principal(&t.alpha, "impl-held").await?;
    let stale = name(&t.alpha, &under(C1, "a2"), "impl-stale", AgentRole::Implementer).await?;
    ops::retire_principal(&t.alpha, "impl-stale").await?;
    assert!(!catch_up(&t.alpha, &under(X, "a2")).await?);
    assert_eq!(bound_subject(&t.alpha, stale).await?, Some(under(C1, "a2")));
    assert_eq!(acting(&t.alpha, &under(X, "a2")).await?, Some(held));
    Ok(())
}

/// A subagent's retired principal moved to the key. An older build then named the subagent anew
/// under its conversation, recorded already, and the subagent's next command moved that principal
/// beside the retired one, which holds no place against it. Its job done, the subagent retired that
/// one too: only retired principals are bound to it, and it is still named, as the one that wrote
/// last, which `fwd principal add`, run as it, brings back.
#[tokio::test]
async fn an_agent_left_with_only_retired_principals_acts_as_the_one_that_wrote_last_and_comes_back() -> Result<()> {
    let t = two().await?;
    let first = name(&t.alpha, &under(C1, "a1"), "impl-first", AgentRole::Implementer).await?;
    ops::retire_principal(&t.alpha, "impl-first").await?;
    command(&t.alpha, C1, Some(X), lists(&[C1])).await?;
    assert_eq!(bound_subject(&t.alpha, first).await?, Some(under(X, "a1")));
    // Named a moment after the first, so that it is the one that wrote last.
    later().await;
    let second = name(&t.alpha, &under(C1, "a1"), "impl-second", AgentRole::Implementer).await?;
    assert!(catch_up(&t.alpha, &under(X, "a1")).await?);
    assert_eq!(bound_subject(&t.alpha, second).await?, Some(under(X, "a1")));
    assert_eq!(acting(&t.alpha, &under(X, "a1")).await?, Some(second));
    ops::retire_principal(&t.alpha, "impl-second").await?;
    assert_eq!(acting(&t.alpha, &under(X, "a1")).await?, Some(second));
    assert_eq!(add_as(&t.alpha, &under(X, "a1"), "impl-second", None).await?, second);
    assert!(t.alpha.get::<PrincipalView>(second).await?.active()?, "brought back");
    assert_eq!(bound_subject(&t.alpha, first).await?, Some(under(X, "a1")), "the other stays bound, retired");
    Ok(())
}

/// The moves of every project and the records of a first contact are one commit, so that a command
/// cut off at any moment leaves all of them made or none. Run a step at a time, the first contact
/// is never found with the other project's lead under the key and its own project's under the
/// conversation still, nor with a lead under the key while no record names the session, where the
/// back-out, which finds the sessions by their records, would leave it. At each pause the test
/// reads what the store holds in the order a move made project by project would write it, the other
/// project's lead, then its own project's, then the records, so that a commit that lands between
/// two readings shows in the later one alone, which neither assertion forbids. Another session is
/// recorded first: the store makes the table of the conversations' records with the first of them,
/// a reader of them waits until it is made, and the first contact this test has paused would be the
/// one making it.
#[tokio::test]
async fn a_first_contact_moves_every_projects_principals_and_records_the_session_in_one_commit() -> Result<()> {
    let folder = tempfile::tempdir()?;
    let t = two_in(&folder).await?;
    command(&t.alpha, C2, Some(Y), lists(&[C2])).await?;
    let lead = name(&t.alpha, &under(C1, MAIN), "lead-sam", AgentRole::Lead).await?;
    let their_lead = name(&t.beta, &under(C1, MAIN), "lead-sam", AgentRole::Lead).await?;
    let found = session_key::find(&t.alpha, C1, Some(X), |_| lists(&[C1])).await?;
    let mut first_contact = std::pin::pin!(found.recording.expect("to record").write(&t.alpha));
    let mut paused_before_the_commit = false;
    while step(&mut first_contact).await.transpose()?.is_none() {
        let theirs_moved = bound_to(&t.beta, &under(X, MAIN)).await? == vec![their_lead];
        let ours_moved = bound_to(&t.alpha, &under(X, MAIN)).await? == vec![lead];
        let recorded = records(&t).await? == 2;
        assert!(ours_moved || !theirs_moved, "beta's lead is under the key and alpha's is not");
        assert!(recorded || !(theirs_moved || ours_moved), "a lead is under the key and no record names the session");
        paused_before_the_commit |= !recorded;
        tokio::task::yield_now().await;
    }
    assert!(paused_before_the_commit, "the first contact never paused before its commit");
    assert_eq!(bound_to(&t.beta, &under(X, MAIN)).await?, vec![their_lead]);
    assert_eq!(bound_to(&t.alpha, &under(X, MAIN)).await?, vec![lead]);
    assert_eq!(records(&t).await?, 2);
    Ok(())
}

/// A first contact that fails moves no principal in any project and records nothing. A principal of
/// the project the command runs in is bound, under the conversation's id, to an agent whose id no
/// stamp carries, as a store can hold one, so the move of that project cannot be planned, which the
/// first contact finds once it has planned the other project's move: the other project's lead stays
/// under the conversation's id, as the command's own project's does, and no record names the
/// session.
#[tokio::test]
async fn a_first_contact_that_fails_moves_no_principal_and_records_nothing() -> Result<()> {
    let t = two().await?;
    let lead = name(&t.alpha, &under(C1, MAIN), "lead-sam", AgentRole::Lead).await?;
    let their_lead = name(&t.beta, &under(C1, MAIN), "lead-sam", AgentRole::Lead).await?;
    name(&t.alpha, &format!("claude-code:{C1}/not an id"), "impl-odd", AgentRole::Implementer).await?;
    let failed = command(&t.alpha, C1, Some(X), lists(&[C1])).await.expect_err("alpha's move cannot be planned");
    assert!(failed.to_string().contains("`not an id` is not a Claude Code agent id"), "{failed}");
    assert_eq!(bound_subject(&t.beta, their_lead).await?, Some(under(C1, MAIN)));
    assert_eq!(bound_subject(&t.alpha, lead).await?, Some(under(C1, MAIN)));
    assert_eq!(records(&t).await?, 0);
    Ok(())
}

/// A principal of another project bound under the session's key while no record names the session,
/// as a first contact that moved each project in a transaction of its own left one where its
/// command was cut off between two of them: the next command that carries the conversation moves
/// the rest and records the conversation, so that the session is found by its records from then
/// on.
#[tokio::test]
async fn a_first_contact_finishes_a_move_that_left_another_projects_principal_under_the_key() -> Result<()> {
    let t = two().await?;
    let lead = name(&t.alpha, &under(C1, MAIN), "lead-sam", AgentRole::Lead).await?;
    let their_lead = name(&t.beta, &under(C1, MAIN), "lead-sam", AgentRole::Lead).await?;
    // What such a first contact wrote before it was cut off: beta's move alone.
    bind(&t.beta, their_lead, &under(X, MAIN)).await?;
    assert_eq!(records(&t).await?, 0);
    assert_eq!(command(&t.alpha, C1, Some(X), lists(&[C1])).await?, (app_key(), Vec::new()));
    assert_eq!(bound_subject(&t.alpha, lead).await?, Some(under(X, MAIN)));
    assert_eq!(bound_subject(&t.beta, their_lead).await?, Some(under(X, MAIN)));
    assert_eq!(records(&t).await?, 1);
    Ok(())
}

/// Two first commands of a conversation at once both find it unrecorded, and both may record it
/// where neither sees the other's record before it commits: the duplicates name one session, and
/// every later reader finds it and the principal they moved.
#[tokio::test]
async fn two_first_commands_at_once_leave_harmless_duplicates() -> Result<()> {
    let t = two().await?;
    let lead = name(&t.alpha, &under(C1, MAIN), "lead-sam", AgentRole::Lead).await?;
    let first = session_key::find(&t.alpha, C1, Some(X), |_| lists(&[C1])).await?;
    let second = session_key::find(&t.beta, C1, Some(X), |_| lists(&[C1])).await?;
    let (a, b) = (first.recording.expect("to record"), second.recording.expect("to record"));
    let (left_a, left_b) = tokio::join!(a.write(&t.alpha), b.write(&t.beta));
    assert!(left_a?.is_empty() && left_b?.is_empty());
    // Where both committed before either saw the other, as two daemons' clients can: a duplicate.
    let trx = t.beta.begin();
    let duplicate = SessionConversation {
        project: t.beta.project(),
        conversation: C1.into(),
        session: X.into(),
        first_carried: Some(2),
        undone: None,
    };
    trx.create(&duplicate).await?;
    trx.commit().await?;
    assert!(records(&t).await? >= 2);
    assert_eq!(recorded_key(&t.alpha, C1, None).await?, app_key());
    assert_eq!(session_key::named(&t.beta, C1).await?, app_key());
    assert_eq!(acting(&t.alpha, &under(X, MAIN)).await?, Some(lead));
    Ok(())
}

/// The catch-up takes a conversation that has two records once, and gives once each principal
/// bound under it that it moves or leaves behind. The first command of the session's second
/// conversation recorded the first one too, from the app's list, undated, and a first command
/// that carried the first conversation at once with it recorded it as well, dated a moment later.
/// So in the catch-up's order, the latest first and the undated last, the second conversation's
/// record lies between the first one's two. An older build then bound a principal to each of two
/// subagents under the first conversation, a lead to one of them, while the session's own thread
/// leads it under the key. The first subagent's next command moves its principal to the key and
/// says so once. The other's leaves the lead behind, since a session has one lead, and gives it
/// once.
#[tokio::test]
async fn the_catch_up_takes_a_conversation_that_has_two_records_once() -> Result<()> {
    let t = two().await?;
    command(&t.alpha, C2, Some(X), lists(&[C2, C1])).await?;
    name(&t.alpha, &under(X, MAIN), "lead-sam", AgentRole::Lead).await?;
    // The other first command's record of the first conversation, dated after the second one's.
    later().await;
    let trx = t.beta.begin();
    let duplicate = SessionConversation {
        project: t.beta.project(),
        conversation: C1.into(),
        session: X.into(),
        first_carried: Some(fwd_core::now_ms()),
        undone: None,
    };
    trx.create(&duplicate).await?;
    trx.commit().await?;
    let late = name(&t.alpha, &under(C1, "a1"), "impl-late", AgentRole::Implementer).await?;
    name(&t.alpha, &under(C1, "a2"), "lead-other", AgentRole::Lead).await?;

    let moved = CaughtUp {
        project: "alpha".into(),
        principal: "impl-late".into(),
        conversation: C1.into(),
        subject: under(X, "a1"),
    };
    assert_eq!(catch_up_says(&t.alpha, &under(X, "a1")).await?, vec![moved]);
    assert_eq!(acting(&t.alpha, &under(X, "a1")).await?, Some(late));
    let behind = LeftBehind {
        project: "alpha".into(),
        principal: "lead-other".into(),
        subject: under(C1, "a2"),
        kept_out_by: "lead-sam".into(),
        why: Why::SecondLead,
    };
    let found = session_key::catch_up(&t.alpha, &under(X, "a2"), &ops::principals(&t.alpha).await?).await?;
    assert_eq!(found.left, vec![behind]);
    Ok(())
}

/// The catch-up leaves alone a conversation that two sessions claim, as first contact does, and
/// says nothing of it. The session's first conversation has a live record for the session and one
/// for another session, and an older build bound a lead to the session's own thread under it. The
/// thread's next command, in a later conversation of the session, finds no principal under the key,
/// and moves none there: the lead may be the other session's. The other session's thread does not
/// take it either. A principal then bound to the thread under the later conversation, which the
/// session alone claims, moves, and the command that moves it says nothing of the lead, which the
/// plan never comes to.
#[tokio::test]
async fn the_catch_up_leaves_alone_a_conversation_that_two_sessions_claim() -> Result<()> {
    let t = two().await?;
    command(&t.alpha, C1, Some(X), lists(&[C1])).await?;
    later().await;
    command(&t.alpha, C2, Some(X), lists(&[C2, C1])).await?;
    let trx = t.beta.begin();
    let theirs = SessionConversation {
        project: t.beta.project(),
        conversation: C1.into(),
        session: Y.into(),
        first_carried: Some(fwd_core::now_ms()),
        undone: None,
    };
    trx.create(&theirs).await?;
    trx.commit().await?;
    let claimed = name(&t.alpha, &under(C1, MAIN), "lead-claimed", AgentRole::Lead).await?;

    for session in [X, Y] {
        let found = session_key::catch_up(&t.alpha, &under(session, MAIN), &ops::principals(&t.alpha).await?).await?;
        assert!(!found.moves() && found.left.is_empty(), "the thread of {session} moves or says lead-claimed");
        assert_eq!(acting(&t.alpha, &under(session, MAIN)).await?, None, "the thread of {session}");
    }
    assert_eq!(bound_subject(&t.alpha, claimed).await?, Some(under(C1, MAIN)));

    let late = name(&t.alpha, &under(C2, MAIN), "impl-late", AgentRole::Implementer).await?;
    let found = session_key::catch_up(&t.alpha, &under(X, MAIN), &ops::principals(&t.alpha).await?).await?;
    assert!(found.left.is_empty(), "nothing is said of lead-claimed");
    let moved: Vec<String> = found.commit(&t.alpha).await?.into_iter().map(|moved| moved.principal).collect();
    assert_eq!(moved, ["impl-late"]);
    assert_eq!(acting(&t.alpha, &under(X, MAIN)).await?, Some(late));
    assert_eq!(bound_subject(&t.alpha, claimed).await?, Some(under(C1, MAIN)));
    Ok(())
}

/// The back-out: the principals of a keyed session, none of whose places another holds, go back
/// under its latest conversation, as a build from before the key computes its subject, in every
/// project, and none stays under the key; the records are undone, so that the conversation names no
/// session; and a build with the key finds the session anew.
#[tokio::test]
async fn the_back_out_puts_a_sessions_principals_under_its_latest_conversation() -> Result<()> {
    let t = two().await?;
    command(&t.alpha, C1, Some(X), lists(&[C1])).await?;
    let lead = name(&t.alpha, &under(X, MAIN), "lead-sam", AgentRole::Lead).await?;
    let their_sub = name(&t.beta, &under(X, "a1"), "impl-ana", AgentRole::Implementer).await?;
    later().await;
    command(&t.alpha, C2, Some(X), lists(&[C2, C1])).await?;
    let undone = session_key::undo(&t.alpha).await?;
    assert_eq!(undone.len(), 1);
    assert_eq!((undone[0].session.as_str(), undone[0].conversation.as_str()), (X, C2));
    assert_eq!((undone[0].moved.len(), undone[0].left.len()), (2, 0));
    assert_eq!(bound_subject(&t.alpha, lead).await?, Some(under(C2, MAIN)));
    assert_eq!(bound_subject(&t.beta, their_sub).await?, Some(under(C2, "a1")));
    let undone =
        |app: Option<&str>| Key { id: C2.into(), origin: Origin::Undone { app_session: app.map(str::to_string) } };
    assert_eq!(recorded_key(&t.alpha, C2, None).await?, undone(None));
    assert!(session_key::undo(&t.alpha).await?.is_empty(), "a second back-out finds nothing");
    // It holds for a build with the key too, whose hooks run at once: the conversation keeps its own
    // id, and the app's record is not read for it.
    assert_eq!(recorded_key(&t.alpha, C2, Some(X)).await?, undone(Some(X)));
    assert_eq!(acting(&t.alpha, &under(C2, MAIN)).await?, Some(lead));
    Ok(())
}

/// After a back-out, a session that a build with the key meets in its next conversation is keyed
/// again at that conversation's first command: the conversations the app's record lists with it are
/// recorded anew, and the principals the back-out put under the latest of them move to the key.
#[tokio::test]
async fn a_session_rewound_after_a_back_out_is_keyed_again_with_its_principals() -> Result<()> {
    let t = two().await?;
    command(&t.alpha, C1, Some(X), lists(&[C1])).await?;
    let lead = name(&t.alpha, &under(X, MAIN), "lead-sam", AgentRole::Lead).await?;
    session_key::undo(&t.alpha).await?;
    assert_eq!(bound_subject(&t.alpha, lead).await?, Some(under(C1, MAIN)));
    assert_eq!(command(&t.alpha, C2, Some(X), lists(&[C2, C1])).await?, (app_key(), Vec::new()));
    assert_eq!(bound_subject(&t.alpha, lead).await?, Some(under(X, MAIN)));
    assert_eq!(session_key::named(&t.alpha, C1).await?, app_key(), "recorded anew beside its undone record");
    Ok(())
}

/// The back-out after retired principals moved: the session's lead was succeeded after a rewind and
/// its successor retired, and a subagent retired its principal, then came back under the key. Each
/// principal under the key, retired or not, goes back under the session's latest conversation,
/// where no principal holds its place and a build from before the key finds it for the agent bound
/// to it; the retired lead the move left under an earlier conversation stays there, where that
/// build found it before.
#[tokio::test]
async fn the_back_out_puts_moved_retired_principals_where_a_build_from_before_the_key_finds_them() -> Result<()> {
    let t = two().await?;
    let first = name(&t.alpha, &under(C1, MAIN), "lead-one", AgentRole::Lead).await?;
    let second =
        ops::add_successor(&t.alpha, "lead-two", None, None, None, None, Some(&under(C2, MAIN)), "lead-one").await?;
    ops::retire_principal(&t.alpha, "lead-two").await?;
    let done = name(&t.alpha, &under(C1, "a1"), "impl-done", AgentRole::Implementer).await?;
    ops::retire_principal(&t.alpha, "impl-done").await?;
    command(&t.alpha, C3, Some(X), lists(&[C3, C2, C1])).await?;
    add_as(&t.alpha, &under(X, "a1"), "impl-done", None).await?;

    let undone = session_key::undo(&t.alpha).await?;
    assert_eq!(undone[0].conversation, C3);
    assert_eq!(acting(&t.alpha, &under(C3, MAIN)).await?, Some(second.successor));
    assert_eq!(acting(&t.alpha, &under(C1, MAIN)).await?, Some(first));
    assert_eq!(acting(&t.alpha, &under(C3, "a1")).await?, Some(done));
    assert!(t.alpha.get::<PrincipalView>(done).await?.active()?, "it stays back");
    Ok(())
}

/// A session whose lead is bound under the key, and whose own thread named itself anew in its second
/// conversation before the app listed it: the move left that principal behind under the
/// conversation, the session's latest, and the thread acts as the lead. Gives the lead and the one
/// left behind.
async fn a_principal_left_behind_under_the_latest_conversation(t: &Two) -> Result<(EntityId, EntityId)> {
    command(&t.alpha, C1, Some(X), lists(&[C1])).await?;
    let sam = name(&t.alpha, &under(X, MAIN), "lead-sam", AgentRole::Lead).await?;
    let early = name(&t.alpha, &under(C2, MAIN), "impl-early", AgentRole::Implementer).await?;
    later().await;
    let (_, left) = command(&t.alpha, C2, Some(X), lists(&[C2, C1])).await?;
    assert_eq!(left.len(), 1, "the move leaves impl-early behind");
    assert_eq!(acting(&t.alpha, &under(X, MAIN)).await?, Some(sam));
    Ok((sam, early))
}

/// The back-out where the move left a principal that is not retired behind under the session's
/// latest conversation: the session's lead stays bound under the key, since the other holds its
/// agent's place under that conversation, and the back-out says so, naming both. The conversation's
/// subject holds the one principal, as which a build from before the key has the thread act. A
/// later run finds the lead under the key still, moves nothing, and says the same again; once the
/// principal that kept the lead out is retired, a run puts the lead back beside it.
#[tokio::test]
async fn the_back_out_leaves_under_the_key_a_principal_whose_place_another_holds() -> Result<()> {
    let t = two().await?;
    let (sam, early) = a_principal_left_behind_under_the_latest_conversation(&t).await?;
    let undone = session_key::undo(&t.alpha).await?;
    let stays = LeftUnderKey {
        project: "alpha".into(),
        principal: "lead-sam".into(),
        subject: under(X, MAIN),
        kept_out_by: "impl-early".into(),
        why: Why::AgentTaken,
    };
    assert_eq!(undone.len(), 1);
    assert_eq!(undone[0].conversation, C2);
    assert_eq!((&undone[0].moved, &undone[0].left), (&Vec::new(), &vec![stays.clone()]));
    assert_eq!(
        stays.to_string(),
        format!("in project alpha, @lead-sam stays bound to {}, under its session's key, since @impl-early is bound to the same agent under the session's latest conversation and is not retired: a build from before the key has the agent act as @impl-early, and no agent as @lead-sam", under(X, MAIN))
    );
    assert_eq!(bound_subject(&t.alpha, sam).await?, Some(under(X, MAIN)));
    assert_eq!(bound_to(&t.alpha, &under(C2, MAIN)).await?, vec![early]);
    assert_eq!(acting(&t.alpha, &under(C2, MAIN)).await?, Some(early));
    let later_run = Undone { session: X.into(), conversation: C2.into(), moved: Vec::new(), left: vec![stays] };
    assert_eq!(session_key::undo(&t.alpha).await?, vec![later_run]);
    ops::retire_principal(&t.alpha, "impl-early").await?;
    let put_back = Undone {
        session: X.into(),
        conversation: C2.into(),
        moved: vec![("alpha".into(), "lead-sam".into(), under(C2, MAIN))],
        left: Vec::new(),
    };
    assert_eq!(session_key::undo(&t.alpha).await?, vec![put_back]);
    assert_eq!(acting(&t.alpha, &under(C2, MAIN)).await?, Some(sam));
    Ok(())
}

/// After a back-out that left the session's lead under the key, the session's next conversation
/// keys the session again: its own thread acts as the lead, as it did before the back-out, and the
/// principal that held the lead's place under the earlier conversation is left behind there again,
/// and said.
#[tokio::test]
async fn a_principal_the_back_out_left_under_the_key_is_its_agents_again_at_the_next_conversation() -> Result<()> {
    let t = two().await?;
    let (sam, early) = a_principal_left_behind_under_the_latest_conversation(&t).await?;
    session_key::undo(&t.alpha).await?;
    assert_eq!(acting(&t.alpha, &under(C2, MAIN)).await?, Some(early), "until the next conversation");
    let (key, left) = command(&t.alpha, C3, Some(X), lists(&[C3, C2, C1])).await?;
    assert_eq!(key, app_key());
    let said: Vec<(&str, &str)> = left.iter().map(|l| (l.principal.as_str(), l.kept_out_by.as_str())).collect();
    assert_eq!(said, vec![("impl-early", "lead-sam")]);
    assert_eq!(acting(&t.alpha, &under(X, MAIN)).await?, Some(sam));
    assert_eq!(bound_subject(&t.alpha, early).await?, Some(under(C2, MAIN)));
    Ok(())
}

/// The back-out where several principals are bound to one agent under the key, each a retired one
/// the move brought and one an older build named under the conversation since, which the agent's
/// next command moved beside it. Beside one that is not retired, the retired one stays under the
/// key, unsaid, and the other goes back. Of two retired ones, the one the agent acts as goes back,
/// the one that wrote last, whether it was named first or last and whichever of their names sorts
/// first, and the other stays. No subject ends with two principals bound to it.
#[tokio::test]
async fn of_several_principals_under_the_key_for_one_agent_the_back_out_puts_back_the_one_it_acts_as() -> Result<()> {
    let t = two().await?;
    let retired = async |agent: &str, handle: &str| {
        let made = name(&t.alpha, &under(C1, agent), handle, AgentRole::Implementer).await?;
        ops::retire_principal(&t.alpha, handle).await?;
        anyhow::Ok(made)
    };
    let (gone, a, c) =
        (retired("a1", "impl-gone").await?, retired("a2", "impl-a").await?, retired("a3", "impl-c").await?);
    command(&t.alpha, C1, Some(X), lists(&[C1])).await?;
    later().await;
    let here = name(&t.alpha, &under(C1, "a1"), "impl-here", AgentRole::Implementer).await?;
    let b = name(&t.alpha, &under(C1, "a2"), "impl-b", AgentRole::Implementer).await?;
    let d = name(&t.alpha, &under(C1, "a3"), "impl-d", AgentRole::Implementer).await?;
    for agent in ["a1", "a2", "a3"] {
        assert!(catch_up(&t.alpha, &under(X, agent)).await?, "{agent}");
    }
    ops::retire_principal(&t.alpha, "impl-b").await?;
    ops::retire_principal(&t.alpha, "impl-d").await?;
    // impl-c, named before impl-d, wrote after it: the person brought it back, it wrote, and it
    // was retired again.
    later().await;
    ops::add_principal(&t.alpha, "impl-c", None, None, None, Some(c), None).await?;
    dormancy::wrote(&t.alpha, c).await?;
    ops::retire_principal(&t.alpha, "impl-c").await?;

    let undone = session_key::undo(&t.alpha).await?;
    assert!(undone[0].left.is_empty(), "a retired principal that stays is not said");
    let mut moved: Vec<&str> = undone[0].moved.iter().map(|(_, principal, _)| principal.as_str()).collect();
    moved.sort();
    assert_eq!(moved, ["impl-b", "impl-c", "impl-here"]);
    for (agent, back, stays) in [("a1", here, gone), ("a2", b, a), ("a3", c, d)] {
        assert_eq!(bound_to(&t.alpha, &under(C1, agent)).await?, vec![back], "{agent}");
        assert_eq!(bound_to(&t.alpha, &under(X, agent)).await?, vec![stays], "{agent}");
    }
    Ok(())
}

/// A session has one lead at the back-out too (D119): the session's lead stays bound under the key
/// where a lead the move left behind is bound to a subagent under the session's latest
/// conversation, and the back-out says so, naming that lead.
#[tokio::test]
async fn the_back_out_gives_the_latest_conversation_no_second_lead() -> Result<()> {
    let t = two().await?;
    let sam = name(&t.alpha, &under(X, MAIN), "lead-sam", AgentRole::Lead).await?;
    let other = name(&t.alpha, &under(C2, "a1"), "lead-other", AgentRole::Lead).await?;
    let (_, left) = command(&t.alpha, C2, Some(X), lists(&[C2])).await?;
    assert_eq!(left.len(), 1, "the move leaves lead-other behind");
    let undone = session_key::undo(&t.alpha).await?;
    let stays = &undone[0].left;
    assert_eq!(stays.len(), 1);
    assert_eq!(
        (stays[0].principal.as_str(), stays[0].kept_out_by.as_str(), stays[0].why),
        ("lead-sam", "lead-other", Why::SecondLead)
    );
    assert_eq!(
        stays[0].to_string(),
        format!("in project alpha, @lead-sam stays bound to {}, under its session's key, since it holds lead and the session's latest conversation has a lead already, @lead-other, and a session has one lead: a build from before the key has no agent act as @lead-sam", under(X, MAIN))
    );
    assert_eq!(bound_subject(&t.alpha, sam).await?, Some(under(X, MAIN)));
    assert_eq!(bound_subject(&t.alpha, other).await?, Some(under(C2, "a1")));
    assert!(bound_to(&t.alpha, &under(C2, MAIN)).await?.is_empty());
    Ok(())
}

/// The lead bound under the key of a session whose records are all undone, where a build from
/// before the key finds the thread unnamed. A command of the session leaves the lead so when it
/// runs between a back-out's move of the lead and its undoing of the session's records, and moves
/// the lead to the key again; this test binds it there by hand. A run of the back-out puts the lead
/// back under the session's latest conversation and gives it as put back, and the run after that
/// finds nothing to do.
#[tokio::test]
async fn the_back_out_puts_back_a_principal_bound_under_the_key_of_a_session_undone_before() -> Result<()> {
    let t = two().await?;
    command(&t.alpha, C1, Some(X), lists(&[C1])).await?;
    let lead = name(&t.alpha, &under(X, MAIN), "lead-sam", AgentRole::Lead).await?;
    later().await;
    command(&t.alpha, C2, Some(X), lists(&[C2, C1])).await?;
    session_key::undo(&t.alpha).await?;
    bind(&t.alpha, lead, &under(X, MAIN)).await?;
    assert_eq!(acting(&t.alpha, &under(C2, MAIN)).await?, None);

    let put_back = Undone {
        session: X.into(),
        conversation: C2.into(),
        moved: vec![("alpha".into(), "lead-sam".into(), under(C2, MAIN))],
        left: Vec::new(),
    };
    assert_eq!(session_key::undo(&t.alpha).await?, vec![put_back]);
    assert_eq!(acting(&t.alpha, &under(C2, MAIN)).await?, Some(lead));
    assert!(session_key::undo(&t.alpha).await?.is_empty(), "nothing is left to do");
    Ok(())
}

/// A command of a running session beside the back-out, which this test runs a step at a time. Once
/// the back-out has put a project's lead back under the session's conversation, and while that
/// conversation's record is live, the session's own thread runs a command: keyed by the session
/// still, it finds no principal under the key and moves the lead to the key again. The same run of
/// the back-out, once it has undone the session's records, puts that lead back, and gives it once
/// among the principals it put back.
#[tokio::test]
async fn a_command_of_a_running_session_beside_the_back_out_does_not_undo_it() -> Result<()> {
    let folder = tempfile::tempdir()?;
    let t = two_in(&folder).await?;
    command(&t.alpha, C1, Some(X), lists(&[C1])).await?;
    let lead = name(&t.alpha, &under(X, MAIN), "lead-sam", AgentRole::Lead).await?;
    let their_lead = name(&t.beta, &under(X, MAIN), "lead-sam", AgentRole::Lead).await?;
    let mut undo = std::pin::pin!(session_key::undo(&t.alpha));
    let mut ran_beside = false;
    let undone = loop {
        if let Some(undone) = step(&mut undo).await {
            break undone?;
        }
        for (graph, lead) in [(&t.alpha, lead), (&t.beta, their_lead)] {
            let put_back = bound_subject(graph, lead).await? == Some(under(C1, MAIN));
            if !ran_beside && put_back && recorded_key(graph, C1, Some(X)).await? == app_key() {
                assert!(catch_up(graph, &under(X, MAIN)).await?, "the command moves the lead to the key again");
                ran_beside = true;
            }
        }
        tokio::task::yield_now().await;
    };
    assert!(ran_beside, "the back-out never paused between putting a lead back and undoing the session's record");
    assert_eq!(bound_subject(&t.alpha, lead).await?, Some(under(C1, MAIN)));
    assert_eq!(bound_subject(&t.beta, their_lead).await?, Some(under(C1, MAIN)));
    let mut moved = undone[0].moved.clone();
    moved.sort();
    let back = |project: &str| (project.to_string(), "lead-sam".to_string(), under(C1, MAIN));
    assert_eq!((moved, &undone[0].left), (vec![back("alpha"), back("beta")], &Vec::new()));
    Ok(())
}

/// A session that starts a new conversation while the back-out runs, before the back-out comes to
/// it. The back-out reads a session's records at the session's turn, so it puts the session's lead
/// back under the new conversation, where a build from before the key finds the thread named, and
/// undoes the new conversation's record with the others. This test runs the back-out a step at a
/// time, and the other session's first command in its new conversation once the back-out has put
/// back the lead of the session whose key sorts first.
#[tokio::test]
async fn the_back_out_puts_a_lead_under_a_conversation_its_session_started_before_its_turn() -> Result<()> {
    let folder = tempfile::tempdir()?;
    let t = two_in(&folder).await?;
    command(&t.alpha, C1, Some(X), lists(&[C1])).await?;
    let first_lead = name(&t.alpha, &under(X, MAIN), "lead-first", AgentRole::Lead).await?;
    command(&t.alpha, C2, Some(Y), lists(&[C2])).await?;
    let lead = name(&t.alpha, &under(Y, MAIN), "lead-sam", AgentRole::Lead).await?;
    later().await;
    let mut undo = std::pin::pin!(session_key::undo(&t.alpha));
    let mut started = false;
    let undone = loop {
        if let Some(undone) = step(&mut undo).await {
            break undone?;
        }
        if !started && bound_subject(&t.alpha, first_lead).await? == Some(under(C1, MAIN)) {
            let keyed = Key { id: Y.into(), origin: Origin::App };
            assert_eq!(command(&t.alpha, C3, Some(Y), lists(&[C3, C2])).await?, (keyed, Vec::new()));
            started = true;
        }
        tokio::task::yield_now().await;
    };
    assert!(started, "the back-out never paused at the first session, its lead put back");
    assert_eq!(bound_subject(&t.alpha, lead).await?, Some(under(C3, MAIN)));
    let unkeyed = Key { id: C3.into(), origin: Origin::Undone { app_session: Some(Y.into()) } };
    assert_eq!(recorded_key(&t.alpha, C3, Some(Y)).await?, unkeyed);
    assert_eq!(acting(&t.alpha, &under(C3, MAIN)).await?, Some(lead));
    let given: Vec<(&str, &str)> = undone.iter().map(|u| (u.session.as_str(), u.conversation.as_str())).collect();
    assert_eq!(given, vec![(X, C1), (Y, C3)]);
    Ok(())
}

/// The back-out undoes the record of a session's latest conversation before the record of an
/// earlier one: a command of the session moves a principal the back-out has put back to the key
/// again only while the record of the latest conversation, which the principal is under, is live.
/// Run a step at a time, the back-out is found with the latest conversation's record undone and
/// the earlier one's live, and never the other way round.
#[tokio::test]
async fn the_back_out_undoes_the_record_of_a_sessions_latest_conversation_first() -> Result<()> {
    let folder = tempfile::tempdir()?;
    let t = two_in(&folder).await?;
    command(&t.alpha, C1, Some(X), lists(&[C1])).await?;
    later().await;
    command(&t.alpha, C2, Some(X), lists(&[C2, C1])).await?;
    let live = async |conversation| anyhow::Ok(recorded_key(&t.alpha, conversation, Some(X)).await? == app_key());
    let mut undo = std::pin::pin!(session_key::undo(&t.alpha));
    let mut latest_first = false;
    while step(&mut undo).await.transpose()?.is_none() {
        let (earlier, latest) = (live(C1).await?, live(C2).await?);
        assert!(earlier || !latest, "the earlier conversation's record is undone and the latest's is live");
        latest_first |= earlier && !latest;
        tokio::task::yield_now().await;
    }
    assert!(latest_first, "the back-out never paused between undoing the two records");
    Ok(())
}

/// A back-out cut off once it had put a session's principals back and undone the record of the
/// session's latest conversation, the record of its earlier one still live, and run again: it ends
/// as a back-out that ran through ends. The subagent the first run put back stays under the latest
/// conversation, and the lead the first run left under the key, since another principal holds the
/// thread's place under that conversation, is left there again and said, not bound under the
/// earlier conversation, whose record is the one still live.
#[tokio::test]
async fn a_back_out_cut_off_and_run_again_ends_as_one_that_ran_through() -> Result<()> {
    let keyed = async || {
        let t = two().await?;
        let (sam, early) = a_principal_left_behind_under_the_latest_conversation(&t).await?;
        let ana = name(&t.alpha, &under(X, "a1"), "impl-ana", AgentRole::Implementer).await?;
        anyhow::Ok((t, [sam, early, ana]))
    };
    let (through, principals) = keyed().await?;
    let ran_through = session_key::undo(&through.alpha).await?;
    let mut ends = Vec::new();
    for principal in principals {
        ends.push(bound_subject(&through.alpha, principal).await?);
    }
    assert_eq!(ends, [Some(under(X, MAIN)), Some(under(C2, MAIN)), Some(under(C2, "a1"))]);

    let (cut, principals) = keyed().await?;
    // What a run wrote before it was cut off: the subagent put back, and the latest conversation's
    // record undone.
    bind(&cut.alpha, principals[2], &under(C2, "a1")).await?;
    undo_records(&cut.alpha, C2).await?;
    let again = session_key::undo(&cut.alpha).await?;
    for (principal, end) in principals.into_iter().zip(&ends) {
        assert_eq!(&bound_subject(&cut.alpha, principal).await?, end);
    }
    assert_eq!((again[0].conversation.as_str(), &again[0].left), (C2, &ran_through[0].left));
    assert!(again[0].moved.is_empty(), "the run that was cut off had put impl-ana back");
    let undone = Key { id: C1.into(), origin: Origin::Undone { app_session: None } };
    assert_eq!(recorded_key(&cut.alpha, C1, None).await?, undone, "the earlier conversation's record is undone too");
    Ok(())
}

/// A conversation recorded from the app's list is dated by the first command that carries it, as
/// after resuming an earlier conversation, so that the graph knows it is the latest: the back-out
/// puts the session's principals under it.
#[tokio::test]
async fn a_listed_conversation_a_command_carries_later_becomes_the_latest() -> Result<()> {
    let t = two().await?;
    command(&t.alpha, C2, Some(X), lists(&[C2, C1])).await?;
    let lead = name(&t.alpha, &under(X, MAIN), "lead-sam", AgentRole::Lead).await?;
    later().await;
    let found = session_key::find(&t.alpha, C1, Some(X), |app| panic!("the app's record of {app} was read")).await?;
    assert_eq!(found.key, app_key());
    found.recording.expect("the date to write").write(&t.alpha).await?;
    let again = session_key::find(&t.alpha, C1, Some(X), |app| panic!("the app's record of {app} was read")).await?;
    assert!(again.recording.is_none(), "dated once");
    let undone = session_key::undo(&t.alpha).await?;
    assert_eq!(undone[0].conversation, C1);
    assert_eq!(bound_subject(&t.alpha, lead).await?, Some(under(C1, MAIN)));
    Ok(())
}

/// A store that holds more records than SQLite takes values in one statement, and no record of a
/// conversation, its lead bound under its conversation's id: a command in a terminal, one that
/// carries an app id whose record does not list its conversation, an address and an agent's
/// catch-up each find their session; the first command in the app records its conversation and
/// moves the lead to the key, the next finds the session by that record, and the back-out and a
/// command after it answer. A read that loaded every record of the store in one statement would
/// fail on it.
#[tokio::test]
async fn every_finding_answers_on_a_store_too_large_to_read_whole_before_and_after_its_first_record() -> Result<()> {
    let (t, lead) =
        two_over_the_cap(async |t| name(&t.alpha, &under(C1, MAIN), "lead-sam", AgentRole::Lead).await).await?;
    let own = |conversation: &str| Key { id: conversation.into(), origin: Origin::Conversation };
    assert_eq!(recorded_key(&t.alpha, C3, None).await?, own(C3));
    let not_listed = Origin::NotVouched { app_session: X.into(), why: NotVouched::NotListed, known: false };
    let nested = Key { id: NESTED.into(), origin: not_listed };
    assert_eq!(command(&t.alpha, NESTED, Some(X), lists(&[C1])).await?, (nested, Vec::new()));
    assert_eq!(session_key::named(&t.alpha, C1).await?, own(C1));
    assert!(!catch_up(&t.alpha, &under(X, MAIN)).await?, "no conversation is recorded to catch up from");

    assert_eq!(command(&t.alpha, C1, Some(X), lists(&[C1])).await?, (app_key(), Vec::new()));
    assert_eq!(bound_subject(&t.alpha, lead).await?, Some(under(X, MAIN)));
    assert_eq!(recorded_key(&t.alpha, C1, None).await?, app_key());
    assert_eq!(recorded_key(&t.alpha, C3, None).await?, own(C3));
    assert_eq!(session_key::named(&t.alpha, X).await?, app_key());

    assert_eq!(session_key::undo(&t.alpha).await?.len(), 1);
    let undone = Key { id: C1.into(), origin: Origin::Undone { app_session: Some(X.into()) } };
    assert_eq!(recorded_key(&t.alpha, C1, Some(X)).await?, undone);
    Ok(())
}
