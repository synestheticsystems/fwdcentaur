//! Writes into a data folder of fwd the records that only an earlier build could have written, with
//! `fwd-core` of the build that hosts the folder afterwards. It is an example of that build's
//! `fwd-core` and is built in its tree (`make.py` beside this file says how); nothing in this
//! repository builds it.
//!
//! `old_records before <data folder>` makes the store, on a node that never saw the definitions the
//! Commons mint, and the index that names its two projects. `old_records last <data folder>` writes
//! the store's last event, on a record of a conversation that `fwd admin undo-session-keys` undid.
//! `old_records hold <data folder> <project> <task> <reason>` puts a task on hold whatever its status
//! is, and `old_records formerly <data folder> <project> <record>` says that a record had another id
//! once. No daemon serves the folder while one of them runs.
//!
//! Every name, word and id here is made up.

use ankurah::model::Mutable;
use ankurah::property::{Json, Ref};
use ankurah::{policy::DEFAULT_CONTEXT, Context, EntityId, Node, PermissiveAgent};
use ankurah_storage_sqlite::SqliteStorageEngine;
use anyhow::{bail, ensure, Context as _, Result};
use fwd_core::conversion::repos::before_d261::Repo;
use fwd_core::intentions::before_d229;
use fwd_core::model::*;
use fwd_core::ops::{self, CreateScope, CreateTask};
use fwd_core::project::{Index, NamedProject, Paths};
use fwd_core::project_graph::ProjectGraph;
use fwd_core::{durable, now_ms};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

const HARBOR: &str = "6f1c2a90-3b5d-4c7e-8a21-0d9e4b7c5f13";
const ORCHARD: &str = "b24e7d08-95a1-4f36-9c60-7e18d3a2f54b";
const HARBOR_REMOTE: &str = "git@example.com:tidewater/harbor.git";
const ORCHARD_REMOTE: &str = "git@example.com:tidewater/orchard.git";

/// What an earlier build declared under a label that this build declares otherwise.
mod earlier {
    use ankurah::{Model, Ref};
    use fwd_core::model::{PrincipalKind, Project};
    use serde::{Deserialize, Serialize};

    /// A principal without what later builds added to it, whether it belongs to its project among
    /// that, and with its role as the word that was stored.
    #[derive(Model, Debug, Clone, Serialize, Deserialize)]
    #[model(no_ffi)]
    pub struct Principal {
        pub project: Ref<Project>,
        #[active_type(LWW)]
        pub kind: PrincipalKind,
        #[active_type(LWW)]
        pub handle: String,
        #[active_type(LWW)]
        pub display_name: String,
        #[active_type(LWW)]
        pub auth_subject: Option<String>,
        #[active_type(LWW)]
        pub agent_role: Option<String>,
        pub active: bool,
    }

    /// Whose words a record holds, declared by its label alone, so that a node that never saw the
    /// Commons' definition of that label makes one of its own.
    #[derive(Model, Debug, Clone, Serialize, Deserialize)]
    #[model(label = "records.attribution")]
    #[model(no_ffi)]
    pub struct Attribution {
        pub speaker: Ref<ankurah_commons::identity::Principal>,
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["before", folder] => before(Path::new(folder)).await,
        ["last", folder] => last(Path::new(folder)).await,
        ["hold", folder, project, task, reason] => {
            hold(&opened(Path::new(folder), project).await?, EntityId::from_base64(task)?, reason).await
        }
        ["formerly", folder, project, record] => {
            let graph = opened(Path::new(folder), project).await?;
            formerly(&graph, &EntityId::random().to_base64(), EntityId::from_base64(record)?).await
        }
        _ => bail!(
            "usage: old_records before|last <data folder>, hold <data folder> <project> <task> <reason>, or \
             formerly <data folder> <project> <record>"
        ),
    }
}

