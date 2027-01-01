use super::*;
use ankurah::EntityId;
use fwd_core::daemon::Client;
use fwd_core::model::{AgentRole, MessagePriority, MigratedView, SessionConversation};
use fwd_core::ops::{self, MessageContext};
use rusqlite::Connection;
use serde_json::{json, Value};

const RECORD: [&str; 2] = ["admin", "record-past-hours"];

/// An agent bound to the agent `agent` of the session `session`, which wrote a comment in this hour through no
/// command, as it would have before a command opened an hour.
async fn wrote(client: &Client, name: &str, session: &str, agent: &str) -> Result<EntityId> {
    let bound = bound_to(session, agent);
    let role = Some(AgentRole::Implementer);
    let by = ops::add_principal(&client.graph, name, role, None, None, None, Some(&bound)).await?;
    ops::post_message(&client.graph, by, "At a minute?", MessagePriority::Next, MessageContext::default()).await?;
    Ok(by)
}

/// The command writes each session's hour of the past, marked as what a migration made, says for each session
/// how many it wrote and how many the project holds, and how many principals it left out with how many hours;
/// run again it writes nothing. It opens no hour for the person who runs it.
#[tokio::test]
async fn the_command_writes_the_past_once_and_says_what_the_store_holds_of_each_session() -> Result<()> {
    early_in_an_hour();
    let project = Checkout::new("hours")?;
    let client = project.client().await?;
    let none = json!({"written": 0, "sessions": [], "left_out": {"principals": 0, "hours": 0}});
    assert_eq!(project.json(&RECORD)?, none);
    assert_eq!(
        project.text(&RECORD)?.trim_end(),
        "Past hours written now: 0. Past hours the project holds: 0, by session: none."
    );

    wrote(&client, "impl-sam", "s1", "main").await?;
    wrote(&client, "impl-wren", "s1", "a1").await?;
    wrote(&client, "impl-tide", "s2", "main").await?;
    wrote(&client, "impl-ines", "c1", "main").await?;
    let trx = client.graph.begin();
    for session in ["app-1", "app-2"] {
        let (project, conversation) = (client.graph.project(), "c1".to_string());
        let record = SessionConversation { project, conversation, session: session.into(), first_carried: None };
        trx.create(&record).await?;
    }
    trx.commit().await?;

    let said = |written: usize| -> Value {
        let of = |session: &str| json!({"session": session, "written": written, "held": 1});
        let sessions = [of("claude-code:s1"), of("claude-code:s2")];
        json!({"written": 2 * written, "sessions": sessions, "left_out": {"principals": 1, "hours": 1}})
    };
    assert_eq!(project.json(&RECORD)?, said(1));
    assert_eq!(project.json(&RECORD)?, said(0));
    assert_eq!(
        project.text(&RECORD)?.trim_end(),
        "Past hours written now: 0. Past hours the project holds: 2, by session:
  claude-code:s1: 0 now, 1 held
  claude-code:s2: 0 now, 1 held
Left out, since their conversation is recorded for more than one session and fwd does not guess which it belongs to: principals 1, hours 1."
    );
    assert_eq!(sessions_at_work(&project).await?, ["claude-code:s1", "claude-code:s2"]);
    for hour in client.graph.all::<ActiveHourView>().await? {
        let mark = client.graph.component_of::<MigratedView>(&hour).await?.expect("is marked");
        assert_eq!(mark.migration()?, "past-hours");
    }
    Ok(())
}

/// The command says what the project holds of a session whose only act was taken back after its hour was
/// written: it resolved a question of a person, who set the question active again.
#[tokio::test]
async fn the_command_says_what_is_held_of_a_session_whose_only_act_was_taken_back() -> Result<()> {
    early_in_an_hour();
    let project = Checkout::new("hours")?;
    let client = project.client().await?;
    let bound = bound_to("s1", "main");
    let role = Some(AgentRole::Implementer);
    let sam = ops::add_principal(&client.graph, "impl-sam", role, None, None, None, Some(&bound)).await?;
    let (tester, next) = (project.tester()?, MessagePriority::Next);
    let asked = ops::post_message(&client.graph, tester, "Is it done?", next, MessageContext::default()).await?;
    ops::resolve_message(&client.graph, sam, asked).await?;
    assert_eq!(
        project.text(&RECORD)?.trim_end(),
        "Past hours written now: 1. Past hours the project holds: 1, by session:
  claude-code:s1: 1 now, 1 held"
    );

    project.json(&["message", "unresolve", &asked.to_base64()])?;
    assert_eq!(
        project.text(&RECORD)?.trim_end(),
        "Past hours written now: 0. Past hours the project holds: 1, by session:
  claude-code:s1: 0 now, 1 held"
    );
    Ok(())
}

/// Where the store takes no record of an hour the command fails, saying how many are missing, why, and that
/// running it again writes those; once the store takes them, it does.
#[tokio::test]
async fn a_past_that_could_not_be_written_fails_the_command_until_it_is_run_again() -> Result<()> {
    early_in_an_hour();
    let project = Checkout::new("hours")?;
    wrote(&project.client().await?, "impl-sam", "s1", "main").await?;
    // The table of the hours comes with the first of them, which another session opens.
    succeeded(stamped(project.command("json", &["task", "list"]), "s2", "main"))?;
    let store = Connection::open(project.paths().store_path())?;
    store.execute_batch(
        r#"CREATE TRIGGER "refuse" BEFORE INSERT ON "activehour" BEGIN SELECT RAISE(ABORT, 'no more'); END"#,
    )?;
    let refusal = project.refusal(&RECORD)?;
    assert!(
        refusal.contains("1 of the 1 active hours that the project's records show are not recorded; the others are, and running this again records only what is missing"),
        "{refusal}"
    );
    assert!(refusal.contains("no more"), "{refusal}");
    assert_eq!(sessions_at_work(&project).await?, ["claude-code:s2"]);

    store.execute_batch(r#"DROP TRIGGER "refuse""#)?;
    assert_eq!(project.json(&RECORD)?["written"], 1);
    assert_eq!(sessions_at_work(&project).await?, ["claude-code:s1", "claude-code:s2"]);
    Ok(())
}

/// In a session whose agents are bound, where any of them may have run an unstamped command, it is refused
/// as any write is, and runs where the person's name is typed on it.
#[tokio::test]
async fn in_a_session_whose_agents_are_bound_the_past_is_written_with_a_typed_name_alone() -> Result<()> {
    early_in_an_hour();
    let project = Checkout::new("hours")?;
    wrote(&project.client().await?, "impl-sam", "s1", "main").await?;
    let in_the_session = |args: &[&str]| {
        let mut command = project.command("json", args);
        command.env("CLAUDE_CODE_SESSION_ID", "s1");
        command
    };
    assert!(succeeded(in_the_session(&RECORD)).is_err());
    assert_eq!(sessions_at_work(&project).await?, [""; 0]);
    succeeded(in_the_session(&["--as", "tester", "admin", "record-past-hours"]))?;
    assert_eq!(sessions_at_work(&project).await?, ["claude-code:s1"]);
    Ok(())
}
