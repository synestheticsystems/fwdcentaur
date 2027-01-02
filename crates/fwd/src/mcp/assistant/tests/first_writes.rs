//! An assistant's first writes in a project where they arrive together, and where the first fails.

use super::{assistant, Hosted};
use crate::mcp::caller::Caller;
use crate::on_a_worker;
use ankurah_commons::records::TitleView;
use anyhow::{bail, Result};
use fwd_core::model::{PrincipalView, TaskView};
use fwd_core::ops;
use fwd_core::subject::bound_to;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::Arc;
use tokio::task::JoinSet;

/// How many assistants a test has make two first calls at once, each pair of which may or may not overlap.
const PAIRS: usize = 8;

/// The one principal that is bound to the assistant `caller`, which fails where there is none or another.
async fn only_principal_of(hosted: &Hosted, caller: &Caller) -> Result<PrincipalView> {
    let (all, subject) = (ops::principals(&hosted.garden).await?, caller.subject());
    match bound_to(&all, &subject)[..] {
        [one] => Ok(one.clone()),
        ref bound => bail!("{} principals are bound to {subject}", bound.len()),
    }
}

/// Eight calls of one assistant in tasks of their own, as a chat app that calls several tools together has a server
/// run them.
#[test]
fn an_assistants_first_writes_at_once_make_one_principal() -> Result<()> {
    on_a_worker(async {
        let hosted = Arc::new(Hosted::new().await?);
        let mut writes = JoinSet::new();
        for n in 0..8 {
            let (hosted, title) = (hosted.clone(), format!("Plant row {n}"));
            writes.spawn(async move {
                let made = hosted.answer(&assistant("ada-1"), "task_create", json!({"title": title})).await;
                (made["id"].as_str().expect("an id").to_string(), title)
            });
        }
        let answered: BTreeMap<String, String> = writes.join_all().await.into_iter().collect();
        assert_eq!(answered.len(), 8, "each made a task of its own: {answered:?}");

        let all = ops::principals(&hosted.garden).await?;
        let [as_adas] = all.as_slice() else { panic!("{} principals for one assistant", all.len()) };
        let mut stored = BTreeMap::new();
        for (task, title) in hosted.garden.all::<(TaskView, TitleView)>().await? {
            assert_eq!(task.created_by()?.id()?, as_adas.id());
            stored.insert(task.id().to_base64(), title.title()?);
        }
        assert_eq!(stored, answered);
        Ok(())
    })
}

/// An assistant names itself once, so the second of two names is refused, whichever comes first.
#[test]
fn of_two_names_an_assistant_first_gives_itself_at_once_one_is_taken_and_one_refused() -> Result<()> {
    on_a_worker(async {
        let hosted = Arc::new(Hosted::new().await?);
        let mut pairs = JoinSet::new();
        for n in 0..PAIRS {
            for name in [format!("gardener-{n}"), format!("digger-{n}")] {
                let hosted = hosted.clone();
                pairs.spawn(async move {
                    let args = json!({"handle": name, "role": "reviewer"});
                    (n, name, hosted.call(&assistant(&format!("ada-{n}")), "principal_add", args).await.result)
                });
            }
        }
        let mut named: BTreeMap<usize, Vec<String>> = BTreeMap::new();
        for (n, name, answer) in pairs.join_all().await {
            match answer {
                Ok(_) => named.entry(n).or_default().push(name),
                Err(why) => assert!(why.contains("a subject binds one principal"), "{name}: {why}"),
            }
        }
        for n in 0..PAIRS {
            let principal = only_principal_of(&hosted, &assistant(&format!("ada-{n}"))).await?;
            assert_eq!(named.get(&n), Some(&vec![principal.handle()?]), "the one that was answered");
        }
        Ok(())
    })
}

/// Where the other write comes first, its principal has the name it is given, and the one the assistant would give
/// itself is a second.
#[test]
fn an_assistant_that_names_itself_beside_its_first_write_is_one_principal_that_made_it() -> Result<()> {
    on_a_worker(async {
        let hosted = Arc::new(Hosted::new().await?);
        let mut pairs = JoinSet::new();
        for n in 0..PAIRS {
            let names_itself = json!({"handle": format!("gardener-{n}"), "role": "reviewer"});
            for (tool, args) in [("principal_add", names_itself), ("task_create", json!({"title": format!("Row {n}")}))]
            {
                let hosted = hosted.clone();
                pairs.spawn(
                    async move { (n, tool, hosted.call(&assistant(&format!("ada-{n}")), tool, args).await.result) },
                );
            }
        }
        let mut answers: BTreeMap<(usize, &str), Result<Value, String>> =
            pairs.join_all().await.into_iter().map(|(n, tool, answer)| ((n, tool), answer)).collect();
        for n in 0..PAIRS {
            let principal = only_principal_of(&hosted, &assistant(&format!("ada-{n}"))).await?;
            let handle = match answers.remove(&(n, "principal_add")).expect("answered") {
                Ok(_) => format!("gardener-{n}"),
                Err(why) => {
                    assert!(why.contains("a subject binds one principal"), "{why}");
                    format!("chatgpt-ada{n}")
                }
            };
            assert_eq!(principal.handle()?, handle);
            let wrote =
                answers.remove(&(n, "task_create")).expect("answered").expect("the ordinary write is let through");
            assert_eq!(hosted.maker_of_task(&wrote["id"]).await?, principal.id());
        }
        Ok(())
    })
}

/// The principal is made before the command runs, and is not taken back where the command then fails.
#[test]
fn a_first_write_that_fails_leaves_its_principal_by_which_the_next_is_made() -> Result<()> {
    on_a_worker(async {
        let hosted = Hosted::new().await?;
        let (adas, bos) = (assistant("ada-1"), assistant("bo-1"));
        let beans = hosted.answer(&bos, "task_create", json!({"title": "Plant beans"})).await;
        let not_started = json!({"id": beans["id"], "evidence": "they are in"});
        let refused = hosted.call(&adas, "task_submit", not_started).await.result.expect_err("nobody has started it");
        assert!(refused.contains("is not allowed from open"), "{refused}");
        let as_adas = hosted.principal_of(&adas).await?.expect("made for the write that failed");

        let water = hosted.answer(&adas, "task_create", json!({"title": "Water"})).await;
        assert_eq!(hosted.maker_of_task(&water["id"]).await?, as_adas.id());
        assert_eq!(ops::principals(&hosted.garden).await?.len(), 2, "one for each assistant");
        Ok(())
    })
}
