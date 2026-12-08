//! A Claude Code session keyed by the desktop app's id for it, so that it outlives its
//! conversations (docs/DECISIONS.md, D276 and D277; `session_key`): an agent named in one
//! conversation acts as the same principal in the next, whatever names a conversation finds its
//! session, a principal bound under a conversation's id moves to the key once, and nothing joins a
//! session that no command carried with it, whatever the app's id says. Two projects share one
//! store in memory, as the daemon keeps every project; whether the app vouches for a conversation
//! is given to each call, as the CLI reads it from the app's record.

use ankurah::policy::DEFAULT_CONTEXT;
use ankurah::EntityId;
use ankurah_storage_sqlite::SqliteStorageEngine;
use anyhow::Result;
use fwd_core::durable;
use fwd_core::model::*;
use fwd_core::ops;
use fwd_core::project_graph::ProjectGraph;
use fwd_core::session_key::{self, RecordedForSeveral};
use fwd_core::subject::{self, AgentIds, MAIN};

/// The app's id for the session the tests' agents run in.
const X: &str = "local_2b5d1f5a-66c8-4826-b823-26ed94dd90a3";
/// The app's id for another session, as an engine started from another session carries it.
const Y: &str = "local_99999999-0000-4000-8000-000000000000";
/// The session's first conversation, and the one a rewind started.
const C1: &str = "11111111-1111-4111-8111-111111111111";
const C2: &str = "22222222-2222-4222-8222-222222222222";

/// alpha and beta over one store in memory.
struct Two {
    alpha: ProjectGraph,
    beta: ProjectGraph,
}

async fn two() -> Result<Two> {
    let node = durable::open(SqliteStorageEngine::open_in_memory().await?).await?;
    let ctx = node.context_async(DEFAULT_CONTEXT).await?;
    let alpha = ProjectGraph::ensure(ctx.clone(), uuid::Uuid::new_v4(), "alpha").await?;
    let beta = ProjectGraph::ensure(ctx, uuid::Uuid::new_v4(), "beta").await?;
    Ok(Two { alpha, beta })
}

/// The app vouches for every conversation, as its record would list each of them.
fn vouched(_: &str, _: &str) -> bool {
    true
}

/// The app's record lists no conversation of the session, or cannot be read.
fn not_vouched(_: &str, _: &str) -> bool {
    false
}

/// A call that must not ask the app: the conversation is recorded already.
fn never_asked(app: &str, conversation: &str) -> bool {
    panic!("the app's record was read for {conversation} of {app}, which the graph records already")
}

/// The ids a command of `agent` carries, in the conversation `conversation`, with the app's id `app`.
fn ids(conversation: &str, agent: &str, app: Option<&str>) -> AgentIds {
    AgentIds::new(conversation, agent, app).expect("valid ids")
}

/// The subject a command carrying `ids` runs as, the app vouching as `vouches` says.
async fn subject_of(graph: &ProjectGraph, ids: &AgentIds, vouches: fn(&str, &str) -> bool) -> Result<String> {
    session_key::subject_of(graph, ids, vouches).await
}

/// Names the agent `subject` runs as `name` in `graph`'s project, with `role`.
async fn name(graph: &ProjectGraph, subject: &str, name: &str, role: AgentRole) -> Result<EntityId> {
    ops::add_principal(graph, name, Some(role), None, None, None, Some(subject)).await
}

/// The principal a command carrying `subject` acts as in `graph`'s project.
async fn acting(graph: &ProjectGraph, subject: &str) -> Result<Option<EntityId>> {
    subject::caller(graph, subject, None).await
}

/// How many conversations the node records, in every project.
async fn records(t: &Two) -> Result<usize> {
    Ok(t.alpha.all::<SessionConversationView>().await?.len() + t.beta.all::<SessionConversationView>().await?.len())
}

async fn bound_subject(graph: &ProjectGraph, principal: EntityId) -> Result<Option<String>> {
    Ok(graph.get::<PrincipalView>(principal).await?.subject()?)
}

