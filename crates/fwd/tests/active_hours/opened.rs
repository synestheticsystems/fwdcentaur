use super::*;
use fwd_core::model::{AgentRole, PrincipalKind, PrincipalView};
use fwd_core::ops;
use serde_json::Value;
use std::io::Write;

/// The thread whose shell [`typed_in_a_thread`] is.
const THREAD: &str = "0000aaaa-0000-7000-8000-00000000000a";

/// `command` as it is typed in the shell of the Codex thread [`THREAD`].
fn typed_in_a_thread(mut command: Command) -> Command {
    command.env("CODEX_SESSION_ID", THREAD).env("CODEX_THREAD_ID", THREAD);
    command
}

/// An agent that has not named itself reads, and its session's hour is open; nothing that an agent of the
/// session does in the same hour adds a record, whether it reads or writes, and whether its own thread or a
/// subagent runs it.
#[tokio::test]
async fn the_first_command_of_an_hour_opens_it_a_read_among_them_and_a_second_adds_no_record() -> Result<()> {
    early_in_an_hour();
    let project = Checkout::new("hours")?;
    let run = |agent: &str, args: &[&str]| succeeded(stamped(project.command("json", args), "s1", agent));
    assert_eq!(sessions_at_work(&project).await?, [""; 0]);

    run("main", &["task", "list"])?;
    assert_eq!(sessions_at_work(&project).await?, ["claude-code:s1"]);

    run("main", &["task", "list"])?;
    run("main", &["principal", "add", "lead-ines", "--role", "lead"])?;
    run("main", &["task", "create", "Retry on disconnect"])?;
    run("a1", &["principal", "add", "impl-sam", "--role", "implementer"])?;
    run("a1", &["context"])?;
    assert_eq!(sessions_at_work(&project).await?, ["claude-code:s1"]);
    Ok(())
}

/// An agent's `fwd context`, which every session begins with, opens the hour: as the agent runs it, as its
/// hook does where no principal is bound to it and nothing is printed, and from a folder of no project,
/// where the hour is recorded in the project that the command joined the daemon through.
#[tokio::test]
async fn an_agents_context_opens_the_hour_from_any_folder_and_from_a_hook() -> Result<()> {
    early_in_an_hour();
    let project = Checkout::new("hours")?;
    succeeded(stamped(project.command("text", &["context"]), "s1", "main"))?;
    assert_eq!(sessions_at_work(&project).await?, ["claude-code:s1"]);

    let mut hook = project.command("hook", &["context"]);
    let mut hook = hook.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    hook.stdin.take().ok_or_else(|| anyhow!("no stdin"))?.write_all(br#"{"session_id": "s2"}"#)?;
    let printed = hook.wait_with_output()?;
    assert!(printed.status.success() && printed.stdout.is_empty() && printed.stderr.is_empty(), "{printed:?}");
    assert_eq!(sessions_at_work(&project).await?, ["claude-code:s1", "claude-code:s2"]);

    let mut elsewhere = stamped(project.command("text", &["context"]), "s3", "main");
    elsewhere.current_dir(project.dir.path());
    succeeded(elsewhere)?;
    assert_eq!(sessions_at_work(&project).await?, ["claude-code:s1", "claude-code:s2", "claude-code:s3"]);
    Ok(())
}

/// A command typed in the shell of a Codex thread opens the hour for the thread's session, as an agent's of
/// any harness does, each in a project of its own: a read of the graph alone and `fwd context`, which run while
/// the thread has not named itself, and the command by which it does.
#[tokio::test]
async fn a_command_typed_in_a_codex_threads_shell_opens_the_hour_named_or_not() -> Result<()> {
    early_in_an_hour();
    let add = ["principal", "add", "impl-ines", "--role", "implementer"];
    for args in [&["task", "list"][..], &["context"], &add] {
        let project = Checkout::new("hours")?;
        succeeded(typed_in_a_thread(project.command("json", args)))?;
        assert_eq!(sessions_at_work(&project).await?, [format!("codex:{THREAD}")], "{args:?}");
    }
    Ok(())
}

/// A command that is refused before it runs, for whom it acts as, opens no hour: an agent's read of its own
/// inbox while it has not named itself, be it a Codex thread or an agent of Claude Code's.
#[tokio::test]
async fn a_read_refused_to_an_agent_that_has_not_named_itself_opens_no_hour() -> Result<()> {
    early_in_an_hour();
    let project = Checkout::new("hours")?;
    let inbox = || project.command("json", &["inbox"]);
    for mut command in [typed_in_a_thread(inbox()), stamped(inbox(), "s1", "main")] {
        let refused = command.output()?;
        let said = String::from_utf8_lossy(&refused.stderr);
        assert!(!refused.status.success() && said.contains("has not named itself"), "{said}");
    }
    assert_eq!(sessions_at_work(&project).await?, [""; 0]);
    Ok(())
}

/// An agent's `fwd session fading` that names no session is its own command, and opens the hour before it
/// reads, so that the age of each thing counts it: one that came to the session in an earlier hour is one
/// active hour old at the first command of this one.
#[tokio::test]
async fn an_agents_reading_of_what_its_session_holds_opens_the_hour_and_counts_it() -> Result<()> {
    early_in_an_hour();
    let project = Checkout::new("hours")?;
    let client = project.client().await?;
    let (role, bound) = (Some(AgentRole::Implementer), bound_to("s1", "main"));
    let sam = ops::add_principal(&client.graph, "impl-sam", role, None, None, None, Some(&bound)).await?;
    asked_two_hours_ago(&client.graph, sam).await?;

    let printed = succeeded(stamped(project.command("json", &["session", "fading"]), "s1", "main"))?.stdout;
    let held: Value = serde_json::from_slice(&printed)?;
    assert_eq!(held["things"][0]["age"], json!({"active_hours": 1, "clock_hours": 2, "given_by": "work"}));
    assert_eq!(sessions_at_work(&project).await?, ["claude-code:s1"]);
    Ok(())
}

/// The command by which an agent names itself is its first, and opens the hour of a session that no
/// principal was bound to before it.
#[tokio::test]
async fn an_agent_that_names_itself_opens_the_hour_it_did_so_in() -> Result<()> {
    early_in_an_hour();
    let project = Checkout::new("hours")?;
    let add = ["principal", "add", "impl-sam", "--role", "implementer"];
    succeeded(stamped(project.command("json", &add), "s1", "a1"))?;
    assert_eq!(sessions_at_work(&project).await?, ["claude-code:s1"]);
    Ok(())
}

/// An agent that holds no role is refused the task it would make, and was at work all the same: it ran a
/// command.
#[tokio::test]
async fn a_write_refused_to_an_agent_with_no_role_opens_the_hour() -> Result<()> {
    early_in_an_hour();
    let project = Checkout::new("hours")?;
    let bound = bound_to("s1", "main");
    // No command makes an agent without a role, as one from before the roles has none.
    let client = project.client().await?;
    let graph = &client.graph;
    let sam = ops::ensure_principal(graph, "impl-sam", "impl-sam", PrincipalKind::Agent, None).await?;
    let trx = graph.begin();
    trx.edit(&graph.get::<PrincipalView>(sam).await?)?.subject()?.set(&Some(bound))?;
    trx.commit().await?;
    let refused =
        stamped(project.command("json", &["task", "create", "Retry on disconnect"]), "s1", "main").output()?;
    let said = String::from_utf8_lossy(&refused.stderr);
    assert!(!refused.status.success() && said.contains("`@impl-sam` holds no role"), "{said}");
    assert_eq!(sessions_at_work(&project).await?, ["claude-code:s1"]);
    Ok(())
}