/// The folder as the last build before the Commons' minted definitions left it.
async fn before(folder: &Path) -> Result<()> {
    let paths = Paths { runtime_dir: folder.with_extension("run"), data_dir: folder.to_path_buf() };
    paths.ensure()?;
    ensure!(!paths.store_path().exists(), "{} holds a store already", folder.display());
    let node =
        Node::new_durable(Arc::new(SqliteStorageEngine::open(&paths.store_path()).await?), PermissiveAgent::new());
    node.system.create().await?;
    let ctx = node.context_async(DEFAULT_CONTEXT).await?;
    let harbor = hosted(&paths, &ctx, HARBOR, "harbor", HARBOR_REMOTE).await?;
    let orchard = hosted(&paths, &ctx, ORCHARD, "orchard", ORCHARD_REMOTE).await?;
    let cast = Cast::made(&ctx, &harbor).await?;

    let first = first_records(&harbor, &cast).await?;
    let of_orchard = principal(&ctx, &orchard, "mira", None).await?;
    let elsewhere =
        comment(&orchard, of_orchard, "The pickers ask for the tide table too.", Some(first.task), json!({}));
    let elsewhere = elsewhere.await?;
    let placed = placed_as_before(&harbor, &cast, &first).await?;
    holds_no_move_ended(&harbor, &cast).await?;
    intentions(&harbor, &cast).await?;
    repository_and_anchor(&harbor, &cast).await?;

    // Every id people could have cited before the projects' stores were merged into one, which gave
    // each record another id.
    for record in [first.task, first.message, first.scope, cast.heron, placed.task, placed.relation] {
        formerly(&harbor, &EntityId::random().to_base64(), record).await?;
    }
    formerly(&orchard, &EntityId::random().to_base64(), elsewhere).await?;
    a_reference_only_a_former_id_knows(&harbor, &cast, first.task, placed.task).await?;
    notifications(&harbor, &cast, first.task).await
}

/// The project `uuid` names in the store, and in the index with its repository.
async fn hosted(paths: &Paths, ctx: &Context, uuid: &str, name: &str, remote: &str) -> Result<ProjectGraph> {
    let project = NamedProject { id: uuid.parse()?, name: name.to_string() };
    Index::update(paths, |index| index.register(&project, Some(&ops::repo_key(remote))))?;
    Ok(ProjectGraph::ensure(ctx.clone(), project.id, name).await?)
}

/// A principal of `graph`'s project as an earlier build made it: an agent that stores the role
/// `role`, or with none a person.
async fn principal(ctx: &Context, graph: &ProjectGraph, handle: &str, role: Option<&str>) -> Result<EntityId> {
    let trx = ctx.begin();
    let made = trx
        .create(&earlier::Principal {
            project: graph.project(),
            kind: if role.is_some() { PrincipalKind::Agent } else { PrincipalKind::Human },
            handle: handle.into(),
            display_name: if role.is_some() { handle.into() } else { "Mira Solano".into() },
            auth_subject: None,
            agent_role: role.map(str::to_string),
            active: true,
        })
        .await?
        .id();
    trx.commit().await?;
    Ok(made)
}

/// Harbor's principals: its person, and one agent for each thing that `fwd admin migrate` does with
/// one that does not say whether it belongs or that stores the role `supervisor`.
struct Cast {
    mira: EntityId,
    /// Did work in the project.
    heron: EntityId,
    /// Wrote only messages in it.
    sandpiper: EntityId,
    /// Held the role `supervisor`, and wrote last of the two that did.
    wren: EntityId,
}

impl Cast {
    async fn made(ctx: &Context, harbor: &ProjectGraph) -> Result<Cast> {
        let mira = principal(ctx, harbor, "mira", None).await?;
        let heron = principal(ctx, harbor, "heron", Some("implementer")).await?;
        let sandpiper = principal(ctx, harbor, "sandpiper", Some("implementer")).await?;
        // Only read there.
        principal(ctx, harbor, "plover", Some("reviewer")).await?;
        // Held the role `supervisor` too, and wrote nothing.
        principal(ctx, harbor, "dunlin", Some("supervisor")).await?;
        let wren = principal(ctx, harbor, "wren", Some("supervisor")).await?;
        Ok(Cast { mira, heron, sandpiper, wren })
    }
}

/// The first task, message and scope of the store. The recipe writes the task and the message again
/// after every other of their kind, so that their rows stand last.
struct First {
    task: EntityId,
    message: EntityId,
    scope: EntityId,
}

