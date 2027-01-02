//! What an assistant is answered in a project it has written nothing in: of what is its own, that it holds
//! nothing there, and never a refusal; of what is the project's, all of it. No read makes it a principal.

use super::{assistant, Hosted, PAGE};
use crate::mcp::caller::Caller;
use crate::on_a_worker;
use anyhow::Result;
use fwd_core::model::TaskView;
use fwd_core::ops;
use serde_json::{json, Value};

/// The endpoint, where another person's assistant has written and the one that reads has not.
struct NothingYet {
    hosted: Hosted,
    reader: Caller,
    /// The other's, by whose tools the project's records are made.
    writer: Caller,
}

impl NothingYet {
    async fn new() -> Result<NothingYet> {
        let (hosted, reader, writer) = (Hosted::new().await?, assistant("ada-1"), assistant("bo-1"));
        hosted.answer(&writer, "task_create", json!({"title": "Plant beans"})).await;
        Ok(NothingYet { hosted, reader, writer })
    }

    /// What the reader's call answers, with no word beside it on a principal it lacks.
    async fn read(&self, tool: &str, args: Value) -> Result<Value> {
        let (answer, notes) = self.read_with_notes(tool, args).await?;
        assert_eq!(notes, [""; 0], "{tool}");
        Ok(answer)
    }

    /// What the reader's call answers and says beside its answer, which makes the reader no principal in any
    /// project.
    async fn read_with_notes(&self, tool: &str, args: Value) -> Result<(Value, Vec<String>)> {
        let read = self.hosted.call(&self.reader, tool, args.clone()).await;
        let answer = read.result.unwrap_or_else(|why| panic!("{tool} {args}: {why}"));
        assert!(self.hosted.principal_of(&self.reader).await?.is_none(), "{tool} {args} made the reader a principal");
        assert_eq!(ops::principals(&self.hosted.garden).await?.len(), 1, "{tool} {args} made someone");
        assert_eq!(ops::principals(&self.hosted.orchard).await?.len(), 0, "{tool} {args} made someone elsewhere");
        Ok((answer, read.notes))
    }
}

#[test]
fn context_says_that_an_assistant_that_has_written_nothing_holds_nothing() -> Result<()> {
    on_a_worker(async {
        let project = NothingYet::new().await?;
        assert_eq!(project.read("context", json!({})).await?, json!({"state": "empty", "page": PAGE}));
        Ok(())
    })
}

#[test]
fn its_inbox_is_empty() -> Result<()> {
    on_a_worker(async {
        let project = NothingYet::new().await?;
        for args in [json!({}), json!({"for": "me"}), json!({"unread": true})] {
            assert_eq!(project.read("inbox", args).await?, json!([]));
        }
        Ok(())
    })
}

/// It marks what it gives as read, so it is a write and is not marked as only reading.
#[test]
fn popping_its_inbox_first_makes_its_principal_and_gives_nothing() -> Result<()> {
    on_a_worker(async {
        let NothingYet { hosted, reader, .. } = NothingYet::new().await?;
        assert_eq!(hosted.answer(&reader, "inbox_pop", json!({})).await, json!([]));
        assert_eq!(hosted.principal_of(&reader).await?.expect("made").handle()?, "chatgpt-ada1");
        assert_eq!(ops::principals(&hosted.garden).await?.len(), 2, "one beside the writer's");
        Ok(())
    })
}

#[test]
fn its_own_tasks_are_none() -> Result<()> {
    on_a_worker(async {
        let project = NothingYet::new().await?;
        assert_eq!(project.read("task_list", json!({"mine": true})).await?, json!([]));
        assert_eq!(project.read("task_list", json!({})).await?[0]["title"], "Plant beans", "the project's are there");
        Ok(())
    })
}

#[test]
fn task_next_offers_it_what_nobody_holds() -> Result<()> {
    on_a_worker(async {
        let project = NothingYet::new().await?;
        let beans = project.read("task_list", json!({})).await?[0]["id"].clone();
        let to_its_writer = json!({"id": beans, "handle": "chatgpt-bo1"});
        project.hosted.answer(&project.writer, "task_assign", to_its_writer).await;
        project.hosted.answer(&project.writer, "task_create", json!({"title": "Water"})).await;
        let next = project.read("task_next", json!({})).await?;
        assert_eq!((&next["title"], &next["claimed"]), (&json!("Water"), &json!(false)), "{next}");
        let water: TaskView = project.hosted.garden.get(next["id"].as_str().expect("an id").parse()?).await?;
        assert!(water.assignee()?.is_none(), "it is offered, and assigned to nobody");
        Ok(())
    })
}

#[test]
fn its_memories_are_none() -> Result<()> {
    on_a_worker(async {
        let project = NothingYet::new().await?;
        let lesson = json!({"title": "Beans need sun", "why": "the shaded row died"});
        let id = project.hosted.answer(&project.writer, "memory_create", lesson).await["id"].clone();
        for args in [json!({}), json!({"session": true})] {
            assert_eq!(project.read("memory_list", args).await?, json!([]));
        }
        // The project's are there, each with the word that any reader has on a memory that is not its own.
        let (all, _) = project.read_with_notes("memory_list", json!({"all": true})).await?;
        assert_eq!((&all[0]["id"], &all[0]["attached_to_you"]), (&id, &json!(false)), "{all}");
        let (shown, _) = project.read_with_notes("memory_show", json!({"id": id})).await?;
        assert_eq!((&shown["id"], &shown["attached_to_you"]), (&id, &json!(false)), "{shown}");
        Ok(())
    })
}