#[tokio::test]
async fn the_key_is_the_apps_id_where_the_app_vouches_and_the_conversations_where_it_does_not() -> Result<()> {
    let t = two().await?;
    let in_app = ids(C1, MAIN, Some(X));
    assert_eq!(subject_of(&t.alpha, &in_app, vouched).await?, format!("claude-code:{X}/main"));
    // An engine started from inside the session carries the session's app id, which the app's
    // record does not vouch for with its own conversation: it is keyed by its conversation.
    let nested = ids(C2, MAIN, Some(X));
    assert_eq!(subject_of(&t.alpha, &nested, not_vouched).await?, format!("claude-code:{C2}/main"));
    // A session in a terminal carries no app id, and keeps its conversation's id as its key.
    let terminal = ids("33333333-3333-4333-8333-333333333333", MAIN, None);
    assert_eq!(
        subject_of(&t.alpha, &terminal, never_asked).await?,
        "claude-code:33333333-3333-4333-8333-333333333333/main"
    );
    assert_eq!(records(&t).await?, 1, "only the vouched conversation is recorded");
    Ok(())
}

/// The rewind: an agent named in the first conversation acts as the same principal in the second,
/// the second is recorded once and the app's record is not read for it again, and whatever names
/// either conversation or the key finds the same session.
#[tokio::test]
async fn an_agent_named_in_one_conversation_acts_as_itself_in_the_next() -> Result<()> {
    let t = two().await?;
    let first = subject_of(&t.alpha, &ids(C1, MAIN, Some(X)), vouched).await?;
    let lead = name(&t.alpha, &first, "lead-sam", AgentRole::Lead).await?;
    let second = subject_of(&t.alpha, &ids(C2, MAIN, Some(X)), vouched).await?;
    assert_eq!(second, first);
    assert_eq!(acting(&t.alpha, &second).await?, Some(lead));
    assert_eq!(records(&t).await?, 2);
    assert_eq!(subject_of(&t.alpha, &ids(C2, MAIN, Some(X)), never_asked).await?, first);
    assert_eq!(records(&t).await?, 2, "a conversation is recorded once");
    for named in [C1, C2, X] {
        assert_eq!(session_key::named(&t.alpha, named).await?, X, "{named}");
    }
    Ok(())
}

/// A subagent is an identity of its own under its session (D212): named in one conversation, it
/// acts as itself in the next, and the session's own thread does not act as it.
#[tokio::test]
async fn a_subagent_named_in_one_conversation_acts_as_itself_in_the_next() -> Result<()> {
    let t = two().await?;
    let first = subject_of(&t.alpha, &ids(C1, "a7b8a42", Some(X)), vouched).await?;
    let sub = name(&t.alpha, &first, "impl-ana", AgentRole::Implementer).await?;
    let second = subject_of(&t.alpha, &ids(C2, "a7b8a42", Some(X)), vouched).await?;
    assert_eq!(acting(&t.alpha, &second).await?, Some(sub));
    let own_thread = subject_of(&t.alpha, &ids(C2, MAIN, Some(X)), vouched).await?;
    assert_eq!(acting(&t.alpha, &own_thread).await?, None);
    Ok(())
}

/// A conversation recorded for the session is the session's for a command that carries no app id,
/// as a hook's address or an older stamp has none; one no command recorded keeps its own id.
#[tokio::test]
async fn a_recorded_conversation_without_the_apps_id_is_the_sessions_and_an_unknown_one_is_its_own() -> Result<()> {
    let t = two().await?;
    subject_of(&t.alpha, &ids(C1, MAIN, Some(X)), vouched).await?;
    assert_eq!(session_key::of_command(&t.alpha, C1, None, never_asked).await?, X);
    let unknown = "99999999-9999-4999-8999-999999999999";
    assert_eq!(session_key::of_command(&t.alpha, unknown, None, never_asked).await?, unknown);
    assert_eq!(session_key::named(&t.alpha, unknown).await?, unknown);
    Ok(())
}