async fn first_records(harbor: &ProjectGraph, cast: &Cast) -> Result<First> {
    let task = task(harbor, cast.mira, "Chart the tides at the north pier").await?;
    let message = comment(harbor, cast.sandpiper, "The gauge reads low at dawn.", Some(task), json!({})).await?;
    comment(harbor, cast.wren, "Who reads the gauge on Sundays?", None, json!({ "to": "supervisor" })).await?;
    let spec = CreateScope {
        title: "Tide tables".into(),
        intention: "A table for every pier.".into(),
        repo: None,
        branches: Vec::new(),
        status: ScopeStatus::Active,
    };
    let scope = ops::create_scope(harbor, cast.heron, spec).await?;
    // The owner and the heartbeat a scope had once.
    let had: before_d108::ScopeView = harbor.get(scope).await?;
    let trx = harbor.begin();
    let edited = trx.edit(&had)?;
    edited.owner()?.set(&Some(Ref::new(cast.heron)))?;
    edited.last_heartbeat()?.set(&Some(now_ms()))?;
    edited.heartbeat_ttl_s()?.set(&Some(600))?;
    trx.commit().await?;
    Ok(First { task, message, scope })
}

async fn task(graph: &ProjectGraph, by: EntityId, title: &str) -> Result<EntityId> {
    ops::create_task(graph, by, CreateTask { title: title.into(), ..Default::default() }).await
}

/// A comment by `author`, on `task` where one is given, with `context` as it was stored.
async fn comment(
    graph: &ProjectGraph,
    author: EntityId,
    content: &str,
    task: Option<EntityId>,
    context: Value,
) -> Result<EntityId> {
    let trx = graph.begin();
    let made = trx
        .create(&Message {
            project: graph.project(),
            author: Ref::new(author),
            created: now_ms(),
            content: content.into(),
            priority: Priority::Next,
            status: MessageStatus::Active,
            task: task.map(Ref::new),
            anchor: None,
            scope: None,
            decision: None,
            reply_to: None,
            thread: None,
            context: Json::new(context),
            resolved_by: None,
            resolved: None,
            edited: None,
            edited_by: None,
        })
        .await?
        .id();
    trx.commit().await?;
    Ok(made)
}

async fn relation(
    graph: &ProjectGraph,
    by: EntityId,
    kind: RelationKind,
    (from_id, to_id): (EntityId, EntityId),
) -> Result<EntityId> {
    let trx = graph.begin();
    let made = trx
        .create(&Relation {
            project: graph.project(),
            kind,
            from_id,
            to_id,
            status: RelationStatus::Accepted,
            created_by: Ref::new(by),
            created: now_ms(),
            via: Json::new(json!({ "actor_id": by.to_base64() })),
            note: None,
            position: None,
            closed_by: None,
            closed: None,
            closed_reason: None,
        })
        .await?
        .id();
    trx.commit().await?;
    Ok(made)
}

/// A task that `assigned_to` joins to a scope, and the relation that joins it.
struct Placed {
    task: EntityId,
    relation: EntityId,
}

/// Two tasks placed in the scope as two earlier builds placed one: by a relation of the kind
/// `assigned_to`, and by the scope's id in the task's context alone.
async fn placed_as_before(harbor: &ProjectGraph, cast: &Cast, first: &First) -> Result<Placed> {
    let by_relation = task(harbor, cast.heron, "Copy the south pier's table").await?;
    let joined = (by_relation, first.scope);
    let relation = relation(harbor, cast.heron, RelationKind::AssignedTo, joined).await?;
    let by_context = task(harbor, cast.heron, "Check the table against the gauge").await?;
    let view: TaskView = harbor.get(by_context).await?;
    let trx = harbor.begin();
    trx.edit(&view)?.context()?.set(&Json::new(json!({ "scope_id": first.scope.to_base64() })))?;
    trx.commit().await?;
    Ok(Placed { task: by_relation, relation })
}

