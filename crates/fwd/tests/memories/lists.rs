use super::*;
use ankurah::property::Ref;
use ankurah_commons::records::{Created, Description, Reason, Title};
use fwd_core::model::{Memory, Placement};
use fwd_core::project_graph::RECORDS_PER_READ;

/// The lead's own memory, its subagent's and another session's: the lead lists its own alone, with
/// --session its session's, the last that came first, and with --all every one of the project.
#[test]
fn the_list_holds_the_callers_memories_the_sessions_or_the_projects_as_it_is_asked() -> Result<()> {
    let s = Scratch::new()?;
    let (leads, sams) = (s.memory(LEAD, RETRY)?, s.memory(SAM, BACKOFF)?);
    let tides = s.memory(TIDE, "The relay drops a late ack")?;
    assert_eq!(s.listed(LEAD, &[])?, std::slice::from_ref(&leads));
    assert_eq!(s.listed(LEAD, &["--session"])?, [sams.clone(), leads.clone()]);
    assert_eq!(s.listed(TIDE, &["--session"])?, std::slice::from_ref(&tides));
    assert_eq!(s.listed(LEAD, &["--all"])?, [tides, sams, leads]);
    assert_eq!(s.text(None, &["memory", "list"])?, "no memory attached to you\n");

    // A principal bound to no session has none to list the memories of.
    s.json(&s.widgets, None, &["--as", "impl-reef", "principal", "add", "impl-reef", "--role", "implementer"])?;
    let refused = s.refused(None, &["--as", "impl-reef", "memory", "list", "--session"])?;
    let none = "no session is known for whoever runs this command, so there is none to list the memories of; `fwd memory list` lists those attached to you, and `--all` every one of this project";
    assert!(refused.contains(none), "{refused}");
    Ok(())
}

#[test]
fn the_list_of_a_session_says_to_whom_each_memory_is_attached_with_the_guidance_once() -> Result<()> {
    let s = Scratch::new()?;
    early_in_an_hour();
    let (leads, sams) = (s.memory(LEAD, RETRY)?, s.memory(SAM, BACKOFF)?);
    let sams_too = s.memory(SAM, "The cap is read once, at the start")?;
    let day = today();
    let to_sam = format!("not attached to you: attached to @impl-sam (implementer, widgets) since {day}");
    let expected = [
        GUIDANCE_FOR_LIST.to_string(),
        format!("{} {to_sam}: The cap is read once, at the start", short(&sams_too)),
        format!("{} {to_sam}: {BACKOFF}", short(&sams)),
        format!("{} {RETRY}\n", short(&leads)),
    ];
    assert_eq!(s.text(LEAD, &["memory", "list", "--session"])?, expected.join("\n"));
    assert_eq!(s.text(LEAD, &["memory", "list"])?, expected[3], "one's own alone need no guidance");

    let out = s.run(&s.widgets, LEAD, &["--format", "json", "memory", "list", "--session"])?;
    let said = String::from_utf8_lossy(&out.stderr);
    assert_eq!(said.matches(GUIDANCE_FOR_LIST).count(), 1, "{said}");
    let listed: Value = serde_json::from_slice(&out.stdout)?;
    let yours: Vec<&Value> = listed.as_array().into_iter().flatten().map(|m| &m["attached_to_you"]).collect();
    assert_eq!(yours, [&json!(false), &json!(false), &json!(true)]);
    assert_eq!(listed[0]["attached_to"][0]["handle"], "impl-sam");
    Ok(())
}

/// A command in a session whose agents are bound, which the plugin did not stamp, acts as no one: it
/// is refused its own memories rather than told that it has none, and reads the project's.
#[test]
fn a_list_asked_for_by_a_command_that_acts_as_no_one_is_refused() -> Result<()> {
    let s = Scratch::new()?;
    let leads = s.memory(LEAD, RETRY)?;
    let unstamped = [("CLAUDE_CODE_SESSION_ID", S1)];
    let list = |flags: &[&str]| s.run_with(&s.widgets, &unstamped, &[&["memory", "list"], flags].concat(), "");
    for flags in [&[][..], &["--session"]] {
        let refused = list(flags)?;
        let why = String::from_utf8_lossy(&refused.stderr);
        assert!(!refused.status.success() && why.contains("it carries no agent's stamp"), "{flags:?}: {why}");
    }
    let all = list(&["--all", "--format", "text"])?;
    assert!(all.status.success() && String::from_utf8(all.stdout)?.contains(short(&leads)));
    Ok(())
}

/// An agent that has named itself in no project acts as no one: it is refused its own memories with how to
/// name itself, as it is its inbox, and it reads the project's, none of them attached to it.
#[test]
fn an_agent_that_has_named_itself_in_no_project_reads_the_projects_memories_and_is_refused_its_own() -> Result<()> {
    let s = Scratch::new()?;
    let (leads, tides) = (s.memory(LEAD, RETRY)?, s.memory(TIDE, BACKOFF)?);
    let unnamed = Some(("0b5e55ed-1d1e-4c0a-9d2e-5ca1ab1e0005", "main"));
    let how_to_name_itself = "name yourself and select your role, `fwd principal add <name> --role lead|triage|implementer|reviewer`, with a name no other principal of this project has (`fwd principal list --all`); or take over, once, a principal of your own that no agent is bound to: `fwd --as <its name> principal bind <its name>`";
    for flags in [&[][..], &["--session"]] {
        let refused = s.refused(unnamed, &[&["memory", "list"], flags].concat())?;
        assert!(refused.contains("which has not named itself in this project"), "{flags:?}: {refused}");
        assert!(refused.contains(how_to_name_itself), "{flags:?}: {refused}");
    }
    let said = |memory: &Value| json!([memory["id"], memory["attached_to_you"]]);
    let all = s.json(&s.widgets, unnamed, &["memory", "list", "--all"])?;
    let listed: Vec<Value> = all.as_array().into_iter().flatten().map(said).collect();
    assert_eq!(listed, [json!([tides, false]), json!([leads, false])]);
    let shown = s.json(&s.widgets, unnamed, &["memory", "show", &leads])?;
    assert_eq!(said(&shown), json!([leads, false]));
    Ok(())
}

/// A project of more memories than one read of them finds, which the daemon gives in parts: the list holds
/// each once, the last written down first.
#[tokio::test]
async fn the_list_of_a_project_holds_more_memories_than_one_read_finds() -> Result<()> {
    let s = Scratch::new()?;
    let client = s.client().await?;
    let shown = s.json(&s.widgets, LEAD, &["whoami"])?;
    let lead = entity(shown["principal"]["id"].as_str().ok_or_else(|| anyhow!("no principal in {shown}"))?)?;
    let trx = client.graph.begin();
    let mut made = Vec::new();
    for at in 0..RECORDS_PER_READ as i64 + 200 {
        let memory = (
            Placement { project: client.graph.project() },
            Memory {},
            Title { title: format!("lesson {at}") },
            Reason { reason: WHY.into() },
            Description { description: String::new() },
            Created { created: Timestamp::from_unix_millis(at), by: Ref::new(lead) },
        );
        made.push(trx.create(&memory).await?.0.id().to_base64());
    }
    trx.commit().await?;

    let listed = s.listed(LEAD, &["--all"])?;
    assert!(listed.iter().eq(made.iter().rev()), "{} of {}, or another order", listed.len(), made.len());
    Ok(())
}
