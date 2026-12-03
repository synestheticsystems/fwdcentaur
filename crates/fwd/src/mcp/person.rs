//! A person signed in to a hosted endpoint: their principal in each of their projects, and the
//! projects a call of theirs works in, read through the person's own context on the hosted node,
//! so that the node's policy, not the endpoint, decides which records the person reaches.

use super::Hosting;
use ankurah::{Context, EntityId};
use anyhow::{bail, Result};
use fwd_core::model::{Principal, PrincipalKind, PrincipalView};
use fwd_core::project::{NamedProject, Paths};
use fwd_core::project_graph::{NodeGraph, ProjectGraph};
use fwd_core::query::with_strings;
use uuid::Uuid;

/// The handle a person's principal is made with in a project where they have none: their email's
/// local part, lowercased, with every character but a letter, a digit or `-` made a `-`; `person`
/// when that leaves nothing. The web app makes a person's principal with the same handle, so that
/// whichever door a person comes in by first names them alike.
pub fn person_handle(email: &str) -> String {
    let local = email.rsplit_once('@').map_or(email, |(local, _)| local);
    let handle: String = local
        .chars()
        .map(|c| c.to_ascii_lowercase())
        .map(|c| if c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' { c } else { '-' })
        .collect();
    if handle.is_empty() {
        "person".into()
    } else {
        handle
    }
}

/// The person principal of the project whose `auth_subject` is `auth_subject`, the id of the
/// person's record on the hosted node, when there is one. Two are refused, since a command acts as
/// one.
pub async fn person_principal(graph: &ProjectGraph, auth_subject: &str) -> Result<Option<PrincipalView>> {
    let bound: Vec<PrincipalView> = graph.fetch(with_strings("auth_subject = ?", &[auth_subject])?).await?;
    let mut people: Vec<PrincipalView> =
        bound.into_iter().filter(|p| p.kind().is_ok_and(|k| k == PrincipalKind::Human)).collect();
    if people.len() > 1 {
        bail!("{} person principals of this project are the signed-in person, and a call acts as one", people.len());
    }
    Ok(people.pop())
}

/// The person principal of the project that `auth_subject` names ([`person_principal`]), made now
/// when there is none, with `handle` and `display_name`, as `ops::ensure_principal` makes the CLI's
/// person: active, with no role, and not yet belonging to the project, which a command that
/// writes work there makes it (`ops::join`).
pub async fn ensure_person(
    graph: &ProjectGraph,
    auth_subject: &str,
    handle: &str,
    display_name: &str,
) -> Result<EntityId> {
    if let Some(found) = person_principal(graph, auth_subject).await? {
        return Ok(found.id());
    }
    let trx = graph.begin();
    let id = trx
        .create(&Principal {
            project: graph.project(),
            kind: PrincipalKind::Human,
            handle: handle.to_string(),
            display_name: display_name.to_string(),
            auth_subject: Some(auth_subject.to_string()),
            agent_role: None,
            active: true,
            member: Some(false),
            subject: None,
            succeeded_by: None,
            serves: None,
            last_active: None,
        })
        .await?
        .id();
    trx.commit().await?;
    Ok(id)
}

/// The projects one call of a signed-in person works in: those the person's context reads on the
/// hosted node, which its policy keeps to the projects the person owns, each by its graph over that
/// context. A hosted endpoint makes one for each call, from the token that call carries, so that
/// nothing one call reads through is reachable from another's.
pub struct PersonHosting {
    paths: Paths,
    page: String,
    projects: Vec<(NamedProject, ProjectGraph)>,
}

impl PersonHosting {
    /// The projects `ctx`, a person's context on the hosted node, reads; `paths` are the server's
    /// own folders, whose runtime folder holds the node's move lock (`task_move::MoveLock`), and
    /// `page` the address of the web app where the person sees their projects.
    pub async fn open(ctx: Context, paths: Paths, page: String) -> Result<PersonHosting> {
        // Every project's record is read once to make a graph and once more for its UUID and
        // name, since fwd-core lists the records only through a graph it already has.
        let graphs = NodeGraph::new(ctx).projects().await?;
        let projects = match graphs.first() {
            Some(any) => any
                .projects()
                .await?
                .iter()
                .map(|record| {
                    (NamedProject { id: record.uuid, name: record.name.clone() }, any.graph_of_project(record))
                })
                .collect(),
            None => Vec::new(),
        };
        Ok(PersonHosting { paths, page, projects })
    }
}

impl Hosting for PersonHosting {
    fn paths(&self) -> &Paths {
        &self.paths
    }

    fn page(&self) -> String {
        self.page.clone()
    }

    fn projects(&self) -> Vec<(Uuid, String, Option<String>)> {
        let mut list: Vec<(Uuid, String, Option<String>)> =
            self.projects.iter().map(|(project, _)| (project.id, project.name.clone(), None)).collect();
        list.sort_by(|a, b| a.1.cmp(&b.1).then(a.0.cmp(&b.0)));
        list
    }

    fn open(&self, id: Uuid) -> Option<(NamedProject, ProjectGraph)> {
        self.projects.iter().find(|(project, _)| project.id == id).cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mcp::caller::{Caller, Person};
    use crate::mcp::{Endpoint, NoWake, Operations};
    use ankurah::policy::DEFAULT_CONTEXT;
    use ankurah_storage_sqlite::SqliteStorageEngine;
    use serde_json::{json, Map, Value};
    use std::sync::Arc;

    fn person(id: &str, email: &str, name: Option<&str>) -> Caller {
        Caller::Person(Person { id: id.into(), email: email.into(), name: name.map(str::to_string) })
    }

    fn args(v: Value) -> Map<String, Value> {
        v.as_object().cloned().expect("an object")
    }

    #[tokio::test]
    async fn a_person_acts_as_their_own_principal_made_once_and_another_person_as_theirs() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let node = fwd_core::durable::open(SqliteStorageEngine::open_in_memory().await?).await?;
        let ctx = node.context_async(DEFAULT_CONTEXT).await?;
        let graph = ProjectGraph::ensure(ctx.clone(), Uuid::new_v4(), "garden").await?;
        let paths = Paths { runtime_dir: dir.path().join("run"), data_dir: dir.path().join("data") };
        let hosting = PersonHosting::open(ctx, paths, "https://web.example.com/".into()).await?;
        let ops = Operations::new(Endpoint::Hosted, Arc::new(NoWake));
        let ada = person("ada-record", "Ada.L@example.com", Some("Ada"));
        let bo = person("bo-record", "bo@example.com", None);

        let before = ops.call(&hosting, &ada, "whoami", &args(json!({"project": "garden"}))).await.result.unwrap();
        assert_eq!(before["principal"], Value::Null, "whoami makes no one");
        assert_eq!(before["first_write_makes"]["handle"], "ada-l");
        let read = ops.call(&hosting, &ada, "task_list", &args(json!({"project": "garden"}))).await;
        assert!(read.result.is_ok(), "{:?}", read.result);
        assert!(person_principal(&graph, "ada-record").await?.is_none(), "a read of the graph alone makes no one");

        let made =
            ops.call(&hosting, &ada, "task_create", &args(json!({"project": "garden", "title": "Plant beans"}))).await;
        assert!(made.result.is_ok(), "{:?}", made.result);
        let ada_principal = person_principal(&graph, "ada-record").await?.expect("made by the first call");
        assert_eq!((ada_principal.handle()?, ada_principal.display_name()?), ("ada-l".to_string(), "Ada".to_string()));
        assert_eq!(ada_principal.member()?, Some(true), "a write makes the person belong");

        let listed = ops.call(&hosting, &ada, "task_list", &args(json!({"project": "garden", "mine": true}))).await;
        assert!(listed.result.is_ok(), "{:?}", listed.result);
        let again = person_principal(&graph, "ada-record").await?.expect("still one");
        assert_eq!(again.id(), ada_principal.id(), "a later call acts as the same principal");

        let by_bo = ops.call(&hosting, &bo, "task_create", &args(json!({"project": "garden", "title": "Water"}))).await;
        assert!(by_bo.result.is_ok(), "{:?}", by_bo.result);
        let bo_principal = person_principal(&graph, "bo-record").await?.expect("made for the second person");
        assert_ne!(bo_principal.id(), ada_principal.id());
        assert_eq!((bo_principal.handle()?, bo_principal.display_name()?), ("bo".to_string(), "bo".to_string()));
        let after = ops.call(&hosting, &ada, "whoami", &args(json!({"project": "garden"}))).await.result.unwrap();
        assert_eq!(after["principal"]["handle"], "ada-l");
        Ok(())
    }

    #[tokio::test]
    async fn a_person_with_no_principal_in_a_project_reads_it_and_still_has_none() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let node = fwd_core::durable::open(SqliteStorageEngine::open_in_memory().await?).await?;
        let ctx = node.context_async(DEFAULT_CONTEXT).await?;
        let graph = ProjectGraph::ensure(ctx.clone(), Uuid::new_v4(), "garden").await?;
        let paths = Paths { runtime_dir: dir.path().join("run"), data_dir: dir.path().join("data") };
        let hosting = PersonHosting::open(ctx, paths, "https://web.example.com/".into()).await?;
        let ops = Operations::new(Endpoint::Hosted, Arc::new(NoWake));
        let (ada, bo) = (person("ada-record", "ada@example.com", None), person("bo-record", "bo@example.com", None));
        let made =
            ops.call(&hosting, &bo, "task_create", &args(json!({"project": "garden", "title": "Plant beans"}))).await;
        assert!(made.result.is_ok(), "{:?}", made.result);

        let listed = ops.call(&hosting, &ada, "task_list", &args(json!({"project": "garden"}))).await.result.unwrap();
        assert_eq!(listed.as_array().map(Vec::len), Some(1), "the project's task: {listed}");
        assert!(listed.to_string().contains("Plant beans"));
        let mine = ops.call(&hosting, &ada, "task_list", &args(json!({"project": "garden", "mine": true}))).await;
        assert_eq!(mine.result.unwrap(), json!([]), "nothing is assigned to a person with no principal");
        for (tool, call) in [("inbox", json!({})), ("task_next", json!({})), ("prime", json!({}))] {
            let mut call = call;
            call["project"] = json!("garden");
            let read = ops.call(&hosting, &ada, tool, &args(call)).await;
            assert!(read.result.is_ok(), "{tool}: {:?}", read.result);
        }
        let inbox = ops.call(&hosting, &ada, "inbox", &args(json!({"project": "garden"}))).await;
        assert_eq!(inbox.result.unwrap(), json!([]), "nothing waits for a person with no principal");
        let claim = ops.call(&hosting, &ada, "task_next", &args(json!({"project": "garden", "claim": true}))).await;
        assert!(claim.result.unwrap_err().contains("claim a task with task_start"));
        assert!(person_principal(&graph, "ada-record").await?.is_none(), "no read made the person's principal");
        Ok(())
    }

    #[test]
    fn a_persons_handle_is_their_emails_local_part_in_the_handles_letters() {
        assert_eq!(person_handle("Ada.Lovelace@example.com"), "ada-lovelace");
        assert_eq!(person_handle("ada+fwd@example.com"), "ada-fwd");
        assert_eq!(person_handle("ÅSA@example.com"), "-sa");
        assert_eq!(person_handle("@example.com"), "person");
        assert_eq!(person_handle("no-at-sign"), "no-at-sign");
    }
}
