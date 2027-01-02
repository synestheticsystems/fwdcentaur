//! The principal an assistant acts as: an agent's, made once by its first write.

use super::{assistant, Hosted};
use crate::mcp::free_handle;
use crate::on_a_worker;
use anyhow::Result;
use fwd_core::model::{AgentRole, Principal, PrincipalKind, TaskView};
use fwd_core::{ops, signed_in};
use serde_json::json;
use std::sync::Arc;
use tokio::task::JoinSet;

#[test]
fn an_assistant_acts_as_an_agent_of_its_own_made_once_and_another_persons_as_theirs() -> Result<()> {
    on_a_worker(async {
        let hosted = Hosted::new().await?;
        let (adas, bos) = (assistant("ada-1"), assistant("bo-1"));

        let beans = hosted.answer(&adas, "task_create", json!({"title": "Plant beans"})).await;
        let as_adas = hosted.principal_of(&adas).await?.expect("made by the first write");
        assert_eq!(
            (as_adas.handle()?, ops::role_of(&as_adas)),
            ("chatgpt-ada1".to_string(), Some(AgentRole::Implementer))
        );
        assert_eq!(as_adas.member()?, Some(true), "a write makes it belong");

        hosted.answer(&adas, "task_start", json!({"id": beans["id"]})).await;
        let held = hosted.answer(&adas, "task_list", json!({"mine": true})).await;
        assert_eq!(held[0]["id"], beans["id"], "the task it started is its own: {held}");
        assert_eq!(hosted.answer(&adas, "whoami", json!({})).await["principal"]["handle"], "chatgpt-ada1");

        hosted.answer(&bos, "task_create", json!({"title": "Water"})).await;
        let as_bos = hosted.principal_of(&bos).await?.expect("made for the second person's");
        assert_eq!(as_bos.handle()?, "chatgpt-bo1");
        assert_eq!(hosted.answer(&bos, "task_list", json!({"mine": true})).await, json!([]), "none is its own");

        let all = ops::principals(&hosted.garden).await?;
        assert_eq!(all.len(), 2, "each made once");
        assert!(all.iter().all(|p| p.kind().is_ok_and(|kind| kind == PrincipalKind::Agent)), "and no person");
        Ok(())
    })
}

/// First writes of one assistant at once, as a chat app that calls several tools together makes them, each on a
/// worker of its own as a server runs them.
#[test]
fn an_assistants_first_writes_at_once_make_one_principal() -> Result<()> {
    on_a_worker(async {
        let hosted = Arc::new(Hosted::new().await?);
        let mut writes = JoinSet::new();
        for n in 0..8 {
            let hosted = hosted.clone();
            let args = json!({"title": format!("Plant row {n}")});
            writes.spawn(async move { hosted.answer(&assistant("ada-1"), "task_create", args).await });
        }
        assert_eq!(writes.join_all().await.len(), 8);
        assert_eq!(ops::principals(&hosted.garden).await?.len(), 1);
        Ok(())
    })
}

#[test]
fn an_assistant_that_names_itself_first_is_made_as_it_says() -> Result<()> {
    on_a_worker(async {
        let hosted = Hosted::new().await?;
        let adas = assistant("ada-1");
        hosted.answer(&adas, "principal_add", json!({"handle": "gardener", "role": "reviewer"})).await;
        let named = hosted.principal_of(&adas).await?.expect("bound to the principal it named");
        assert_eq!((named.handle()?, ops::role_of(&named)), ("gardener".to_string(), Some(AgentRole::Reviewer)));

        hosted.answer(&adas, "task_create", json!({"title": "Plant beans"})).await;
        let all = ops::principals(&hosted.garden).await?;
        assert_eq!(all.iter().map(|p| p.id()).collect::<Vec<_>>(), [named.id()], "a later write acts as it");
        Ok(())
    })
}

/// The person has a principal of their own, which the page acts as: what the assistant writes is not theirs.
#[test]
fn the_persons_own_principal_is_never_the_assistants() -> Result<()> {
    on_a_worker(async {
        let hosted = Hosted::new().await?;
        let adas = assistant("ada-1");
        let ada = signed_in::ensure_principal(&hosted.garden, "ada-1", "ada", "Ada").await?;

        let beans = hosted.answer(&adas, "task_create", json!({"title": "Plant beans"})).await;
        let as_adas = hosted.principal_of(&adas).await?.expect("made beside the person's").id();
        assert_ne!(as_adas, ada.id());
        let beans: TaskView = hosted.garden.get(beans["id"].as_str().expect("an id").parse()?).await?;
        assert_eq!(beans.created_by()?.id()?, as_adas);
        Ok(())
    })
}

/// Nothing forbids two principals one name, and a lookup of it is refused since it names neither.
#[test]
fn a_name_that_two_principals_share_is_taken_and_the_next_is_given() -> Result<()> {
    on_a_worker(async {
        let hosted = Hosted::new().await?;
        let adas = assistant("ada-0123456789ab");
        let shared = Principal {
            project: hosted.garden.project(),
            kind: PrincipalKind::Agent,
            handle: "chatgpt-456789ab".into(),
            display_name: "chatgpt-456789ab".into(),
            auth_subject: None,
            agent_role: Some(AgentRole::Reviewer),
            active: true,
            member: Some(true),
            subject: None,
            succeeded_by: None,
            serves: None,
            last_active: None,
        };
        let trx = hosted.garden.begin();
        trx.create(&shared).await?;
        trx.create(&shared).await?;
        trx.commit().await?;

        let foretold = hosted.answer(&adas, "whoami", json!({})).await["first_write_makes"]["handle"].clone();
        assert_eq!(foretold, "chatgpt-0123456789ab");
        hosted.answer(&adas, "task_create", json!({"title": "Plant beans"})).await;
        let as_adas = hosted.principal_of(&adas).await?.expect("made under the next name");
        assert_eq!(as_adas.handle()?, "chatgpt-0123456789ab");
        Ok(())
    })
}

#[test]
fn a_name_that_cannot_be_looked_up_is_not_given() -> Result<()> {
    on_a_worker(async {
        let hosted = Hosted::new().await?;
        let adas = assistant("ada-1");
        hosted.answer(&assistant("bo-1"), "task_create", json!({"title": "Water"})).await;
        let moved = r#"ALTER TABLE "principal" RENAME TO "principal of before""#;
        hosted.store.get().await?.with_connection(move |store| Ok(store.execute_batch(moved)?)).await?;
        let lookup = ops::principals(&hosted.garden).await.expect_err("nothing can be read").to_string();
        let refused = free_handle(&hosted.garden, &adas).await.expect_err("no name is known to be free");
        assert_eq!(refused.to_string(), lookup, "in the words of what failed");
        Ok(())
    })
}
