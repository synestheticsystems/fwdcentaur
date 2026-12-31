use super::*;
use fwd_core::model::PrincipalKind;
use fwd_core::ops;

#[test]
fn a_flag_given_after_the_first_memory_is_refused_with_the_order_to_give() -> Result<()> {
    let s = Scratch::new()?;
    let leads = s.memory(LEAD, RETRY)?;
    for (words, flag, order) in [
        (["touch", &leads, "--for", "the reconnect"], "--for", "fwd memory touch --for '<what it bore on>' <id>..."),
        (
            ["detach", &leads, "--reason", "merged"],
            "--reason",
            "fwd memory detach --reason '<why>' [--from <principal>]... <id>...",
        ),
        (["detach", &leads, "--from", "lead-ines"], "--from", "fwd memory detach --reason '<why>'"),
    ] {
        let refused = s.refused(LEAD, &[&["memory"], &words[..]].concat())?;
        assert!(refused.contains(&format!("`{flag}` comes before the memories, which come last")), "{refused}");
        assert!(refused.contains(order), "{refused}");
    }
    assert_eq!(s.listed(LEAD, &[])?, [leads]);
    Ok(())
}

/// A flag that every command has is read as an id after the first memory, one long enough to start an id
/// and one that is not. A word that begins with one `-`, as an id may, is refused as any other.
#[test]
fn a_word_that_begins_as_a_flag_does_and_names_no_memory_is_refused_with_where_flags_stand() -> Result<()> {
    let s = Scratch::new()?;
    let leads = s.memory(LEAD, RETRY)?;
    let order = "Flags stand before the ids, since every word after the first id is read as an id";
    for command in [&["attach"][..], &["touch", "--for", "the reconnect"], &["detach", "--reason", "merged"]] {
        for (word, said) in [("--format", true), ("--as", true), ("-zzzzzzz", false)] {
            let refused = s.refused(LEAD, &[&["memory"], command, &[&leads, word]].concat())?;
            assert!(refused.contains(&format!("`{word}`")), "{refused}");
            assert_eq!(refused.contains(order), said, "{refused}");
        }
    }
    assert_eq!(s.listed(LEAD, &[])?, [leads]);
    Ok(())
}

/// The project's relations are the same after each way of reading a memory as before, and a touch on
/// purpose is one more, which a second within the hour answers with.
#[test]
fn a_memory_that_was_listed_shown_or_printed_was_not_touched() -> Result<()> {
    let s = Scratch::new()?;
    let leads = s.memory(LEAD, RETRY)?;
    let relations = || s.json(&s.widgets, None, &["relations", &leads]);
    let before = relations()?;
    for read in [
        &["memory", "list"][..],
        &["memory", "list", "--session"],
        &["memory", "list", "--all"],
        &["memory", "show", &leads],
        &["context"],
        &["graph"],
    ] {
        s.json(&s.widgets, LEAD, read)?;
        assert_eq!(relations()?, before, "after `fwd {}`", read.join(" "));
    }

    early_in_an_hour();
    let touch = |occasion: &str| s.json(&s.widgets, LEAD, &["memory", "touch", "--for", occasion, &leads]);
    let touched = touch("the cap on the backoff")?;
    assert_eq!((&touched[0]["written"], &touched[0]["touch"]["for"]), (&json!(true), &json!("the cap on the backoff")));
    let again = touch("the reconnect")?;
    assert_eq!((&again[0]["written"], &again[0]["touch"]), (&json!(false), &touched[0]["touch"]));
    let said = s.text(LEAD, &["memory", "touch", "--for", "the reconnect", &leads])?;
    assert!(said.contains("not touched again") && said.contains("for \"the cap on the backoff\""), "{said}");
    assert_ne!(relations()?, before);
    Ok(())
}

/// Touched for a task and then for the same task within the hour, a memory of the lead's is not touched
/// again: the answer says so and what the touch that stands was for, the task by the start of its id. A
/// memory touched beside it, for the first time, is.
#[test]
fn a_touch_that_is_not_written_says_which_stands_and_what_for() -> Result<()> {
    let s = Scratch::new()?;
    let (leads, sams) = (s.memory(LEAD, RETRY)?, s.memory(SAM, BACKOFF)?);
    let task = s.json(&s.widgets, None, &["task", "create", "Cap the backoff", "--why", "it grows"])?;
    let task = task["record"]["id"].as_str().ok_or_else(|| anyhow!("no id in {task}"))?;
    let words = format!("the cap: [[{task}]]");
    early_in_an_hour();
    let touch = |ids: &[&str]| s.text(LEAD, &[&["memory", "touch", "--for", &words], ids].concat());
    assert_eq!(touch(&[&leads])?, format!("{} touched: {RETRY}\n", short(&leads)));
    let said = touch(&[&leads, &sams])?;
    let [stands, touched] = said.lines().collect::<Vec<_>>()[..] else { panic!("two lines: {said}") };
    let (begins, ends) = (
        format!("{} not touched again: you touched it ", short(&leads)),
        format!(
            " for \"the cap: [{}]\"; one touch is kept for each hour of the clock, and another only for work that none of them names, so this one was not written",
            short(task)
        ),
    );
    let ago = stands.strip_prefix(&begins).and_then(|rest| rest.strip_suffix(&ends));
    assert!(ago.is_some_and(|ago| ago == "just now" || ago.ends_with("m ago")), "{stands}");
    assert_eq!(touched, format!("{} touched: {BACKOFF}", short(&sams)));
    Ok(())
}