/// One task of every status that a hold no longer applies to, each with a hold still, as a build
/// left it that checked no status and whose moves ended no hold.
async fn holds_no_move_ended(harbor: &ProjectGraph, cast: &Cast) -> Result<()> {
    let cases = [
        ("Paint the gauge board", TaskStatus::Proposed, None, "Wait for the paint."),
        ("Log the spring tides", TaskStatus::InReview, Some(cast.heron), "Wait for the new moon."),
        ("Oil the gauge's hinge", TaskStatus::Done, Some(cast.heron), "Wait for the oil."),
        ("Move the gauge to the breakwater", TaskStatus::Cancelled, None, "Wait for the harbour master."),
        ("Print the table on cloth", TaskStatus::Rejected, None, "Wait for a printer that takes cloth."),
    ];
    for (title, status, assignee, reason) in cases {
        let spec = CreateTask { title: title.into(), propose: status == TaskStatus::Proposed, ..Default::default() };
        let task = ops::create_task(harbor, cast.mira, spec).await?;
        if assignee.is_some() {
            ops::assign(harbor, cast.mira, task, assignee).await?;
        }
        hold(harbor, task, reason).await?;
        if status == TaskStatus::Proposed {
            continue;
        }
        let view: TaskView = harbor.get(task).await?;
        let trx = harbor.begin();
        let moved = trx.edit(&view)?;
        moved.status()?.set(&status)?;
        moved.updated()?.set(&now_ms())?;
        if status != TaskStatus::InReview {
            moved.closed()?.set(&Some(now_ms()))?;
        }
        trx.commit().await?;
    }
    Ok(())
}

/// Puts `task` on hold as a build did that checked no status.
async fn hold(graph: &ProjectGraph, task: EntityId, reason: &str) -> Result<()> {
    let view: TaskView = graph.get(task).await?;
    let trx = graph.begin();
    trx.edit(&view)?.hold()?.set(&Some(reason.to_string()))?;
    trx.commit().await?;
    Ok(())
}

/// Three intentions on the definitions the node made for itself: one written down for the person,
/// one of those reworded since, and one in the person's own words that was fulfilled.
async fn intentions(harbor: &ProjectGraph, cast: &Cast) -> Result<()> {
    let open = ("Every pier has a table", "A boat at any pier finds the day's tides on the pier.");
    let reworded = ("The table is read at a glance", "Someone on a moving deck reads the next high tide at once.");
    let fulfilled = ("The gauge is read every day", "No day of the year is missing from the log.");
    for (title, words, status, by) in [
        (open.0, open.1, "open", cast.heron),
        (reworded.0, reworded.1, "open", cast.heron),
        (fulfilled.0, fulfilled.1, "fulfilled", cast.mira),
    ] {
        let trx = harbor.begin();
        let old = before_d229::Intention { title: title.into(), words: words.into(), status: status.into() };
        let made = trx.create_placed(&old).await?;
        let record = Mutable::entity(&*made);
        let written = now_ms();
        trx.add(record, &before_d229::Creation { created_by: Ref::new(by), created: written }).await?;
        if by != cast.mira {
            trx.add(record, &earlier::Attribution { speaker: Ref::new(cast.mira) }).await?;
        }
        if title == reworded.0 {
            let edit = before_d229::LastEdit { edited: written + 1, edited_by: Some(Ref::new(cast.heron)) };
            trx.add(record, &edit).await?;
        }
        if status == "fulfilled" {
            let closure = before_d229::Closure {
                closed: Some(written + 2),
                closed_by: Some(Ref::new(cast.mira)),
                reason: Some("The log has no gap.".into()),
                reason_message: None,
            };
            trx.add(record, &closure).await?;
        }
        trx.commit().await?;
    }
    Ok(())
}

/// The harbor's repository as fwd's own model had it, and an anchor in it from before anchors had
/// keys, on lines 2 and 3 of the `tides.txt` that the recipe commits: its text and the three lines on
/// either side are what the build compares before it gives the anchor a key.
async fn repository_and_anchor(harbor: &ProjectGraph, cast: &Cast) -> Result<()> {
    let trx = harbor.begin();
    let old = Repo {
        project: harbor.project(),
        name: "harbor".into(),
        remote_urls: Json::new(json!([HARBOR_REMOTE])),
        default_branch: "main".into(),
    };
    let repo = trx.create(&old).await?.id();
    trx.create(&CodeAnchor {
        project: harbor.project(),
        repo,
        path: "tides.txt".into(),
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
        start_line: 1,
        end_line: 3,
        whole_file: None,
        anchored_text: "high 04:10\nlow 10:25".into(),
        context_before: "north pier".into(),
        context_after: "high 16:40\nlow 22:55\nsouth pier".into(),
        pieces: Json::new(json!([])),
        symbol_path: None,
        created_by: Ref::new(cast.heron),
        created: now_ms(),
    })
    .await?;
    trx.commit().await?;
    Ok(())
}