#[test]
fn its_session_holds_nothing_of_any_age() -> Result<()> {
    on_a_worker(async {
        let project = NothingYet::new().await?;
        let none = json!({"stands": 0, "fades": 0, "forgotten": 0, "not_known": 0});
        let counts = ["question", "active_task", "waiting_task", "intention", "memory"];
        let counts: Value = counts.map(|kind| (kind.to_string(), none.clone())).into_iter().collect();
        let expected = json!({"session": "chatgpt:ada-1", "counts": counts, "things": []});
        assert_eq!(project.read("session_fading", json!({})).await?, expected);
        Ok(())
    })
}

#[test]
fn whoami_says_whom_its_first_write_makes() -> Result<()> {
    on_a_worker(async {
        let project = NothingYet::new().await?;
        let mut said = project.read("whoami", json!({})).await?;
        assert_eq!(said["project"].take()["name"], "garden");
        let expected = json!({
            "subject": "chatgpt:ada-1/ada-1",
            "session": "chatgpt:ada-1",
            "person": {"id": "ada-1", "email": "ada-1@example.com", "name": null},
            "principal": null,
            "project": null,
            "first_write_makes": {"handle": "chatgpt-ada1", "role": "implementer"},
        });
        assert_eq!(said, expected);

        let NothingYet { hosted, reader, .. } = project;
        let water = hosted.answer(&reader, "task_create", json!({"title": "Water"})).await;
        let made = hosted.principal_of(&reader).await?.expect("made by its first write");
        assert_eq!(hosted.maker_of_task(&water["id"]).await?, made.id());
        let role = ops::role_of(&made).map(|role| role.to_string());
        assert_eq!(json!({"handle": made.handle()?, "role": role}), expected["first_write_makes"]);
        Ok(())
    })
}

/// None of these is about its caller but `intention_list` with `active`, which is answered that none is held, and
/// what `graph` says of who reads it.
#[test]
fn it_reads_the_graph_the_intentions_and_what_the_build_can_do() -> Result<()> {
    on_a_worker(async {
        let project = NothingYet::new().await?;
        let intention = json!({"title": "Every row gets sun", "words": "All of it."});
        let made = project.hosted.answer(&project.writer, "intention_create", intention).await;
        let id = &made["record"]["id"];
        project.hosted.answer(&project.writer, "intention_assign", json!({"id": id})).await;

        assert_eq!(project.read("intention_list", json!({"active": true})).await?, json!([]));
        let shown = project.read("intention_show", json!({"id": id})).await?;
        assert_eq!((&shown["id"], &shown["words"]), (id, &json!("All of it.")));
        assert_eq!(project.read("intention_list", json!({})).await?, json!([shown]));
        assert_eq!(project.read("capabilities", json!({})).await?, crate::capabilities());
        let graph = project.read("graph", json!({})).await?;
        assert_eq!(graph.get("me"), Some(&Value::Null));
        assert!(graph.to_string().contains("Plant beans"), "{graph}");
        Ok(())
    })
}

/// It is one agent in all of its person's projects, so it is answered for each it has written in from any of them,
/// with nothing that another person's assistant holds there.
#[test]
fn what_it_holds_in_another_project_is_given_where_it_has_written_nothing() -> Result<()> {
    on_a_worker(async {
        let NothingYet { hosted, reader, writer } = NothingYet::new().await?;
        // The ids of a task that the caller started in `orchard` and of a memory it wrote down there.
        let holds = async |caller: &Caller, task: &str, memory: &str| {
            let there = async |tool: &str, args: Value| {
                let answer = hosted.call_in("orchard", caller, tool, args).await.result;
                answer.unwrap_or_else(|why| panic!("{tool}: {why}"))["id"].as_str().expect("an id").to_string()
            };
            let task = there("task_create", json!({"title": task})).await;
            there("task_start", json!({"id": task})).await;
            [task, there("memory_create", json!({"title": memory, "why": "a year was lost"})).await]
        };
        let [task, memory] = holds(&reader, "Prune the pears", "Pears fruit on old wood").await;
        let anothers = holds(&writer, "Graft the plums", "Plums bleed in spring").await;
        let here = async |tool: &str| {
            let answer = hosted.answer(&reader, tool, json!({})).await;
            for id in &anothers {
                assert!(!answer.to_string().contains(id), "{tool} gives {id}, another's: {answer}");
            }
            answer
        };

        let listed = here("memory_list").await;
        assert_eq!((&listed[0]["id"], &listed[0]["attached_to_you"]), (&json!(memory), &json!(true)), "{listed}");
        let context = here("context").await;
        assert_eq!(context["state"], "bound");
        let principals = context["principals"].as_array().expect("one for each project it wrote in");
        let [in_orchard] = principals.as_slice() else { panic!("not one: {context}") };
        assert_eq!(in_orchard["project"]["name"], "orchard");
        for shown in [&task, &memory] {
            assert!(context.to_string().contains(shown), "{shown}: {context}");
        }
        assert!(!context.to_string().contains("Plant beans"), "no ready task of this project is its own: {context}");

        let fading = here("session_fading").await;
        assert_eq!(fading["session"], "chatgpt:ada-1");
        let none = json!({"stands": 0, "fades": 0, "forgotten": 0, "not_known": 0});
        let one = json!({"stands": 1, "fades": 0, "forgotten": 0, "not_known": 0});
        let counts = json!({
            "question": none, "active_task": one, "waiting_task": none, "intention": none, "memory": one,
        });
        assert_eq!(fading["counts"], counts);
        let things = fading["things"].as_array().expect("a list");
        assert_eq!(things.iter().map(|thing| &thing["id"]).collect::<Vec<_>>(), [&json!(task), &json!(memory)]);
        assert!(hosted.principal_of(&reader).await?.is_none(), "no read made it a principal here");
        Ok(())
    })
}