/// A second memory with the sentence of one of the project is refused, to an agent of another session too,
/// which attaches the one it is named, with another beside it: each is answered with its attachment.
#[test]
fn an_agent_attaches_the_memory_it_is_named_in_place_of_a_second_and_several_at_once() -> Result<()> {
    let s = Scratch::new()?;
    let (leads, sams) = (s.memory(LEAD, RETRY)?, s.memory(SAM, BACKOFF)?);
    let refused = s.refused(TIDE, &["memory", "create", RETRY, "--why", WHY])?;
    let named = short(&leads);
    assert!(
        refused.contains(&format!(
            "refused: the memory {named} of this project says the same; `fwd memory show {named}` shows it, and `fwd memory attach {named}` attaches it to you"
        )),
        "{refused}"
    );

    let attached = s.json(&s.widgets, TIDE, &["memory", "attach", named, &sams])?;
    for (place, id) in [&leads, &sams].into_iter().enumerate() {
        let relation = &attached[place]["record"];
        assert_eq!((&relation["kind"], &relation["from"]), (&json!("attached_to"), &json!(id)), "{attached}");
    }
    let said = s.text(TIDE, &["memory", "attach", &sams, &leads])?;
    let line = |id: &str, title: &str| format!("{} attached to you since {}: {title}\n", short(id), today());
    assert_eq!(said, line(&sams, BACKOFF) + &line(&leads, RETRY));
    Ok(())
}

/// Whoever names whom to take a memory off by a name that an agent and a person of the project share is
/// told of the two, not that no id starts so, though the name could be the start of one; the id of one
/// names it.
#[tokio::test]
async fn a_memory_is_detached_from_neither_of_two_that_share_the_name_given() -> Result<()> {
    let s = Scratch::new()?;
    let sams = s.memory(SAM, RETRY)?;
    ops::ensure_principal(&s.client().await?.graph, "impl-sam", "", PrincipalKind::Human, None).await?;
    let shown = s.json(&s.widgets, None, &["memory", "show", &sams])?;
    let sam = shown["attached_to"][0]["id"].as_str().ok_or_else(|| anyhow!("no principal in {shown}"))?;

    let refused = s.refused(None, &["memory", "detach", "--reason", "merged", "--from", "impl-sam", &sams])?;
    assert!(refused.contains("2 principals of this project are named `impl-sam`"), "{refused}");
    assert_eq!(s.listed(SAM, &[])?, std::slice::from_ref(&sams));
    let by_id = ["memory", "detach", "--reason", "merged", "--from", short(sam), &sams];
    let detached = s.json(&s.widgets, None, &by_id)?;
    assert_eq!(detached[0]["detached_from"], json!([{"id": sam, "handle": "impl-sam"}]));
    Ok(())
}

/// `me` in `--from` is the person who runs the command, to whom nothing is attached: refused for that, and
/// not as a name no one has.
#[test]
fn me_in_from_is_whoever_runs_the_command() -> Result<()> {
    let s = Scratch::new()?;
    let leads = s.memory(LEAD, RETRY)?;
    let refused = s.refused(None, &["memory", "detach", "--reason", "merged", "--from", "me", &leads])?;
    assert!(refused.contains("not attached to anyone --from names"), "{refused}");
    Ok(())
}

/// From relay, the first characters of a memory of widgets show it there, and attach it and detach it
/// for the agent of relay.
#[test]
fn a_start_of_a_memorys_id_names_it_from_another_project() -> Result<()> {
    let s = Scratch::new()?;
    s.json(&s.relay, TIDE, &["principal", "add", "impl-tide", "--role", "implementer"])?;
    let leads = s.memory(LEAD, RETRY)?;
    let shown = s.json(&s.relay, TIDE, &["memory", "show", short(&leads)])?;
    assert_eq!((&shown["id"], &shown["from_project"]), (&json!(leads), &json!("widgets")));
    s.json(&s.relay, TIDE, &["memory", "attach", short(&leads)])?;
    let listed = s.json(&s.relay, TIDE, &["memory", "list"])?;
    assert_eq!((&listed[0]["id"], &listed[0]["project"]), (&json!(leads), &json!("widgets")));
    let detached = s.json(&s.relay, TIDE, &["memory", "detach", "--reason", "read", short(&leads)])?;
    assert_eq!(detached[0]["detached_from"][0]["handle"], "impl-tide");
    assert_eq!(s.json(&s.relay, TIDE, &["memory", "list"])?, json!([]));
    Ok(())
}
