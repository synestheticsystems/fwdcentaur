//! What an assistant has because it is an agent: memories from one call to the next, and active hours of its
//! session.

use super::clock::early_in_an_hour;
use super::{assistant, Hosted};
use crate::on_a_worker;
use anyhow::Result;
use serde_json::json;

#[test]
fn a_memory_it_keeps_is_listed_in_its_next_call() -> Result<()> {
    on_a_worker(async {
        let hosted = Hosted::new().await?;
        let (adas, bos) = (assistant("ada-1"), assistant("bo-1"));
        let lesson = json!({"title": "Beans need sun", "why": "the shaded row died"});
        let kept = hosted.answer(&adas, "memory_create", lesson).await;
        let listed = hosted.answer(&adas, "memory_list", json!({})).await;
        assert_eq!((&listed[0]["id"], &listed[0]["attached_to_you"]), (&kept["id"], &json!(true)), "{listed}");
        let aged = hosted.answer(&adas, "session_fading", json!({})).await;
        assert_eq!((&aged["session"], &aged["counts"]["memory"]["stands"]), (&json!("chatgpt:ada-1"), &json!(1)));
        assert_eq!(hosted.answer(&bos, "memory_list", json!({})).await, json!([]), "another person's has none of it");
        Ok(())
    })
}

/// A read opens it too, and before the assistant has a principal; what the endpoint answers of itself is no
/// command and opens none.
#[test]
fn its_first_call_of_an_hour_opens_it_for_its_session() -> Result<()> {
    early_in_an_hour();
    on_a_worker(async {
        let hosted = Hosted::new().await?;
        let adas = assistant("ada-1");
        hosted.answer(&adas, "whoami", json!({})).await;
        assert_eq!(hosted.sessions_at_work().await?, [""; 0]);
        hosted.answer(&adas, "context", json!({})).await;
        assert!(hosted.principal_of(&adas).await?.is_none());
        assert_eq!(hosted.sessions_at_work().await?, ["chatgpt:ada-1"]);
        hosted.answer(&adas, "task_create", json!({"title": "Plant beans"})).await;
        assert_eq!(hosted.sessions_at_work().await?, ["chatgpt:ada-1"], "once for the hour");
        Ok(())
    })
}

/// An inbox asked for by a principal's name is that principal's, for a caller that has none too.
#[test]
fn it_reads_the_inbox_it_names() -> Result<()> {
    on_a_worker(async {
        let hosted = Hosted::new().await?;
        let (adas, bos) = (assistant("ada-1"), assistant("bo-1"));
        hosted.answer(&bos, "principal_add", json!({"handle": "gardener", "role": "lead"})).await;
        let named = hosted.call(&adas, "inbox", json!({"for": "gardener"})).await;
        assert_eq!(named.result, Ok(json!([])));
        assert!(named.notes.iter().any(|note| note.contains("triage")), "what a lead is told: {:?}", named.notes);
        let nobody = hosted.call(&adas, "inbox", json!({"for": "nobody"})).await;
        assert!(nobody.result.is_err_and(|why| why.contains("nobody")));
        assert!(hosted.principal_of(&adas).await?.is_none());
        Ok(())
    })
}
