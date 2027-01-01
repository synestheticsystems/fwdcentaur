use super::*;
use ankurah::property::Ref;
use ankurah::EntityId;
use ankurah_commons::property::Timestamp;
use ankurah_commons::records::Created;
use ankurah_commons::text::Quotation;
use fwd_core::daemon::Client;
use fwd_core::model::{AgentRole, MessagePriority, MigratedView, Placement, SessionConversation};
use fwd_core::ops::{self, MessageContext};
use rusqlite::Connection;
use serde_json::{json, Value};

const RECORD: [&str; 2] = ["admin", "record-past-hours"];

const HOUR: i64 = 3_600_000;

/// An agent bound to the agent `agent` of the session `session`, which wrote a comment in this hour through no
/// command, as it would have before a command opened an hour.
async fn wrote(client: &Client, name: &str, session: &str, agent: &str) -> Result<EntityId> {
    let bound = bound_to(session, agent);
    let role = Some(AgentRole::Implementer);
    let by = ops::add_principal(&client.graph, name, role, None, None, None, Some(&bound)).await?;
    ops::post_message(&client.graph, by, "At a minute?", MessagePriority::Next, MessageContext::default()).await?;
    Ok(by)
}

/// A quotation that `by` made `hours` hours before this one, through no command either.
async fn wrote_before(client: &Client, by: EntityId, hours: i64) -> Result<()> {
    let created = Created { created: Timestamp::from_unix_millis(fwd_core::now_ms() - hours * HOUR), by: Ref::new(by) };
    let quoted = Quotation { text: "No lost writes".into(), said: None, source: None };
    let trx = client.graph.begin();
    trx.create(&(Placement { project: client.graph.project() }, quoted, created)).await?;
    Ok(trx.commit().await?)
}

/// The command writes each session's hours of the past, marked as what a migration made, says for each session
/// how many it wrote and how many the project holds, and how many principals it left out with how many hours;
/// run again it writes what the records show since, and then nothing. It opens no hour for the person who runs
/// it.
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

    let sam = wrote(&client, "impl-sam", "s1", "main").await?;
    wrote(&client, "impl-wren", "s1", "a1").await?;
    let tide = wrote(&client, "impl-tide", "s2", "main").await?;
    wrote_before(&client, tide, 1).await?;
    wrote(&client, "impl-ines", "c1", "main").await?;
    let trx = client.graph.begin();
    for session in ["app-1", "app-2"] {
        let (project, conversation) = (client.graph.project(), "c1".to_string());
        let record = SessionConversation { project, conversation, session: session.into(), first_carried: None };
        trx.create(&record).await?;
    }
    trx.commit().await?;

    let said = |written: usize, sessions: [(&str, usize, usize); 2]| -> Value {
        let of = |(session, written, held)| json!({"session": session, "written": written, "held": held});
        json!({"written": written, "sessions": sessions.map(of), "left_out": {"principals": 1, "hours": 1}})
    };
    assert_eq!(project.json(&RECORD)?, said(3, [("claude-code:s1", 1, 1), ("claude-code:s2", 2, 2)]));
    for hours in [1, 2] {
        wrote_before(&client, sam, hours).await?;
    }
    assert_eq!(
        project.text(&RECORD)?.trim_end(),
        "Past hours written now: 2. Past hours the project holds: 5, by session:
  claude-code:s1: 2 now, 3 held
  claude-code:s2: 0 now, 2 held
Left out, since their conversation is recorded for more than one session and fwd does not guess which it belongs to: principals 1, hours 1."
    );
    assert_eq!(project.json(&RECORD)?, said(0, [("claude-code:s1", 0, 3), ("claude-code:s2", 0, 2)]));

    let this_hour = fwd_core::now_ms().div_euclid(HOUR) * HOUR;
    let mut recorded = Vec::new();
    for hour in client.graph.all::<ActiveHourView>().await? {
        let mark = client.graph.component_of::<MigratedView>(&hour).await?.expect("is marked");
        assert_eq!(mark.migration()?, "past-hours");
        recorded.push((hour.session()?, (this_hour - hour.hour()?) / HOUR));
    }
    recorded.sort();
    let (s1, s2) = ("claude-code:s1", "claude-code:s2");
    assert_eq!(recorded, [(s1, 0), (s1, 1), (s1, 2), (s2, 0), (s2, 1)].map(|(id, hours)| (id.to_string(), hours)));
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
    let refused = in_the_session(&RECORD).stdin(Stdio::null()).output()?;
    let said = String::from_utf8_lossy(&refused.stderr);
    assert!(!refused.status.success() && said.contains("it carries no agent's stamp"), "{said}");
    assert!(said.contains("type `--as <name>` on the command"), "{said}");
    assert_eq!(sessions_at_work(&project).await?, [""; 0]);
    succeeded(in_the_session(&["--as", "tester", "admin", "record-past-hours"]))?;
    assert_eq!(sessions_at_work(&project).await?, ["claude-code:s1"]);
    Ok(())
}