/// The principals bound under a conversation's id, as every principal was bound before the app's
/// id was read, move to the key once, in every project, as the first command that carries the
/// conversation with the key records it; a second command finds the conversation recorded, asks
/// the app nothing and writes nothing.
#[tokio::test]
async fn principals_bound_under_a_conversations_id_move_to_the_key_once_in_every_project() -> Result<()> {
    let t = two().await?;
    let old = |agent| subject::claude_code(C1, agent).expect("a subject");
    let lead = name(&t.alpha, &old(MAIN), "lead-sam", AgentRole::Lead).await?;
    let sub = name(&t.alpha, &old("a7b8a42"), "impl-ana", AgentRole::Implementer).await?;
    let their_lead = name(&t.beta, &old(MAIN), "lead-sam", AgentRole::Lead).await?;
    // A Codex thread whose ids look alike is no Claude Code agent's, and stays.
    let codex = name(&t.alpha, &format!("codex:{C1}/{C1}"), "lead-codex", AgentRole::Lead).await?;

    let key = session_key::of_command(&t.alpha, C1, Some(X), vouched).await?;
    assert_eq!(key, X);
    let new = |agent| subject::claude_code(X, agent).expect("a subject");
    assert_eq!(bound_subject(&t.alpha, lead).await?, Some(new(MAIN)));
    assert_eq!(bound_subject(&t.alpha, sub).await?, Some(new("a7b8a42")));
    assert_eq!(bound_subject(&t.beta, their_lead).await?, Some(new(MAIN)), "in the other project too");
    assert_eq!(bound_subject(&t.alpha, codex).await?, Some(format!("codex:{C1}/{C1}")));
    assert_eq!(acting(&t.alpha, &new(MAIN)).await?, Some(lead));
    assert_eq!(acting(&t.beta, &new(MAIN)).await?, Some(their_lead));
    assert_eq!(records(&t).await?, 1);

    assert_eq!(session_key::of_command(&t.alpha, C1, Some(X), never_asked).await?, X);
    assert_eq!(session_key::of_command(&t.beta, C1, Some(X), never_asked).await?, X);
    assert_eq!(records(&t).await?, 1, "nothing was recorded again");
    assert_eq!(bound_subject(&t.alpha, lead).await?, Some(new(MAIN)));
    Ok(())
}

/// A principal bound under the conversation's id stays where a principal of its project is bound
/// to the same agent under the key already: two bound to one agent would refuse its commands.
#[tokio::test]
async fn nothing_moves_onto_an_agent_bound_under_the_key_already() -> Result<()> {
    let t = two().await?;
    let under_key = name(&t.alpha, &subject::claude_code(X, MAIN)?, "lead-sam", AgentRole::Lead).await?;
    let old = subject::claude_code(C1, MAIN)?;
    let under_conversation = name(&t.alpha, &old, "lead-old", AgentRole::Implementer).await?;
    session_key::of_command(&t.alpha, C1, Some(X), vouched).await?;
    assert_eq!(bound_subject(&t.alpha, under_conversation).await?, Some(old));
    assert_eq!(acting(&t.alpha, &subject::claude_code(X, MAIN)?).await?, Some(under_key));
    Ok(())
}

