//! The durable nodes that hold fwd's records. [`open`] is where fwd opens a node of its own: the
//! daemon's over its store, and any other a test opens over a store of its own. It hands the node out
//! only once the Commons' components that fwd writes are bound on it, so that no client can be the
//! first in the store to use one: such a client's write waits for each name the node lacks (`minted`).
//!
//! A server that shares its node among people makes the node itself, under the agent that enforces its
//! access policy, and calls [`bind_all`] on it. It cannot wait first until the node is ready, as `open`
//! does: under ankurah-jwt-auth's agent a new node is ready only once a policy is stored in it, which
//! the server does itself.

use crate::minted;
use crate::model::{
    CodeAnchor, Decision, FormerId, Memory, MessageRouting, Migrated, Notification, Placement, Principal, Project,
    Relation, Scope, SessionConversation, Task,
};
use ankurah::error::RetrievalError;
use ankurah::policy::DEFAULT_CONTEXT;
use ankurah::storage::StorageEngine;
use ankurah::{Context, Node, PermissiveAgent};
use ankurah_commons::records::Ownership;
use anyhow::{Context as _, Result};
use std::sync::Arc;

/// A durable node over `storage`, ready to read and write, with the Commons' components that fwd
/// writes bound on it. They are bound at every start: a store that has their definitions already is
/// left as it is, and one that a build without some of them wrote gains those.
pub async fn open<SE>(storage: SE) -> Result<Node<SE, PermissiveAgent>>
where
    SE: StorageEngine + Send + Sync + 'static,
{
    let node = Node::new_durable(Arc::new(storage), PermissiveAgent::new());
    node.wait_ready().await.context("starting a node over the store")?;
    minted::bind(&node.context_async(DEFAULT_CONTEXT).await?).await.context("binding the Commons' components")?;
    Ok(node)
}