/// Says that `record` had the id `former` before it was renumbered.
async fn formerly(graph: &ProjectGraph, former: &str, record: EntityId) -> Result<()> {
    let trx = graph.begin();
    trx.create(&FormerId { project: graph.project(), former: former.into(), record }).await?;
    trx.commit().await?;
    Ok(())
}

/// A relation whose end `to_id` is an id that names no record any more, and that a former id says
/// was `to`'s.
async fn a_reference_only_a_former_id_knows(
    harbor: &ProjectGraph,
    cast: &Cast,
    from: EntityId,
    to: EntityId,
) -> Result<()> {
    let gone = EntityId::random();
    relation(harbor, cast.heron, RelationKind::RelatesTo, (from, gone)).await?;
    formerly(harbor, &gone.to_base64(), to).await
}

/// Two notifications that two writers changed at once: one whose head has kept two tips since, and
/// one that a later write joined. Both writers of the second set its status, and so does the write
/// that joined them. A third names, in its JSON, a message by an id that names nothing.
async fn notifications(harbor: &ProjectGraph, cast: &Cast, task: EntityId) -> Result<()> {
    let about = json!({ "type": "Task", "id": task.to_base64() });
    let told = |originator: Value| {
        let kind = NotificationType::TaskCommented;
        ops::create_notification(harbor, cast.mira, kind, Priority::Later, about.clone(), originator)
    };
    let actor = json!({ "actor_id": cast.heron.to_base64() });
    told(json!({ "actor_id": cast.heron.to_base64(), "message_id": EntityId::random().to_base64() })).await?;

    let parted: NotificationView = harbor.get(told(actor.clone()).await?).await?;
    let (one, other) = (harbor.begin(), harbor.begin());
    one.edit(&parted)?.status()?.set(&NotificationStatus::Read)?;
    other.edit(&parted)?.updated()?.set(&Some(now_ms()))?;
    one.commit().await?;
    other.commit().await?;

    let joined = told(actor).await?;
    let view: NotificationView = harbor.get(joined).await?;
    let (one, other) = (harbor.begin(), harbor.begin());
    one.edit(&view)?.status()?.set(&NotificationStatus::Read)?;
    other.edit(&view)?.status()?.set(&NotificationStatus::Dismissed)?;
    one.commit().await?;
    other.commit().await?;
    let view: NotificationView = harbor.get(joined).await?;
    let trx = harbor.begin();
    trx.edit(&view)?.status()?.set(&NotificationStatus::Read)?;
    trx.commit().await?;
    Ok(())
}

/// Says once more, later than every other event of the store, when the back-out undid a record of a
/// conversation, so that the greatest timestamp of the store is on that record.
async fn last(folder: &Path) -> Result<()> {
    let harbor = opened(folder, HARBOR).await?;
    let records: Vec<SessionConversationView> = harbor.all().await?;
    let mut undone = Vec::new();
    for record in records {
        if record.undone()?.is_some() {
            undone.push(record);
        }
    }
    let record = undone.first().context("no record of a conversation is undone")?;
    // An event's time is in milliseconds, and this one is to be later than any other.
    tokio::time::sleep(Duration::from_millis(50)).await;
    let trx = harbor.begin();
    trx.edit(record)?.undone()?.set(&Some(now_ms()))?;
    trx.commit().await?;
    Ok(())
}

/// The project `project` of the store that the folder holds.
async fn opened(folder: &Path, project: &str) -> Result<ProjectGraph> {
    let store: PathBuf = folder.join("store.sqlite");
    ensure!(store.is_file(), "{} holds no store", folder.display());
    let node = durable::open(SqliteStorageEngine::open(&store).await?).await?;
    Ok(ProjectGraph::open(node.context_async(DEFAULT_CONTEXT).await?, project.parse()?).await?)
}