/// Nothing joins a session that no command carried with it: another session's app id finds no
/// principal through a conversation recorded for this one; the key with a conversation no command
/// recorded moves nothing of it; and an app id the app does not vouch for is not the key.
#[tokio::test]
async fn no_session_takes_another_sessions_principals() -> Result<()> {
    let t = two().await?;
    let lead =
        name(&t.alpha, &subject_of(&t.alpha, &ids(C1, MAIN, Some(X)), vouched).await?, "lead-sam", AgentRole::Lead)
            .await?;
    // Another session's engine carrying the recorded conversation, vouched for by its own app
    // record or not, is not this session.
    for vouches in [vouched as fn(&str, &str) -> bool, not_vouched] {
        let stranger = subject_of(&t.alpha, &ids(C1, MAIN, Some(Y)), vouches).await?;
        assert_eq!(acting(&t.alpha, &stranger).await?, None, "{stranger}");
    }
    assert_eq!(acting(&t.alpha, &subject::claude_code(X, MAIN)?).await?, Some(lead));

    // A principal bound under a conversation no command carried with the key stays where it is.
    let earlier = "44444444-4444-4444-8444-444444444444";
    let left = name(&t.alpha, &subject::claude_code(earlier, "a1")?, "impl-left", AgentRole::Implementer).await?;
    subject_of(&t.alpha, &ids(C2, "a1", Some(X)), vouched).await?;
    assert_eq!(bound_subject(&t.alpha, left).await?, Some(subject::claude_code(earlier, "a1")?));
    assert_eq!(session_key::named(&t.alpha, earlier).await?, earlier);

    // The app's id with a conversation the app does not vouch for is no key, and records nothing.
    let unvouched = "55555555-5555-4555-8555-555555555555";
    assert_eq!(
        subject_of(&t.alpha, &ids(unvouched, MAIN, Some(X)), not_vouched).await?,
        format!("claude-code:{unvouched}/main")
    );
    assert_eq!(session_key::named(&t.alpha, unvouched).await?, unvouched);
    Ok(())
}

/// A session has one lead (D119), whichever conversation its agents name themselves in.
#[tokio::test]
async fn a_second_lead_in_a_later_conversation_of_the_session_is_refused() -> Result<()> {
    let t = two().await?;
    name(&t.alpha, &subject_of(&t.alpha, &ids(C1, MAIN, Some(X)), vouched).await?, "lead-sam", AgentRole::Lead).await?;
    let sub = subject_of(&t.alpha, &ids(C2, "a2", Some(X)), vouched).await?;
    let refused = name(&t.alpha, &sub, "lead-two", AgentRole::Lead).await.expect_err("a second lead");
    assert!(format!("{refused:#}").contains("has a lead already, @lead-sam"), "{refused:#}");
    Ok(())
}

/// A conversation recorded in one project finds the session in every other: what a command
/// records where it runs is read wherever the session's agents act.
#[tokio::test]
async fn a_conversation_recorded_in_one_project_finds_the_sessions_principal_in_another() -> Result<()> {
    let t = two().await?;
    let in_beta = subject_of(&t.beta, &ids(C1, MAIN, Some(X)), vouched).await?;
    let their_lead = name(&t.beta, &in_beta, "lead-sam", AgentRole::Lead).await?;
    subject_of(&t.alpha, &ids(C2, MAIN, Some(X)), vouched).await?;
    assert_eq!(t.alpha.all::<SessionConversationView>().await?.len(), 1, "C2 was recorded in alpha");
    let hook = session_key::of_command(&t.beta, C2, None, never_asked).await?;
    assert_eq!(acting(&t.beta, &subject::claude_code(&hook, MAIN)?).await?, Some(their_lead));
    Ok(())
}

/// A conversation recorded for two sessions, as two commands recording it at once with different
/// keys could leave it, belongs to neither: fwd refuses to guess, naming both.
#[tokio::test]
async fn a_conversation_recorded_for_two_sessions_is_refused_naming_both() -> Result<()> {
    let t = two().await?;
    for (graph, session) in [(&t.alpha, X), (&t.beta, Y)] {
        let trx = graph.begin();
        trx.create(&SessionConversation { project: graph.project(), conversation: C1.into(), session: session.into() })
            .await?;
        trx.commit().await?;
    }
    let refused = session_key::named(&t.alpha, C1).await.expect_err("refused");
    let several = refused.downcast_ref::<RecordedForSeveral>().expect("the typed refusal");
    assert_eq!(several.sessions.iter().map(String::as_str).collect::<Vec<_>>(), vec![X, Y]);
    assert!(refused.to_string().contains(&format!("{X} and {Y}")), "{refused}");
    Ok(())
}
