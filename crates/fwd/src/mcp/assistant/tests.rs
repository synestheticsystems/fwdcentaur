//! The hosted endpoint as an assistant calls it, over a node whose store lets everyone read and write it: who
//! the caller is, which principal its calls act as, and what it is answered, and not what a policy lets
//! through.

mod at_work;
mod first_writes;
mod marked_read_only;
mod nothing_yet;
mod principal;
mod refused;

#[path = "../../../tests/common/clock.rs"]
mod clock;
#[path = "../../../tests/common/records.rs"]
mod records;

use super::{Assistant, CHATGPT};
use crate::mcp::caller::Caller;
use crate::mcp::person::{Person, PersonHosting};
use crate::mcp::{Endpoint, NoWake, Operations, Outcome};
use ankurah::policy::DEFAULT_CONTEXT;
use ankurah::EntityId;
use ankurah_storage_sqlite::{SqliteConnectionManager, SqliteStorageEngine};
use anyhow::Result;
use fwd_core::model::{ActiveHourView, PrincipalView, TaskView};
use fwd_core::project::Paths;
use fwd_core::project_graph::ProjectGraph;
use fwd_core::subject::{self, Issuer};
use records::{records, Records};
use serde_json::{json, Value};
use std::sync::Arc;
use uuid::Uuid;

const PAGE: &str = "https://web.example.com/";

/// A hosted endpoint over a node with two projects, `garden` and `orchard`. Its store is a file, since one in memory
/// has one connection, by which calls that arrive together would run one after the other.
struct Hosted {
    _folder: tempfile::TempDir,
    store: bb8::Pool<SqliteConnectionManager>,
    garden: ProjectGraph,
    orchard: ProjectGraph,
    hosting: PersonHosting,
    operations: Operations,
}

impl Hosted {
    async fn new() -> Result<Hosted> {
        let folder = tempfile::tempdir()?;
        let engine = SqliteStorageEngine::open(folder.path().join("store.sqlite")).await?;
        let store = engine.pool().clone();
        let node = fwd_core::durable::open(engine).await?;
        let ctx = node.context_async(DEFAULT_CONTEXT).await?;
        let garden = ProjectGraph::ensure(ctx.clone(), Uuid::new_v4(), "garden").await?;
        let orchard = ProjectGraph::ensure(ctx.clone(), Uuid::new_v4(), "orchard").await?;
        let paths = Paths { runtime_dir: folder.path().join("run"), data_dir: folder.path().join("data") };
        let hosting = PersonHosting::open(ctx, paths, PAGE.into()).await?;
        let operations = Operations::new(Endpoint::Hosted, Arc::new(NoWake));
        Ok(Hosted { _folder: folder, store, garden, orchard, hosting, operations })
    }

    /// The call of `tool` in the project `garden`.
    async fn call(&self, caller: &Caller, tool: &str, args: Value) -> Outcome {
        self.call_in("garden", caller, tool, args).await
    }

    async fn call_in(&self, project: &str, caller: &Caller, tool: &str, mut args: Value) -> Outcome {
        args["project"] = json!(project);
        self.operations.call(&self.hosting, caller, tool, args.as_object().expect("an object")).await
    }

    /// What the call answered, for one that is to succeed.
    async fn answer(&self, caller: &Caller, tool: &str, args: Value) -> Value {
        self.call(caller, tool, args).await.result.unwrap_or_else(|why| panic!("{tool}: {why}"))
    }

    /// The principal of `garden` that acts for `caller`, by the graph.
    async fn principal_of(&self, caller: &Caller) -> Result<Option<PrincipalView>> {
        subject::principal_of(&self.garden, &caller.subject()).await
    }

    /// The principal that made the task of `garden` whose id an answer gave as `id`.
    async fn maker_of_task(&self, id: &Value) -> Result<EntityId> {
        let task: TaskView = self.garden.get(id.as_str().expect("an id").parse()?).await?;
        Ok(task.created_by()?.id()?)
    }

    /// The session of each active hour of the store.
    async fn sessions_at_work(&self) -> Result<Vec<String>> {
        let hours = self.garden.all::<ActiveHourView>().await?;
        Ok(hours.iter().map(|hour| hour.session()).collect::<Result<_, _>>()?)
    }

    async fn records(&self) -> Result<Records> {
        Ok(self.store.get().await?.with_connection(|store| Ok(records(store)?)).await?)
    }
}

fn signed_in(client: &Issuer, id: &str) -> Result<Assistant> {
    let person = Person { id: id.into(), email: format!("{id}@example.com"), name: None };
    Assistant::signed_in(client, person)
}

/// The assistant of the person whose record is `id`.
fn assistant(id: &str) -> Caller {
    Caller::Assistant(signed_in(&CHATGPT, id).expect("an id"))
}

#[test]
fn an_assistant_is_one_agent_for_each_person_and_client() -> Result<()> {
    let adas = signed_in(&CHATGPT, "ada")?;
    assert_eq!(adas.agent().to_string(), "chatgpt:ada/ada");
    assert!(adas.agent().is_own_thread(), "and no subagent of its session's");
    let renamed = Person { id: "ada".into(), email: "lovelace@example.com".into(), name: Some("Ada".into()) };
    assert_eq!(Assistant::signed_in(&CHATGPT, renamed)?.agent(), adas.agent(), "whatever the person is called");
    assert_ne!(signed_in(&CHATGPT, "bo")?.agent(), adas.agent());
    assert_ne!(signed_in(&Issuer::new("zed9"), "ada")?.agent(), adas.agent());
    Ok(())
}

#[test]
fn a_persons_record_id_is_an_id_a_subject_holds() {
    let id = EntityId::random().to_base64();
    assert_eq!(assistant(&id).subject(), format!("chatgpt:{id}/{id}"));
    for (no_id, why) in
        [("ada/1", "a slash ends a session's key"), ("ada:1", "a colon ends an issuer"), ("", "an id is not empty")]
    {
        let refused = signed_in(&CHATGPT, no_id).expect_err(why).to_string();
        assert!(refused.contains(&format!("`{no_id}` is not a session's key")), "{refused}");
    }
}

#[test]
fn an_assistants_names_are_its_clients_word_and_the_end_of_its_persons_id() -> Result<()> {
    let id = "Zk3-x_9AbCdEfGh012345";
    assert_eq!(
        assistant(id).handles(),
        ["chatgpt-gh012345", "chatgpt-cdefgh012345", "chatgpt-x9abcdefgh012345", "chatgpt-zk3x9abcdefgh012345"]
    );
    assert_eq!(Caller::Assistant(signed_in(&Issuer::new("zed9"), id)?).handles()[0], "zed9-gh012345");
    Ok(())
}
