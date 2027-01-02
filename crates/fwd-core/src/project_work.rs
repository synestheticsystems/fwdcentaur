//! A project's work, for the tests that read what a store holds once it is done: which components its
//! records are in (`durable`), and whom they belong to (`project_graph::ownership`).

use crate::active_hours;
use crate::anchoring::{self, AnchorSpec};
use crate::intentions;
use crate::memories::{self, Actor, NewMemory};
use crate::model::{AgentRole, MessagePriority, NotificationType, PrincipalKind};
use crate::ops::{self, CreateDecision, CreateScope, CreateTask, MessageContext};
use crate::project_graph::ProjectGraph;
use crate::session_key::Recording;
use crate::subject::Issuer;
use crate::working_set::Holder;
use ankurah::EntityId;
use anyhow::Result;
use serde_json::json;
use tempfile::TempDir;
use uuid::Uuid;

/// A git checkout with an upstream, and the anchor formed on its one file, which a project's work
/// records. A test makes one for all its projects, since forming the anchor starts git several times
/// and the store holds nothing of it until a project records it.
pub(crate) struct Checkout {
    folder: TempDir,
    on_file: AnchorSpec,
}

impl Checkout {
    pub(crate) fn make() -> Result<Checkout> {
        let folder = tempfile::tempdir()?;
        anchoring::git(folder.path(), &["init", "-q", "-b", "main"])?;
        anchoring::git(folder.path(), &["remote", "add", "origin", "https://example.com/replica.git"])?;
        std::fs::write(folder.path().join("retry.rs"), "fn retry() {}\n")?;
        let on_file = anchoring::form_whole_file(folder.path(), "retry.rs")?;
        Ok(Checkout { folder, on_file })
    }
}

/// Does a project's work in `graph`'s, with its code in `checkout`: makes a record of every kind that an
/// operation of fwd makes. The task it made.
pub(crate) async fn work_in(graph: &ProjectGraph, checkout: &Checkout) -> Result<EntityId> {
    let person = ops::ensure_principal(graph, "ada", "Ada", PrincipalKind::Human, None).await?;
    let role = Some(AgentRole::Implementer);
    let agent = ops::ensure_principal(graph, "builder", "Builder", PrincipalKind::Agent, role).await?;

    let scope = CreateScope { title: "Replication".into(), ..Default::default() };
    let scope = ops::create_scope(graph, person, scope).await?;
    let task = CreateTask { title: "Retry on disconnect".into(), scope: Some(scope), ..Default::default() };
    let task = ops::create_task(graph, person, task).await?;
    let decision = CreateDecision { title: "Retries are capped".into(), ..Default::default() };
    ops::create_decision(graph, person, decision).await?;

    // One message as it is written, and one that is edited and resolved.
    let on_task = MessageContext { task_id: Some(task), ..Default::default() };
    let message = ops::post_message(graph, person, "Cap the delay.", MessagePriority::Next, on_task).await?;
    let answer = MessageContext { reply_to: Some(message), ..Default::default() };
    let answer = ops::post_message(graph, agent, "At a minute?", MessagePriority::Next, answer).await?;
    ops::edit_message(graph, agent, answer, "At half a minute?").await?;
    ops::resolve_message(graph, person, answer).await?;
    let (target, originator) = (json!({"task_id": task.to_base64()}), json!({"message_id": message.to_base64()}));
    let told = NotificationType::TaskCommented;
    ops::create_notification(graph, agent, told, MessagePriority::Next, target, originator).await?;

    // One intention in a person's words as they are given, and one in the agent's own that is reworded
    // and fulfilled.
    intentions::create(graph, agent, "No lost writes", "Nothing I write is lost.".into(), Some(person)).await?;
    let own = intentions::create(graph, agent, "Quiet retries", "No one sees a retry.".into(), None).await?;
    intentions::reword(graph, agent, &own, Some("Unseen retries"), None, None, None).await?;
    intentions::fulfil(graph, agent, &own, None, None, None).await?;
    let actor = Actor::read(graph, agent, Holder::Principal(agent)).await?;
    let memory = NewMemory { title: "The socket closes when idle", why: "Seen in a trial.", description: "" };
    memories::create(graph, &actor, memory).await?;

    let repo = ops::ensure_repo(graph, checkout.folder.path()).await?;
    ops::create_anchor(graph, agent, repo, &checkout.on_file).await?;

    let (session, carried) = (Uuid::new_v4().to_string(), Uuid::new_v4().to_string());
    let issuer = Issuer::new("zed9");
    active_hours::open(graph, &issuer.session(&session), crate::now_ms()).await?;
    Recording::Conversations { session, carried, listed: Vec::new() }.write(graph, &issuer).await?;
    Ok(task)
}
