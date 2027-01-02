//! A person signed in to a hosted endpoint: what a call of theirs works in, read through the
//! person's own context on the hosted node, so that the node's policy, not the endpoint, decides
//! which records the person reaches. Their principal in each project is `fwd_core::signed_in`'s.

use super::{Hosting, KeptSearchIndex};
use ankurah::Context;
use anyhow::Result;
use fwd_core::project::{NamedProject, Paths};
use fwd_core::project_graph::{NodeGraph, ProjectGraph};
use uuid::Uuid;

/// The projects one call of a signed-in person works in: those the person's context reads on the
/// hosted node, which its policy keeps to the projects the person owns, each by its graph over that
/// context. A hosted endpoint's [`Admission`](super::Admission) makes one for each call, from the
/// token that call carries, so that nothing one call reads through is reachable from another's.
pub struct PersonHosting {
    paths: Paths,
    page: String,
    projects: Vec<(NamedProject, ProjectGraph)>,
}

impl PersonHosting {
    /// The projects that `ctx` reads, a context on the hosted node that acts as the person alone;
    /// `paths` are the server's own folders, whose runtime folder holds the node's move lock
    /// (`task_move::MoveLock`), and `page` is the address of the web app where the person sees their
    /// projects.
    pub async fn open(ctx: Context, paths: Paths, page: String) -> Result<PersonHosting> {
        // Every project's record is read once to make a graph and once more for its UUID and name,
        // since fwd-core lists the records only through a graph it already has.
        let projects = match NodeGraph::new(ctx).projects().await?.first() {
            Some(any) => any
                .projects()
                .await?
                .into_iter()
                .map(|record| {
                    let graph = any.graph_of_project(&record);
                    (NamedProject { id: record.uuid, name: record.name }, graph)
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

    /// A search index holds the records of every project of its node, and what a person may reach is the policy's to
    /// decide, which no search asks. So none is kept here.
    fn search_index(&self) -> Option<KeptSearchIndex> {
        None
    }
}

#[cfg(test)]
#[path = "../../tests/common/read_only_tools.rs"]
mod read_only_tools;
#[cfg(test)]
#[path = "../../tests/common/records.rs"]
mod records;

#[cfg(test)]
mod tests {
    use super::read_only_tools::{CallersOwn, MarkedToolArguments};
    use super::records::{differing, records, Records};
    use super::*;
    use crate::mcp::caller::{Caller, Person};
    use crate::mcp::{Endpoint, NoWake, Operations, Outcome};
    use crate::on_a_worker;
    use ankurah::policy::DEFAULT_CONTEXT;
    use ankurah_storage_sqlite::{SqliteConnectionManager, SqliteStorageEngine};
    use fwd_core::model::AgentRole;
    use fwd_core::{ops, routing, signed_in};
    use serde_json::{json, Map, Value};
    use std::sync::Arc;

    const PAGE: &str = "https://web.example.com/";

    /// A hosted endpoint over a node with one project, `garden`, whose store lets everyone read and
    /// write it: which principal a call acts as is tested here, and not what a policy lets through.
    struct Garden {
        _folder: tempfile::TempDir,
        store: bb8::Pool<SqliteConnectionManager>,
        graph: ProjectGraph,
        hosting: PersonHosting,
        operations: Operations,
    }

    impl Garden {
        async fn new() -> Result<Garden> {
            let folder = tempfile::tempdir()?;
            let engine = SqliteStorageEngine::open_in_memory().await?;
            let store = engine.pool().clone();
            let node = fwd_core::durable::open(engine).await?;
            let ctx = node.context_async(DEFAULT_CONTEXT).await?;
            let graph = ProjectGraph::ensure(ctx.clone(), Uuid::new_v4(), "garden").await?;
            let paths = Paths { runtime_dir: folder.path().join("run"), data_dir: folder.path().join("data") };
            let hosting = PersonHosting::open(ctx, paths, PAGE.into()).await?;
            let operations = Operations::new(Endpoint::Hosted, Arc::new(NoWake));
            Ok(Garden { _folder: folder, store, graph, hosting, operations })
        }

        async fn call(&self, caller: &Caller, tool: &str, mut args: Value) -> Outcome {
            args["project"] = json!("garden");
            self.operations.call(&self.hosting, caller, tool, args.as_object().expect("an object")).await
        }

        /// What the call answered, for one that is to succeed.
        async fn answer(&self, caller: &Caller, tool: &str, args: Value) -> Value {
            self.call(caller, tool, args).await.result.unwrap_or_else(|why| panic!("{tool}: {why}"))
        }

        async fn records(&self) -> Result<Records> {
            Ok(self.store.get().await?.with_connection(|store| Ok(records(store)?)).await?)
        }
    }

    fn person(id: &str, email: &str, name: Option<&str>) -> Caller {
        Caller::Person(Person { id: id.into(), email: email.into(), name: name.map(str::to_string) })
    }

    #[tokio::test]
    async fn a_person_acts_as_their_own_principal_made_once_and_another_person_as_theirs() -> Result<()> {
        let garden = Garden::new().await?;
        let ada = person("ada-record", "Ada.L@example.com", Some("Ada"));
        let bo = person("bo-record", "bo@example.com", None);

        let before = garden.answer(&ada, "whoami", json!({})).await;
        assert_eq!(before["principal"], Value::Null, "whoami makes no one");
        assert_eq!(before["first_write_makes"], json!({"handle": "ada-l", "display_name": "Ada"}));

        let beans = garden.answer(&ada, "task_create", json!({"title": "Plant beans"})).await;
        let as_ada = signed_in::principal(&garden.graph, "ada-record").await?.expect("made by the first write");
        assert_eq!((as_ada.handle()?, as_ada.display_name()?), ("ada-l".to_string(), "Ada".to_string()));
        assert_eq!(as_ada.member()?, Some(true), "a write makes the person belong");

        garden.answer(&ada, "task_start", json!({"id": beans["id"]})).await;
        let again = signed_in::principal(&garden.graph, "ada-record").await?.expect("still one");
        assert_eq!(again.id(), as_ada.id(), "a later call acts as the same principal");
        let hers = garden.answer(&ada, "task_list", json!({"mine": true})).await;
        assert_eq!(hers[0]["id"], beans["id"], "the task she started is hers: {hers}");

        garden.answer(&bo, "task_create", json!({"title": "Water"})).await;
        let as_bo = signed_in::principal(&garden.graph, "bo-record").await?.expect("made for the second person");
        assert_ne!(as_bo.id(), as_ada.id());
        assert_eq!((as_bo.handle()?, as_bo.display_name()?), ("bo".to_string(), "bo".to_string()));
        assert_eq!(garden.answer(&bo, "task_list", json!({"mine": true})).await, json!([]), "none is his");
        assert_eq!(garden.answer(&ada, "whoami", json!({})).await["principal"]["handle"], "ada-l");
        assert_eq!(ops::principals(&garden.graph).await?.len(), 2);
        Ok(())
    }

    /// Two first writes of one person at once, as a chat app that calls two tools together makes them.
    #[tokio::test]
    async fn a_persons_first_writes_at_once_make_one_principal() -> Result<()> {
        let garden = Garden::new().await?;
        let ada = person("ada-record", "ada@example.com", None);
        tokio::join!(
            garden.answer(&ada, "task_create", json!({"title": "Plant beans"})),
            garden.answer(&ada, "task_create", json!({"title": "Water"})),
        );
        assert_eq!(ops::principals(&garden.graph).await?.len(), 1);
        Ok(())
    }

    /// Each read answers a person who has written nothing here: what is the project's, whole; of what
    /// would be theirs, nothing, with no word on a principal they lack; and it makes them none.
    #[tokio::test]
    async fn a_person_with_no_principal_reads_and_still_has_none() -> Result<()> {
        let garden = Garden::new().await?;
        let (ada, bo) = (person("ada-record", "ada@example.com", None), person("bo-record", "bo@example.com", None));
        let beans = garden.answer(&bo, "task_create", json!({"title": "Plant beans"})).await;
        garden.answer(&bo, "comment", json!({"first": beans["id"], "text": "In rows"})).await;

        for (tool, args, expected) in [
            ("context", json!({}), json!({"state": "empty", "page": PAGE})),
            ("inbox", json!({}), json!([])),
            ("inbox", json!({"for": "me"}), json!([])),
            ("task_list", json!({"mine": true}), json!([])),
            ("intention_list", json!({"active": true}), json!([])),
        ] {
            let read = garden.call(&ada, tool, args).await;
            assert_eq!(read.result, Ok(expected), "{tool}");
            assert_eq!(read.notes, Vec::<String>::new(), "{tool}");
        }
        for (tool, shows) in [("task_next", "Plant beans"), ("graph", "Plant beans"), ("message_list", "In rows")] {
            let read = garden.call(&ada, tool, json!({})).await;
            let answer = read.result.unwrap_or_else(|why| panic!("{tool}: {why}"));
            assert!(answer.to_string().contains(shows), "{tool} shows what is the project's: {answer}");
            assert_eq!(read.notes, Vec::<String>::new(), "{tool}");
        }
        assert_eq!(garden.answer(&ada, "graph", json!({})).await["me"], Value::Null);
        assert!(signed_in::principal(&garden.graph, "ada-record").await?.is_none(), "no read made one");
        assert_eq!(ops::principals(&garden.graph).await?.len(), 1);
        Ok(())
    }

    /// The three tools of the intentions and the build that are marked as only reading answer a person who has
    /// a principal and one who has none, and make neither of them one.
    #[test]
    fn a_person_reads_the_intentions_and_what_the_build_can_do_and_is_made_no_one() -> Result<()> {
        on_a_worker(async {
            let garden = Garden::new().await?;
            let ada = person("ada-record", "ada@example.com", None);
            let bo = person("bo-record", "bo@example.com", None);
            let args = json!({"title": "Readers keep their place", "words": "Never lost."});
            let id = garden.answer(&bo, "intention_create", args).await["record"]["id"].clone();
            garden.answer(&bo, "intention_assign", json!({"id": id})).await;
            for (caller, active) in [(&ada, 0), (&bo, 1)] {
                let shown = garden.answer(caller, "intention_show", json!({"id": id})).await;
                assert_eq!((&shown["id"], &shown["words"]), (&id, &json!("Never lost.")));
                assert_eq!(garden.answer(caller, "intention_list", json!({})).await, json!([shown]));
                let held = garden.answer(caller, "intention_list", json!({"active": true})).await;
                assert_eq!(held, json!(vec![shown; active]));
                assert_eq!(garden.answer(caller, "capabilities", json!({})).await, crate::capabilities());
            }
            assert!(signed_in::principal(&garden.graph, "ada-record").await?.is_none(), "no read made her one");
            assert_eq!(ops::principals(&garden.graph).await?.len(), 1, "nor him a second");
            Ok(())
        })
    }

    /// Why a tool marked read-only answers a person nothing, by whether they have a principal, where it does so:
    /// a memory is attached to an agent, and an agent alone has a session.
    fn refused(tool: &str, arguments: &Map<String, Value>, has_principal: bool) -> Option<&'static str> {
        match (tool, has_principal) {
            ("session_fading", true) => Some("no session is known"),
            ("memory_list", true) if arguments.contains_key("session") => Some("no session is known"),
            ("session_fading", false) => Some("Entity not found"),
            ("memory_list" | "memory_show", false) => Some("is no principal of a project the node holds"),
            _ => None,
        }
    }

    /// Each tool the hosted endpoint marks read-only is called by a person who has a principal, with something of
    /// their own for the tool to find, whose stamp or whose notification would show, and by one who has none,
    /// whose principal would: whether it answers or refuses them, no record of the store is changed, and none is made but a definition of the
    /// database's own, an active hour no more than any other, since a person's call is of no agent's session.
    #[test]
    fn a_tool_marked_read_only_writes_nothing_for_a_person() -> Result<()> {
        on_a_worker(async {
            let garden = Garden::new().await?;
            let ada = person("ada-record", "ada@example.com", None);
            let bo = person("bo-record", "bo@example.com", None);
            let graph = &garden.graph;
            let lead = ops::add_principal(graph, "gardener", Some(AgentRole::Lead), None, None, None, None).await?;
            let called_with = MarkedToolArguments::made(graph, "garden", lead).await?;
            garden.answer(&bo, "task_create", json!({"title": "Plant beans"})).await;
            let as_bo = signed_in::principal(graph, "bo-record").await?.expect("made by the first write").id();
            let his = CallersOwn::made(graph, as_bo, lead).await?;
            // A daemon's routing tells him of these, and no daemon runs here.
            let asked = routing::plan_for_message(graph, &graph.get(his.asked_of_it).await?).await?;
            let assigned = routing::plan_for_assignee(graph, &graph.get(his.task).await?, None, Some(lead)).await?;
            routing::apply(graph, &[asked, assigned].concat()).await?;
            assert_eq!(ops::inbox(graph, as_bo, true).await?.len(), 2);

            let mut before = garden.records().await?;
            let ids = called_with.ids();
            assert!(ids.iter().all(|id| before.contains_key(*id)), "the store is not read: {} records", before.len());
            let calls = called_with.calls(&garden.operations.tools());
            for (caller, own) in [(&bo, Some(&his)), (&ada, None)] {
                for call in &calls {
                    let (tool, arguments) = (&call.tool, call.arguments(own));
                    let answer = garden.operations.call(&garden.hosting, caller, tool, &arguments).await.result;
                    match (refused(tool, &arguments, own.is_some()), answer) {
                        (None, Ok(answer)) => call.assert_found(&answer, own),
                        (Some(why), Err(refusal)) => assert!(refusal.contains(why), "{tool}: {refusal}"),
                        (_, answer) => panic!("{tool} {} answered {answer:?}", json!(arguments)),
                    }
                    let after = garden.records().await?;
                    let wrote = differing(&before, &after);
                    let what = format!("{tool} {}, marked read-only, wrote these records", json!(arguments));
                    assert_eq!(wrote, [""; 0], "{what}");
                    before = after;
                }
            }
            Ok(())
        })
    }

    /// An inbox asked for by a principal's name is that principal's, for a person who has none too.
    #[tokio::test]
    async fn a_person_with_no_principal_reads_the_inbox_they_name() -> Result<()> {
        let garden = Garden::new().await?;
        let (ada, bo) = (person("ada-record", "ada@example.com", None), person("bo-record", "bo@example.com", None));
        garden.answer(&bo, "principal_add", json!({"handle": "gardener", "role": "lead"})).await;
        let named = garden.call(&ada, "inbox", json!({"for": "gardener"})).await;
        assert_eq!(named.result, Ok(json!([])));
        assert!(named.notes.iter().any(|note| note.contains("triage")), "what a lead is told: {:?}", named.notes);
        let nobody = garden.call(&ada, "inbox", json!({"for": "nobody"})).await;
        assert!(nobody.result.is_err_and(|why| why.contains("nobody")));
        assert!(signed_in::principal(&garden.graph, "ada-record").await?.is_none());
        Ok(())
    }

    /// An empty answer would say that there is nothing.
    #[tokio::test]
    async fn a_host_that_keeps_no_search_index_refuses_a_search() -> Result<()> {
        let garden = Garden::new().await?;
        let ada = person("ada-record", "ada@example.com", None);
        garden.answer(&ada, "task_create", json!({"title": "Plant beans"})).await;
        let refused = garden.call(&ada, "search", json!({"query": "beans"})).await;
        let why = "this host keeps no search index, so nothing can be searched here";
        assert_eq!((refused.result, refused.made), (Err(why.to_owned()), None));
        Ok(())
    }

    /// Whether or not an agent is bound to the session it names: the refusal says nothing of that.
    #[tokio::test]
    async fn a_person_names_no_session_to_context() -> Result<()> {
        let garden = Garden::new().await?;
        let (ada, bo) = (person("ada-record", "ada@example.com", None), person("bo-record", "bo@example.com", None));
        garden.answer(&bo, "task_create", json!({"title": "Plant beans"})).await;
        let reviewer = Some(AgentRole::Reviewer);
        ops::add_principal(&garden.graph, "rev-zed", reviewer, None, None, None, Some("zed9:s1/main")).await?;
        for caller in [&ada, &bo] {
            for session in ["s1", "zed9:s1", "s2"] {
                let named = garden.call(caller, "context", json!({"session": session})).await;
                let refused = "`context` takes no `session` here, where it reads what you hold yourself";
                assert_eq!(named.result, Err(refused.to_string()), "{session}");
            }
        }
        assert!(signed_in::principal(&garden.graph, "ada-record").await?.is_none(), "what was refused made no one");
        Ok(())
    }

    /// The reads of memories and of a session's ages go by whom the caller's principal is, so they fail for a
    /// person who has none, and make them none; and the ages of a session the person names are refused.
    #[test]
    fn a_person_with_no_principal_is_answered_no_memories_and_no_ages_and_is_made_no_one() -> Result<()> {
        on_a_worker(async {
            let garden = Garden::new().await?;
            let ada = person("ada-record", "ada@example.com", None);
            let reviewer = Some(AgentRole::Reviewer);
            ops::add_principal(&garden.graph, "rev-zed", reviewer, None, None, None, Some("zed9:s1/main")).await?;
            let no_principal = "is no principal of a project the node holds";
            for (tool, args, why) in [
                ("memory_list", json!({}), no_principal),
                ("memory_list", json!({"all": true}), no_principal),
                ("session_fading", json!({}), "Entity not found"),
                ("session_fading", json!({"session": "zed9:s1"}), "takes no `session` here"),
            ] {
                let failed = garden.call(&ada, tool, args.clone()).await.result.expect_err("no answer");
                assert!(failed.contains(why), "{tool} {args}: {failed}");
            }
            assert!(signed_in::principal(&garden.graph, "ada-record").await?.is_none(), "what failed made her one");
            Ok(())
        })
    }

    #[tokio::test]
    async fn a_person_claims_no_task_with_task_next() -> Result<()> {
        let garden = Garden::new().await?;
        let ada = person("ada-record", "ada@example.com", None);
        let claim = garden.call(&ada, "task_next", json!({"claim": true})).await;
        assert!(claim.result.is_err_and(|why| why.contains("claim a task with task_start")));
        assert!(signed_in::principal(&garden.graph, "ada-record").await?.is_none(), "what was refused made no one");
        Ok(())
    }
}
