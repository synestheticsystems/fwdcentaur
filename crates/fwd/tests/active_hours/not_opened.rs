use super::*;
use fwd_core::model::{AgentRole, MessagePriority, PrincipalView};
use fwd_core::ops::{self, MessageContext};
use rusqlite::Connection;
use serde_json::Value;

/// What no agent of a session runs as its own command opens no hour: a person's command, one of an agent
/// that no session is known of, one that carries no agent's stamp, whether or not it runs in a session of
/// Claude Code and also where `--as` names an agent of a session, and a reading that follows a session or
/// names it, whether it is the session of the agent that runs it or another. Nor does an agent's watch, which
/// waits, nor a press in a pane, which is the person's whatever its shell carries.
#[tokio::test]
async fn a_person_and_an_agent_of_no_session_open_no_hour() -> Result<()> {
    let project = Checkout::new("hours")?;
    let client = project.client().await?;
    let role = Some(AgentRole::Implementer);
    let bound = bound_to("s1", "main");
    ops::add_principal(&client.graph, "impl-sam", role, None, None, None, Some(&bound)).await?;
    ops::add_principal(&client.graph, "impl-tide", role, None, None, None, None).await?;
    ops::add_principal(&client.graph, "impl-kim", role, None, None, None, Some(&bound_to("s3", "main"))).await?;
    let (tester, next) = (project.tester()?, MessagePriority::Next);
    let asked = ops::post_message(&client.graph, tester, "Is it done?", next, MessageContext::default()).await?;
    let asked = asked.to_base64();

    succeeded(project.command("json", &["task", "create", "Retry on disconnect"]))?;
    succeeded(project.command("json", &["--as", "impl-tide", "task", "list", "--mine"]))?;
    for args in [&["context"][..], &["task", "list", "--mine"], &["task", "create", "Retry twice"]] {
        let as_sam = [&["--as", "impl-sam"][..], args].concat();
        succeeded(project.command("json", &as_sam))?;
        let mut in_the_session = project.command("json", &as_sam);
        in_the_session.env("CLAUDE_CODE_SESSION_ID", "s1");
        succeeded(in_the_session)?;
    }
    succeeded(project.command("json", &["session", "view", "s1", "--as", "tester"]))?;
    for args in [
        &["context", "--session", "s1"][..],
        &["context", "--session", "s2"],
        &["session", "fading", "s1"],
        &["session", "fading", "s3"],
        &["watch", "--timeout", "1"],
    ] {
        succeeded(stamped(project.command("json", args), "s1", "main"))?;
    }
    succeeded(stamped(project.command("pane", &["reply", &asked, "Yes."]), "s1", "main"))?;
    assert_eq!(sessions_at_work(&project).await?, [""; 0]);
    Ok(())
}

/// `fwd session fading` with `--as` and no stamp is answered of the session of the agent that `--as` names, and
/// opens no hour, so that what the session holds is as old in the answer as it was before.
#[tokio::test]
async fn a_typed_name_alone_is_told_what_its_agents_session_holds_and_opens_no_hour() -> Result<()> {
    let project = Checkout::new("hours")?;
    let client = project.client().await?;
    let (role, bound) = (Some(AgentRole::Implementer), bound_to("s1", "main"));
    let sam = ops::add_principal(&client.graph, "impl-sam", role, None, None, None, Some(&bound)).await?;
    asked_two_hours_ago(&client.graph, sam).await?;

    let printed = succeeded(project.command("json", &["--as", "impl-sam", "session", "fading"]))?.stdout;
    let held: Value = serde_json::from_slice(&printed)?;
    assert_eq!(held["session"], "claude-code:s1");
    assert_eq!(held["things"][0]["age"], json!({"active_hours": 0, "clock_hours": 2, "given_by": "work"}));
    assert_eq!(sessions_at_work(&project).await?, [""; 0]);
    Ok(())
}

/// Where the store takes no record of an hour, a command answers and writes as it does otherwise, a read,
/// a write and an agent's `fwd context` alike, and says in one line beside its answer, whatever breaks the
/// reason into several, that the hour may not be recorded. Once the store takes them again the session's next command opens the hour.
#[tokio::test]
async fn an_hour_that_could_not_be_opened_fails_no_command() -> Result<()> {
    early_in_an_hour();
    let project = Checkout::new("hours")?;
    succeeded(project.command("json", &["task", "create", "Retry on disconnect"]))?;
    // The table of the hours comes with the first of them, which another session opens.
    succeeded(stamped(project.command("json", &["task", "list"]), "s1", "main"))?;
    let store = Connection::open(project.paths().store_path())?;
    store.execute_batch(
        r#"CREATE TRIGGER "refuse" BEFORE INSERT ON "activehour" BEGIN SELECT RAISE(ABORT, 'no
 more'); END"#,
    )?;

    let said = "fwd: this hour may not be recorded as an active one of your session; a later command in the same hour tries again if it is not: ";
    let add = ["principal", "add", "impl-sam", "--role", "implementer"];
    for (args, answer) in [
        (&["task", "list"][..], "Retry on disconnect"),
        (&add, "impl-sam"),
        (&["context"], "fwdcentaur context for impl-sam"),
    ] {
        let out = succeeded(stamped(project.command("text", args), "s2", "main"))?;
        let (printed, beside) = (String::from_utf8(out.stdout)?, String::from_utf8(out.stderr)?);
        assert!(printed.contains(answer), "{args:?}: {printed}");
        assert!(beside.starts_with(said) && beside.contains("no more"), "{args:?}: {beside}");
        assert_eq!(beside.lines().count(), 1, "{args:?}: {beside}");
    }
    let named = project.client().await?.graph.all::<PrincipalView>().await?;
    assert!(named.iter().any(|p| p.handle().is_ok_and(|handle| handle == "impl-sam")), "the write was lost");
    assert_eq!(sessions_at_work(&project).await?, ["claude-code:s1"]);

    store.execute_batch(r#"DROP TRIGGER "refuse""#)?;
    let out = succeeded(stamped(project.command("text", &["task", "list"]), "s2", "main"))?;
    assert!(out.stderr.is_empty(), "{out:?}");
    assert_eq!(sessions_at_work(&project).await?, ["claude-code:s1", "claude-code:s2"]);
    Ok(())
}