/// Binds, as the root context `root` of a node that a server shares among people, every component that a
/// client of fwd reads or writes there: the Commons' that [`open`] binds, fwd's own, and `Ownership`,
/// which says whose a record is. A node that has them is left as it is.
///
/// The server calls it before it lets a client in. Under ankurah-jwt-auth's agent a rule of the policy
/// names a component by its label, and a rule whose component the store does not define yet is bound to
/// the first definition registered with that label, whoever signed in registers it
/// (ankurah-jwt-auth 0.10.2, `authoring::schema_registered`). Once these are bound, each of their rules
/// holds fwd's definition.
pub async fn bind_all(root: &Context) -> Result<(), RetrievalError> {
    minted::bind(root).await?;
    root.resolve_model_id::<Project>().await?;
    root.resolve_model_id::<Principal>().await?;
    root.resolve_model_id::<Task>().await?;
    root.resolve_model_id::<Relation>().await?;
    root.resolve_model_id::<CodeAnchor>().await?;
    root.resolve_model_id::<MessageRouting>().await?;
    root.resolve_model_id::<Notification>().await?;
    root.resolve_model_id::<Scope>().await?;
    root.resolve_model_id::<Decision>().await?;
    root.resolve_model_id::<Placement>().await?;
    root.resolve_model_id::<Memory>().await?;
    root.resolve_model_id::<Migrated>().await?;
    root.resolve_model_id::<FormerId>().await?;
    root.resolve_model_id::<SessionConversation>().await?;
    root.resolve_model_id::<Ownership>().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memories::{self, Actor, NewMemory};
    use crate::model::{AgentRole, MessagePriority, NotificationType, PrincipalKind, PrincipalView, TaskView};
    use crate::ops::{self, CreateDecision, CreateScope, CreateTask, MessageContext};
    use crate::project_graph::{NodeGraph, ProjectGraph, ProjectRecord};
    use crate::session_key::Recording;
    use crate::working_set::Holder;
    use crate::{anchoring, intentions};
    use ankurah::EntityId;
    use ankurah_storage_sqlite::{register_id_bytes, SqliteStorageEngine};
    use rusqlite::{Connection, OpenFlags};
    use serde_json::json;
    use std::collections::BTreeSet;
    use std::path::Path;
    use uuid::Uuid;

    /// A new store holds the definition of each of the Commons' components that fwd writes once its node
    /// is handed out, before anything is read from it or written to it. The daemon's own reads would
    /// install some of them later, so what a client meets there (tests/first_writer.rs of the command)
    /// does not show that each is bound here.
    #[tokio::test]
    async fn a_node_is_handed_out_with_each_of_the_commons_components_bound() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("fwd.sqlite");
        let _node = open(SqliteStorageEngine::open(&path).await?).await?;
        let store = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let mut read = store.prepare("SELECT name FROM _ankurah_model")?;
        let defined = read.query_map([], |row| row.get(0))?.collect::<rusqlite::Result<BTreeSet<String>>>()?;
        let written = [
            "AcceptanceCriteria",
            "Attribution",
            "Closed",
            "Created",
            "Description",
            "Edited",
            "Intention",
            "Labels",
            "Message",
            "Priority",
            "Quotation",
            "Reason",
            "Repository",
            "Title",
        ];
        assert_eq!(defined, written.map(String::from).into());
        Ok(())
    }

    /// A daemon's store, after the work of its projects, defines the components that work writes, each
    /// with the properties written here, and holds each kind of record in the components written here, and
    /// so does the store once it is opened again, and once a daemon that starts later has hosted the same
    /// projects and done the work of one that had none yet, which it renamed. `Ownership`, by which a
    /// server that shares its node among people says whose a record is, is nowhere in it. Each project's
    /// work goes through a graph got in another way.
    #[tokio::test]
    async fn a_daemons_store_holds_what_its_projects_work_writes_and_nothing_else() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("fwd.sqlite");
        let projects = {
            let node = open(SqliteStorageEngine::open(&path).await?).await?;
            let ctx = node.context_async(DEFAULT_CONTEXT).await?;
            for graph in graphs(ctx.clone()).await? {
                work_in(&graph).await?;
            }
            ProjectGraph::ensure(ctx, Uuid::new_v4(), "left for later").await?.projects().await?
        };
        let defined = [
            "AcceptanceCriteria: criteria",
            "Attribution: speaker",
            "Closed: by closed outcome reason",
            "CodeAnchor: anchor_key anchored_text basis_blob basis_patch blob_sha commit_sha context_after \
             context_before created created_by end_line head_blob index_blob nearest_blob path pieces project \
             repo side span_key start_line symbol_path whole_file",
            "Created: by created",
            "Decision: area author closed closed_by closed_reason closed_reason_message consequences context \
             created decided decided_by decision number project scope status",
            "Description: description",
            "Edited: by edited",
            "Intention:",
            "Labels: labels",
            "Memory:",
            "Message: content reply_to thread",
            "MessageRouting: anchor context decision priority scope status task",
            "Notification: created notification_type originator priority project recipient status target \
             updated",
            "Placement: project",
            "Principal: active agent_role auth_subject display_name handle kind last_active member project \
             serves subject succeeded_by",
            "Priority: priority",
            "Project: name uuid",
            "Quotation: said source text",
            "Reason: reason",
            "Relation: closed closed_by closed_reason created created_by from_id kind last_used note position \
             project status to_id via",
            "Repository: default_branch name remote_urls",
            "Scope: context created created_by ended intention project started status",
            "SessionConversation: conversation first_carried project session",
            "Task: assignee closed closed_reason context created created_by needs_review not_before project \
             status updated",
            "Title: title",
        ];
        let kinds_of_record = [
            "AcceptanceCriteria Description Labels Priority Reason Task Title",
            "Attribution Created Placement Quotation",
            "Closed Created Description Edited Intention Placement Title",
            "Closed Created Edited Message MessageRouting Placement",
            "CodeAnchor",
            "Created Description Intention Placement Title",
            "Created Description Memory Placement Reason Title",
            "Created Message MessageRouting Placement",
            "Created Placement Quotation",
            "Decision Title",
            "Notification",
            "Placement Repository",
            "Principal",
            "Project",
            "Relation",
            "Scope Title",
            "SessionConversation",
        ];
        assert_eq!(definitions(&path)?, defined);
        assert_eq!(components_of_records(&path)?, kinds_of_record);

        let again = open(SqliteStorageEngine::open(&path).await?).await?;
        assert_eq!(definitions(&path)?, defined, "opened again");
        assert_eq!(components_of_records(&path)?, kinds_of_record, "opened again");

        // A daemon that starts later finds each project it hosts there already.
        let ctx = again.context_async(DEFAULT_CONTEXT).await?;
        for ProjectRecord { record, uuid, name } in projects {
            let left = name == "left for later";
            let name = if left { "taken up" } else { &name };
            let graph = ProjectGraph::ensure(ctx.clone(), uuid, name).await?;
            assert_eq!(graph.record(), record, "{name}: the project that was there");
            if left {
                work_in(&graph).await?;
                graph.rename("renamed while the daemon runs").await?;
            }
        }
        assert_eq!(definitions(&path)?, defined, "hosted again");
        assert_eq!(components_of_records(&path)?, kinds_of_record, "hosted again");
        Ok(())
    }

    /// Once `bind_all` has bound a shared node's root context, the store defines the twenty-nine
    /// components written here, and nothing defines another or changes a definition: not binding again,
    /// not the work of its projects with the records a migration makes, and not binding once more after
    /// the store is opened again. A component that is added to fwd and left out of `bind_all` is one the
    /// work defines.
    #[tokio::test]
    async fn a_shared_node_defines_every_component_its_projects_work_writes_once_it_is_bound() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("fwd.sqlite");
        let of_the_commons = [
            "AcceptanceCriteria",
            "Attribution",
            "Closed",
            "Created",
            "Description",
            "Edited",
            "Intention",
            "Labels",
            "Message",
            "Ownership",
            "Priority",
            "Quotation",
            "Reason",
            "Repository",
            "Title",
        ];
        let of_fwd = [
            "CodeAnchor",
            "Decision",
            "FormerId",
            "Memory",
            "MessageRouting",
            "Migrated",
            "Notification",
            "Placement",
            "Principal",
            "Project",
            "Relation",
            "Scope",
            "SessionConversation",
            "Task",
        ];
        let written: BTreeSet<String> = of_the_commons.into_iter().chain(of_fwd).map(String::from).collect();

        let bound = {
            let root = shared_root(&path).await?;
            bind_all(&root).await?;
            let bound = catalogue(&path)?;
            let names = lines(&path, "SELECT name FROM _ankurah_model")?;
            assert_eq!(names.len(), 29);
            assert_eq!(names.into_iter().collect::<BTreeSet<_>>(), written);

            bind_all(&root).await?;
            assert_eq!(catalogue(&path)?, bound, "bound twice");

            for graph in graphs(root).await? {
                let task = work_in(&graph).await?;
                records_of_a_migration(&graph, task).await?;
            }
            assert_eq!(catalogue(&path)?, bound, "after the work");
            bound
        };

        bind_all(&shared_root(&path).await?).await?;
        assert_eq!(catalogue(&path)?, bound, "opened and bound again");
        Ok(())
    }

    /// The root context of a node over the store at `path` that a server makes itself, with nothing
    /// bound on it.
    async fn shared_root(path: &Path) -> Result<Context> {
        let node = Node::new_durable(Arc::new(SqliteStorageEngine::open(path).await?), PermissiveAgent::new());
        node.wait_ready().await?;
        Ok(node.context_async(DEFAULT_CONTEXT).await?)
    }

    /// Every definition of the store at `path` by its id: each component, each property, and which
    /// component each property is of.
    fn catalogue(path: &Path) -> Result<Vec<String>> {
        lines(
            path,
            "SELECT 'component ' || id || ' ' || name AS line FROM _ankurah_model
             UNION ALL SELECT 'property ' || id || ' ' || name FROM _ankurah_property
             UNION ALL SELECT 'property ' || property || ' of component ' || model FROM _ankurah_model_property
             ORDER BY line",
        )
    }

    /// A line for each component the store at `path` defines: its name, then the names of its properties.
    /// Two definitions of one name are two lines.
    fn definitions(path: &Path) -> Result<Vec<String>> {
        lines(
            path,
            "SELECT m.name || ':' || coalesce(' ' || group_concat(p.name, ' ' ORDER BY p.name), '') AS line
             FROM _ankurah_model AS m
             LEFT JOIN _ankurah_model_property AS declared ON declared.model = m.id
             LEFT JOIN _ankurah_property AS p ON p.id = declared.property
             GROUP BY m.id ORDER BY line",
        )
    }

    /// The names of the components that a record of the store at `path` is in, a line for each set of them
    /// that a record has; one the store has no name for is `(undefined)`. The store names a component there
    /// by a tag of four bytes, all of them 0 for a component that is defined in the store, and then the
    /// bytes of its id. Another tag is one of Ankurah's own, which hold the definitions.
    fn components_of_records(path: &Path) -> Result<Vec<String>> {
        lines(
            path,
            "SELECT DISTINCT group_concat(coalesce(m.name, '(undefined)'), ' ' ORDER BY m.name) AS line
             FROM _ankurah_entity_model AS record
             LEFT JOIN _ankurah_model AS m ON ankurah_id_bytes(m.id) = substr(record.model_key, 5)
             WHERE substr(record.model_key, 1, 4) = x'00000000'
             GROUP BY record.entity_id ORDER BY line",
        )
    }

    /// The one column of what `select` reads from the store at `path`.
    fn lines(path: &Path, select: &str) -> Result<Vec<String>> {
        let store = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        register_id_bytes(&store)?;
        let mut read = store.prepare(select)?;
        let lines = read.query_map([], |row| row.get(0))?.collect::<rusqlite::Result<_>>()?;
        Ok(lines)
    }

    /// A graph from each way there is to get one on the node `ctx` is a context on, each of a project of
    /// its own.
    async fn graphs(ctx: Context) -> Result<[ProjectGraph; 6]> {
        let ensured = ProjectGraph::ensure(ctx.clone(), Uuid::new_v4(), "ensured").await?;
        for name in ["opened", "reached", "beside", "of a record", "listed"] {
            ProjectGraph::ensure(ctx.clone(), Uuid::new_v4(), name).await?;
        }
        let projects = ensured.projects().await?;
        let named = |name| projects.iter().find(|p| p.name == name).expect("a project of that name");

        let opened = ProjectGraph::open(ctx.clone(), named("opened").uuid).await?;
        let reached = opened.graph_of_project(named("reached"));
        let beside = opened.graph_of(&a_record_of(&opened.graph_of_project(named("beside"))).await?)?;
        let node = NodeGraph::new(ctx);
        let of_record = node.graph_of(&a_record_of(&opened.graph_of_project(named("of a record"))).await?)?;
        let listed = node.projects().await?.into_iter().find(|g| g.record() == named("listed").record);
        Ok([ensured, opened, reached, beside, of_record, listed.expect("the node lists each project")])
    }

    /// A record of `graph`'s project, by which its graph is found.
    async fn a_record_of(graph: &ProjectGraph) -> Result<PrincipalView> {
        let person = ops::ensure_principal(graph, "ada", "Ada", PrincipalKind::Human, None).await?;
        Ok(graph.get(person).await?)
    }

    /// Does a project's work in `graph`'s: makes a record of every kind that an operation of fwd makes.
    /// The task it made.
    async fn work_in(graph: &ProjectGraph) -> Result<EntityId> {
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

        let checkout = tempfile::tempdir()?;
        anchoring::git(checkout.path(), &["init", "-q", "-b", "main"])?;
        anchoring::git(checkout.path(), &["remote", "add", "origin", "https://example.com/replica.git"])?;
        std::fs::write(checkout.path().join("retry.rs"), "fn retry() {}\n")?;
        let repo = ops::ensure_repo(graph, checkout.path()).await?;
        let on_file = anchoring::form_whole_file(checkout.path(), "retry.rs")?;
        ops::create_anchor(graph, agent, repo, &on_file).await?;

        let (session, carried) = (Uuid::new_v4().to_string(), Uuid::new_v4().to_string());
        Recording::Conversations { session, carried, listed: Vec::new() }.write(graph).await?;
        Ok(task)
    }

    /// Writes in `graph`'s project what a migration alone writes, and no operation: its mark, here on the
    /// task `task`, and an id that task had before.
    async fn records_of_a_migration(graph: &ProjectGraph, task: EntityId) -> Result<()> {
        let trx = graph.begin();
        let migration = "a migration".into();
        trx.edit(&graph.get::<TaskView>(task).await?)?.add_components(Migrated { migration }).await?;
        let former = EntityId::random().to_base64();
        trx.create(&FormerId { project: graph.project(), former, record: task }).await?;
        trx.commit().await?;
        Ok(())
    }
}
