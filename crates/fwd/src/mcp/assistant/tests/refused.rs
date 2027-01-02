//! What a hosted endpoint refuses an assistant that its tools do not offer it, and that the refusal writes nothing.

use super::records::differing;
use super::{assistant, Hosted};
use crate::on_a_worker;
use anyhow::Result;
use fwd_core::model::AgentRole;
use fwd_core::ops;
use serde_json::json;

#[test]
fn it_claims_no_task_with_task_next() -> Result<()> {
    on_a_worker(async {
        let hosted = Hosted::new().await?;
        let adas = assistant("ada-1");
        hosted.answer(&assistant("bo-1"), "task_create", json!({"title": "Plant beans"})).await;
        let before = hosted.records().await?;
        let claim = hosted.call(&adas, "task_next", json!({"claim": true})).await;
        let refused = "`task_next` takes no `claim` here, where it only reads; claim a task with task_start";
        assert_eq!(claim.result, Err(refused.to_string()));
        assert_eq!(differing(&before, &hosted.records().await?), [""; 0], "it changed nothing");
        Ok(())
    })
}

/// Whether or not an agent is bound to the session it names: the refusal says nothing of that.
#[test]
fn it_names_no_session() -> Result<()> {
    on_a_worker(async {
        let hosted = Hosted::new().await?;
        let (adas, bos) = (assistant("ada-1"), assistant("bo-1"));
        hosted.answer(&bos, "task_create", json!({"title": "Plant beans"})).await;
        let reviewer = Some(AgentRole::Reviewer);
        ops::add_principal(&hosted.garden, "rev-zed", reviewer, None, None, None, Some("zed9:s1/main")).await?;
        let before = hosted.records().await?;
        for (tool, reads) in [("context", "what you hold yourself"), ("session_fading", "your own session")] {
            for caller in [&adas, &bos] {
                for session in ["s1", "zed9:s1", "s2"] {
                    let named = hosted.call(caller, tool, json!({"session": session})).await;
                    let refused = format!("`{tool}` takes no `session` here, where it reads {reads}");
                    assert_eq!(named.result, Err(refused), "{session}");
                }
            }
        }
        assert_eq!(differing(&before, &hosted.records().await?), [""; 0], "they changed nothing");
        Ok(())
    })
}

/// An empty answer would say that there is nothing.
#[test]
fn a_host_that_keeps_no_search_index_refuses_a_search() -> Result<()> {
    on_a_worker(async {
        let hosted = Hosted::new().await?;
        let adas = assistant("ada-1");
        hosted.answer(&adas, "task_create", json!({"title": "Plant beans"})).await;
        let refused = hosted.call(&adas, "search", json!({"query": "beans"})).await;
        let why = "this host keeps no search index, so nothing can be searched here";
        assert_eq!((refused.result, refused.made), (Err(why.to_owned()), None));
        Ok(())
    })
}
