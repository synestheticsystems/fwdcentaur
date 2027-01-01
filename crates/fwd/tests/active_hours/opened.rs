use super::*;
use fwd_core::model::{PrincipalKind, PrincipalView};
use fwd_core::ops;
use fwd_core::subject;
use std::io::Write;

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
    let bound = subject::claude_code("s1", subject::MAIN)?;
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
