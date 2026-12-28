use super::*;
use ankurah::property::Ref;

/// Another session's memory says on its first line to whom it is attached, once detached to whom it was,
/// by whom and why it was let go, and that it holds where it was learned; the reader's own says neither. Its
/// texts are read from standard input as they are.
#[test]
fn a_memory_that_is_not_the_readers_says_so_before_anything_else() -> Result<()> {
    let s = Scratch::new()?;
    early_in_an_hour();
    let env = [("FWD_CLAUDE_SESSION", S1), ("FWD_CLAUDE_AGENT", "a1")];
    let create = ["--format", "json", "memory", "create", RETRY, "--why", WHY, "--description", "-"];
    let made = s.run_with(&s.widgets, &env, &create, "- reads only\n- never a write\n")?;
    let made: Value = serde_json::from_slice(&made.stdout)?;
    let id = made["record"]["id"].as_str().ok_or_else(|| anyhow!("no id in {made}"))?;
    let day = today();
    let shown = |agent: Agent| s.text(agent, &["memory", "show", id]);
    let body =
        format!("  {RETRY}\n  why: {WHY}\n  - reads only\n  - never a write\n  written down by @impl-sam, {day}\n");
    let theirs = format!("attached to @impl-sam (implementer, widgets) since {day}");
    let start = short(id);
    assert_eq!(shown(TIDE)?, format!("{start} not attached to you: {theirs}; {GUIDANCE}\n{body}"));
    assert_eq!(shown(SAM)?, format!("{start} attached to you since {day}\n{body}"));

    s.text(SAM, &["memory", "touch", "--for", "the reconnect", id])?;
    s.text(LEAD, &["memory", "detach", "--reason", "the retry it was for is merged", id])?;
    let last = format!(
        "attached to no one, last detached from @impl-sam (implementer, widgets) on {day}: \"the retry it was for is merged\""
    );
    let history = format!(
        "  touched once, by @impl-sam on {day}: \"the reconnect\"\n  detached from @impl-sam by @lead-ines on {day}, attached since {day}: \"the retry it was for is merged\"\n"
    );
    assert_eq!(shown(SAM)?, format!("{start} not attached to you: {last}; {GUIDANCE}\n{body}{history}"));
    let all = s.text(TIDE, &["memory", "list", "--all"])?;
    assert_eq!(all, format!("{GUIDANCE_FOR_LIST}\n{start} not attached to you: {last}: {RETRY}\n"));

    let read = s.json(&s.widgets, TIDE, &["memory", "show", id])?;
    assert_eq!((&read["attached_to_you"], &read["guidance"]), (&json!(false), &json!(GUIDANCE)));
    let let_go = &read["detached_from"][0];
    let said = (&let_go["handle"], &let_go["detached_by_handle"], &let_go["reason"]);
    assert_eq!(said, (&json!("impl-sam"), &json!("lead-ines"), &json!("the retry it was for is merged")));
    assert_eq!((&read["touches"]["count"], &read["touches"]["last"][0]["by_handle"]), (&json!(1), &json!("impl-sam")));
    Ok(())
}

/// A memory withdrawn by the lead, attached to impl-sam still, says how it ended, when, by whom and why
/// before where it stands, in `show` and in the project's list, and holds each of those as JSON.
#[tokio::test]
async fn a_memory_that_has_ended_says_how_before_where_it_stands() -> Result<()> {
    let s = Scratch::new()?;
    early_in_an_hour();
    let sams = s.memory(SAM, RETRY)?;
    let shown = s.json(&s.widgets, LEAD, &["whoami"])?;
    let lead = shown["principal"]["id"].as_str().ok_or_else(|| anyhow!("no principal in {shown}"))?;
    let (at, why) = (1_796_126_400_000, "version 0.25 retries nothing");
    let closed = Closed {
        closed: Some(Timestamp::from_unix_millis(at)),
        by: Some(Ref::new(entity(lead)?)),
        outcome: Some("withdrawn".into()),
        reason: Some(why.into()),
    };
    s.end(&sams, closed).await?;

    let ended = format!("{} withdrawn on {} by @lead-ines: \"{why}\"", short(&sams), fwd_core::decision_log::date(at));
    let to_sam = format!("not attached to you: attached to @impl-sam (implementer, widgets) since {}", today());
    let shown = s.text(LEAD, &["memory", "show", &sams])?;
    assert_eq!(shown.lines().next(), Some(format!("{ended}; {to_sam}; {GUIDANCE}").as_str()));
    let all = s.text(LEAD, &["memory", "list", "--all"])?;
    assert_eq!(all, format!("{GUIDANCE_FOR_LIST}\n{ended}; {to_sam}: {RETRY}\n"));
    let to_you = s.text(SAM, &["memory", "show", &sams])?;
    assert_eq!(to_you.lines().next(), Some(format!("{ended}; attached to you since {}", today()).as_str()));

    let shown = s.json(&s.widgets, LEAD, &["memory", "show", &sams])?;
    let kept = ["status", "closed", "closed_by", "closed_by_handle", "closed_reason"].map(|key| &shown[key]);
    assert_eq!(kept, [&json!("withdrawn"), &json!(at), &json!(lead), &json!("lead-ines"), &json!(why)]);
    Ok(())
}

/// Taken off its writer first and then off another session: the one it was taken off last comes first, for
/// people and as JSON.
#[test]
fn the_attachment_that_ended_last_comes_first_in_text_and_in_json() -> Result<()> {
    let s = Scratch::new()?;
    let sams = s.memory(SAM, RETRY)?;
    s.json(&s.widgets, TIDE, &["memory", "attach", &sams])?;
    for agent in [SAM, TIDE] {
        s.json(&s.widgets, agent, &["memory", "detach", "--reason", "merged", &sams])?;
    }
    let shown = s.text(LEAD, &["memory", "show", &sams])?;
    let by: Vec<&str> =
        shown.lines().filter_map(|line| line.strip_prefix("  detached by @")?.split(' ').next()).collect();
    assert_eq!(by, ["impl-tide", "impl-sam"], "{shown}");
    let shown = s.json(&s.widgets, LEAD, &["memory", "show", &sams])?;
    let from: Vec<&Value> = shown["detached_from"].as_array().into_iter().flatten().map(|a| &a["handle"]).collect();
    assert_eq!(from, ["impl-tide", "impl-sam"], "{shown}");
    Ok(())
}
