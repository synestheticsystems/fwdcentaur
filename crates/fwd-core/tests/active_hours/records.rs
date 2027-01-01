//! Records of a project's work, each as its write leaves it, by whom and in which hour after [`TEN`] the test
//! says: fwd's own operations date what they write by the clock.

use super::{HOUR, TEN};
use ankurah::property::{Json, Ref};
use ankurah::EntityId;
use ankurah_commons::messaging::Message;
use ankurah_commons::property::Timestamp;
use ankurah_commons::records::{Closed, Created, Edited};
use anyhow::Result;
use fwd_core::model::*;
use fwd_core::project_graph::{NewRecord, ProjectGraph};
use fwd_core::subject::Agent;

/// A moment late in the hour `hour` hours after [`TEN`], as a record holds the time of a write.
pub(crate) fn at(hour: i64) -> i64 {
    TEN + hour * HOUR + HOUR - 1
}

pub(crate) fn created(by: EntityId, hour: i64) -> Created {
    Created { created: Timestamp::from_unix_millis(at(hour)), by: Ref::new(by) }
}

pub(crate) fn edited(by: Option<EntityId>, hour: i64) -> Edited {
    Edited { edited: Timestamp::from_unix_millis(at(hour)), by: by.map(Ref::new) }
}

pub(crate) fn closed(by: EntityId, hour: i64) -> Closed {
    let closed = Some(Timestamp::from_unix_millis(at(hour)));
    Closed { closed, by: Some(Ref::new(by)), outcome: Some("resolved".into()), reason: None }
}

pub(crate) fn comment() -> (Message, MessageRouting) {
    let routing = MessageRouting {
        priority: MessagePriority::Next,
        status: MessageStatus::Active,
        task: None,
        anchor: None,
        scope: None,
        decision: None,
        context: Json::new(serde_json::json!({})),
    };
    (Message { content: "At a minute?".into(), reply_to: None, thread: None }, routing)
}

/// A relation of `kind` that `by` made in the hour `hour`, and that `ended` ended, by whom and in which hour.
pub(crate) fn relation(
    graph: &ProjectGraph,
    kind: RelationKind,
    by: EntityId,
    hour: i64,
    ended: Option<(EntityId, i64)>,
) -> Relation {
    Relation {
        project: graph.project(),
        kind,
        from_id: by,
        to_id: by,
        status: RelationStatus::Accepted,
        created_by: Ref::new(by),
        created: at(hour),
        via: Json::new(serde_json::json!({})),
        note: None,
        position: None,
        closed_by: ended.map(|(by, _)| Ref::new(by)),
        closed: ended.map(|(_, hour)| at(hour)),
        closed_reason: None,
        last_used: None,
    }
}

/// A principal bound to `agent`. The operation that adds one reads the project's first, which a store that
/// holds none and is too large to read whole refuses.
pub(crate) fn principal(graph: &ProjectGraph, agent: &Agent) -> Principal {
    Principal {
        project: graph.project(),
        kind: PrincipalKind::Agent,
        handle: "impl-sam".into(),
        display_name: "impl-sam".into(),
        auth_subject: None,
        agent_role: Some(AgentRole::Implementer),
        active: true,
        member: Some(true),
        subject: Some(agent.to_string()),
        succeeded_by: None,
        serves: None,
        last_active: None,
    }
}

/// A task that `by` made in the hour `hour`. Its last change and its end name no one, and each is in an hour
/// of its own.
pub(crate) fn task(graph: &ProjectGraph, by: EntityId, hour: i64) -> Task {
    Task {
        project: graph.project(),
        status: TaskStatus::Done,
        assignee: None,
        needs_review: false,
        not_before: None,
        context: Json::new(serde_json::json!({})),
        created_by: Ref::new(by),
        created: at(hour),
        updated: at(hour + 100),
        closed: Some(at(hour + 200)),
        closed_reason: None,
    }
}

/// A scope that `by` made in the hour `hour`. Its start and its end name no one, and each is in an hour of its
/// own.
pub(crate) fn scope(graph: &ProjectGraph, by: EntityId, hour: i64) -> Scope {
    Scope {
        project: graph.project(),
        status: ScopeStatus::Active,
        intention: "Retries are seen by no one.".into(),
        context: Json::new(serde_json::json!({})),
        started: Some(at(hour + 100)),
        ended: Some(at(hour + 200)),
        created_by: Ref::new(by),
        created: at(hour),
    }
}

pub(crate) fn anchor(graph: &ProjectGraph, by: EntityId, hour: i64) -> CodeAnchor {
    CodeAnchor {
        project: graph.project(),
        repo: graph.record(),
        path: "src/net/ws.rs".into(),
        anchor_key: None,
        span_key: None,
        basis_blob: None,
        head_blob: None,
        index_blob: None,
        nearest_blob: None,
        basis_patch: None,
        blob_sha: None,
        commit_sha: None,
        side: DiffSide::Worktree,
        start_line: 0,
        end_line: 0,
        whole_file: Some(true),
        anchored_text: String::new(),
        context_before: String::new(),
        context_after: String::new(),
        pieces: Json::new(serde_json::json!([])),
        symbol_path: None,
        created_by: Ref::new(by),
        created: at(hour),
    }
}

/// A ruling that `by` filed in the hour `hour`, which `decided` ruled on, and `closed` repealed, each by whom
/// and in which hour.
pub(crate) fn decision(
    graph: &ProjectGraph,
    by: EntityId,
    hour: i64,
    decided: Option<(EntityId, i64)>,
    closed: Option<(EntityId, i64)>,
) -> Decision {
    Decision {
        project: graph.project(),
        number: hour,
        status: DecisionStatus::Accepted,
        area: None,
        scope: None,
        context: String::new(),
        decision: "Retries are capped.".into(),
        consequences: String::new(),
        author: Ref::new(by),
        decided_by: decided.map(|(by, _)| Ref::new(by)),
        created: at(hour),
        decided: decided.map(|(_, hour)| at(hour)),
        closed_by: closed.map(|(by, _)| Ref::new(by)),
        closed: closed.map(|(_, hour)| at(hour)),
        closed_reason: None,
        closed_reason_message: None,
    }
}

pub(crate) async fn make<R: NewRecord>(graph: &ProjectGraph, record: R) -> Result<EntityId> {
    let trx = graph.begin();
    let made = R::record(&trx.create(&record).await?).id();
    trx.commit().await?;
    Ok(made)
}

/// A comment that `by` wrote in the hour `hour`, edited and closed as `edited` and `closed` say.
pub(crate) async fn commented(
    graph: &ProjectGraph,
    by: EntityId,
    hour: i64,
    edited: Option<Edited>,
    closed: Option<Closed>,
) -> Result<EntityId> {
    let (said, mut routing) = comment();
    if closed.is_some() {
        routing.status = MessageStatus::Resolved;
    }
    let made = make(graph, (Placement { project: graph.project() }, said, created(by, hour), routing)).await?;
    change(graph, made, edited, closed).await?;
    Ok(made)
}

/// Says on the placed record `id` who edited it and who closed it, where each is given.
pub(crate) async fn change(
    graph: &ProjectGraph,
    id: EntityId,
    edited: Option<Edited>,
    closed: Option<Closed>,
) -> Result<()> {
    let placement: PlacementView = graph.get(id).await?;
    let trx = graph.begin();
    if let Some(edited) = edited {
        trx.edit(&placement)?.add_components(edited).await?;
    }
    if let Some(closed) = closed {
        trx.edit(&placement)?.add_components(closed).await?;
    }
    Ok(trx.commit().await?)
}
