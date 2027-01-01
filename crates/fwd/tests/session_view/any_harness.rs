//! The view of a session of another harness than Claude Code's, through the command: a lead the
//! person binds to the thread that does its work shows on that thread's view as the bind happens,
//! with nothing of it changed but its subject; and a Claude Code session's view is the same beside
//! such a session.

use super::*;

/// The id of a thread at the root of its session tree, which is its session's key too.
const ROOT: &str = "77777777-7777-4777-8777-777777777777";

/// Makes the lead `name` of alpha by `--as`, bound to no agent, as leads were made before agents
/// were bound to their principals.
fn unbound_lead(s: &Scratch, name: &str) -> Result<()> {
    s.json(&s.alpha, None, &["--as", name, "principal", "add", name, "--role", "lead"])?;
    Ok(())
}

/// `fwd admin bind`, as the person runs it in a terminal.
fn bind(s: &Scratch, name: &str, subject: &str) -> Result<()> {
    s.json(&s.alpha, None, &["admin", "bind", name, "--subject", subject])?;
    Ok(())
}

/// The id and the subject `fwd principal list --all` gives for the principal of alpha named `name`.
fn id_and_subject(s: &Scratch, name: &str) -> Result<(Value, Value)> {
    let all = s.json(&s.alpha, None, &["principal", "list", "--all"])?;
    let found = all.as_array().into_iter().flatten().find(|p| p["handle"] == name);
    let found = found.ok_or_else(|| anyhow!("no {name} in {all}"))?;
    Ok((found["id"].clone(), found["subject"].clone()))
}

/// The ids of the rows of the section `section` of `view`.
fn ids(view: &Value, section: &str) -> Vec<Value> {
    let rows = list(view, section).and_then(|list| list["records"].as_array());
    rows.into_iter().flatten().map(|row| row["id"].clone()).collect()
}

/// A lead made by `--as` holds an intention, a question to the person and a task. The view of the
/// thread that does its work, followed by the thread's id, says that nobody is bound to it; the
/// person binds the lead to the thread, and the follower prints a view with the three. The lead's
/// id is what it was, and its subject the text the person gave, after the bind and after the views.
#[test]
fn a_lead_the_person_binds_to_a_root_thread_shows_on_its_page_as_the_bind_happens() -> Result<()> {
    let s = Scratch::new()?;
    unbound_lead(&s, "lead-streams")?;
    let as_lead = |args: &[&str]| s.made(&s.alpha, None, &[&["--as", "lead-streams"][..], args].concat());
    let intention = as_lead(&["intention", "create", "Streams resume", "--words", "where they left off"])?;
    s.json(&s.alpha, None, &["--as", "lead-streams", "intention", "assign", &intention])?;
    let question = as_lead(&["ask", "--to", "tester", "Is the resume capped?"])?;
    let task = as_lead(&["task", "create", "Resume a stream"])?;
    s.json(&s.alpha, None, &["--as", "lead-streams", "task", "start", &task])?;
    let (id, subject) = id_and_subject(&s, "lead-streams")?;
    assert_eq!(subject, Value::Null);

    let stream = Stream::start(&s, ROOT)?;
    let unbound = stream.document(SOON)?;
    let said = unbound["lines"][0].as_str().unwrap_or_default();
    assert!(said.starts_with("No fwd principal is bound to this session yet."), "{unbound}");
    let given = format!("codex:{ROOT}/{ROOT}");
    bind(&s, "lead-streams", &given)?;
    let shown = stream.document_showing(SOON, |document| document["lines"] == json!([]))?;
    for (section, id) in [("active_intentions", &intention), ("waits_on_you", &question), ("active_tasks", &task)] {
        assert_eq!(ids(&shown, section), [json!(id)], "{shown}");
    }
    let bound = (id, json!(given));
    assert_eq!(id_and_subject(&s, "lead-streams")?, bound);

    for name in [ROOT.to_string(), format!("codex:{ROOT}")] {
        let mut view = s.view_of(&[], &name)?;
        let address = view["companion"].as_str().unwrap_or_default();
        assert!(address.ends_with(&format!("#/sessions/{name}")), "{address}");
        view["companion"] = shown["companion"].clone();
        assert_eq!(view, shown, "{name}");
    }
    assert_eq!(id_and_subject(&s, "lead-streams")?, bound, "the views changed nothing");
    Ok(())
}

/// The document of a Claude Code session is what it was before another harness's session stood
/// beside it: under another key, by the session's key alone, and under the same key, by the
/// session's full id.
#[test]
fn a_claude_code_sessions_document_is_the_same_beside_a_session_of_another_issuer() -> Result<()> {
    let s = Scratch::new()?;
    s.json(&s.alpha, Some("main"), &["principal", "add", "lead-sam", "--role", "lead"])?;
    s.json(&s.alpha, Some("main"), &["ask", "--to", "tester", "Is the list kept?"])?;
    let in_full = format!("claude-code:{SESSION}");
    let (by_key, by_full_id) = (s.view()?, s.view_of(&[], &in_full)?);
    assert_eq!(by_key["sections"], by_full_id["sections"]);
    assert_eq!(titles(&by_key, "waits_on_you"), ["Is the list kept?"], "{by_key}");

    unbound_lead(&s, "lead-streams")?;
    bind(&s, "lead-streams", &format!("codex:{ROOT}/{ROOT}"))?;
    assert_eq!(s.view()?, by_key);
    unbound_lead(&s, "lead-same-key")?;
    bind(&s, "lead-same-key", &format!("codex:{SESSION}/{SESSION}"))?;
    assert_eq!(s.view_of(&[], &in_full)?, by_full_id);
    let of_both = s.view()?;
    let said = of_both["lines"][0].as_str().unwrap_or_default();
    let each = format!("{in_full}, codex:{SESSION}");
    assert!(
        said.contains(&each) && titles(&of_both, "waits_on_you").is_empty(),
        "the key alone names neither: {of_both}"
    );
    Ok(())
}
