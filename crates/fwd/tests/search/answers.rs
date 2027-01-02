//! What a search answers, and how the command reads what it is asked.

use crate::hosted::Hosted;
use crate::{found, ines, ran, search, task, Ran};
use anyhow::Result;
use fwd_core::model::AgentRole;
use fwd_core::ops::{self, CreateTask};
use serde_json::{json, Value};
use std::process::{Command, Stdio};

#[tokio::test]
async fn the_text_and_the_json_hold_the_same_lines() -> Result<()> {
    let hosted = Hosted::new()?;
    let client = hosted.client(&hosted.alpha).await?;
    task(&client.graph, "Count the lanterns").await?;
    hosted.is_current().await?;
    let text = found(&hosted, &["lanterns"], "Count the lanterns").await?;
    let lines: Vec<&str> = text.lines().collect();
    assert!(
        lines.len() == 2 && lines[0].starts_with("1 of 1 in alpha, for ines in no scope, with nothing active for you;"),
        "{text}"
    );
    let Ran { code, printed, said } = ran(&hosted, "json", &["lanterns"])?;
    assert_eq!((code, said.as_str()), (Some(0), ""));
    assert_eq!(serde_json::from_str::<Value>(&printed)?, json!({ "lines": lines }));

    let nothing = ran(&hosted, "text", &["anchors"])?;
    assert_eq!(nothing.code, Some(0), "an answer with no line is an answer: {}", nothing.said);
    assert!(nothing.printed.starts_with("0 of 0 in alpha"), "{}", nothing.printed);
    drop(client);
    hosted.stop().await
}

#[tokio::test]
async fn the_command_takes_its_words_as_one_value_and_refuses_what_is_no_choice() -> Result<()> {
    let hosted = Hosted::new()?;
    let client = hosted.client(&hosted.alpha).await?;
    task(&client.graph, "Count the lanterns").await?;
    let of_a_hyphen = found(&hosted, &["-lanterns", "--kind", "task", "--limit", "1"], "Count the lanterns").await?;
    assert!(of_a_hyphen.starts_with("1 of 1 in alpha"), "{of_a_hyphen}");

    let without_a_word = ran(&hosted, "text", &["?!"])?;
    assert_eq!((without_a_word.code, without_a_word.printed.as_str()), (Some(1), ""));
    assert!(without_a_word.said.contains("holds no word"), "{}", without_a_word.said);

    for (args, says) in [
        // Words without quotes are several values, and the line that is shown then has the quotes.
        (vec!["count", "lanterns"], "Usage: fwd search '<words>'"),
        (vec!["lanterns", "--limit", "0"], "0 is not in 1.."),
        (vec!["lanterns", "--kind", "boat"], "[possible values: task, decision, question, comment, intention, scope]"),
    ] {
        let refused = ran(&hosted, "text", &args)?;
        assert_eq!((refused.code, refused.printed.as_str()), (Some(2), ""), "{args:?}");
        assert!(refused.said.contains(says), "{args:?}: {}", refused.said);
    }
    drop(client);
    hosted.stop().await
}

/// An agent that has not named itself, and a command that any agent of a session may have run, are refused a read of
/// their own inbox. A search is no such read, and makes nobody known.
#[tokio::test]
async fn a_caller_whom_nobody_knows_is_answered_and_stays_unknown() -> Result<()> {
    let hosted = Hosted::new()?;
    let client = hosted.client(&hosted.alpha).await?;
    let graph = &client.graph;
    task(graph, "Count the lanterns").await?;
    let lead = Some("claude-code:s1/main");
    ops::add_principal(graph, "quay-lead", Some(AgentRole::Lead), None, None, None, lead).await?;
    found(&hosted, &["lanterns"], "Count the lanterns").await?;
    let known = ops::principals(graph).await?.len();

    let stamped: &[(&str, &str)] = &[("FWD_CLAUDE_SESSION", "s1"), ("FWD_CLAUDE_AGENT", "a1")];
    let unstamped: &[(&str, &str)] = &[("CLAUDE_CODE_SESSION_ID", "s1")];
    for of_a_session in [stamped, unstamped] {
        let asked = Ran::of(search(&hosted, "text", &["lanterns"]).envs(of_a_session.iter().copied()).output()?)?;
        assert_eq!(asked.code, Some(0), "{}", asked.said);
        let named = "for an agent of your session that is not known by name,";
        assert!(asked.printed.contains(named) && asked.printed.contains("Count the lanterns"), "{}", asked.printed);
    }
    assert_eq!(ops::principals(graph).await?.len(), known);
    drop(client);
    hosted.stop().await
}

/// Every other command that nothing names acts as the person there.
#[tokio::test]
async fn a_command_in_a_session_leans_on_what_the_session_holds_and_never_on_what_the_person_does() -> Result<()> {
    let hosted = Hosted::new()?;
    let (client, beta) = (hosted.client(&hosted.alpha).await?, hosted.client(&hosted.beta).await?);
    let count = task(&client.graph, "Count the lanterns").await?;
    ops::start(&client.graph, ines(&client.graph).await?, count, None).await?;
    found(&hosted, &["lanterns"], "held by you").await?;

    let in_the_session = || -> Result<String> {
        let asked = Ran::of(search(&hosted, "text", &["lanterns"]).env("CLAUDE_CODE_SESSION_ID", "s1").output()?)?;
        assert_eq!(asked.code, Some(0), "{}", asked.said);
        assert!(asked.printed.contains(": Count the lanterns") && !asked.printed.contains("held"), "{}", asked.printed);
        Ok(asked.printed)
    };
    let printed = in_the_session()?;
    let an_agent = ", for an agent of your session that is not known by name, in no scope";
    let of_nothing = format!("{an_agent}, with nothing active in your session");
    assert!(printed.contains(&of_nothing), "no agent of the session is bound: {printed}");

    let lead = Some("claude-code:s1/main");
    let lead = ops::add_principal(&beta.graph, "quay-lead", Some(AgentRole::Lead), None, None, None, lead).await?;
    let hang = ops::create_task(&beta.graph, lead, CreateTask { title: "Hang the nets".into(), ..Default::default() });
    ops::start(&beta.graph, lead, hang.await?, None).await?;
    let printed = in_the_session()?;
    let of_a_task = format!("{an_agent}, with 1 task active in your session");
    assert!(printed.contains(&of_a_task), "one is bound in the other project: {printed}");
    drop((client, beta));
    hosted.stop().await
}

#[test]
fn the_capabilities_of_the_build_name_search() -> Result<()> {
    let printed = Command::new(env!("CARGO_BIN_EXE_fwd")).arg("capabilities").stdin(Stdio::null()).output()?.stdout;
    let features = &serde_json::from_slice::<Value>(&printed)?["features"];
    assert!(features.as_array().is_some_and(|all| all.contains(&json!("search"))), "{features}");
    Ok(())
}
