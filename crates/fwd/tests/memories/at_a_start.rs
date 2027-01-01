use super::*;
use fwd_core::model::{RelationKind, RelationStatus, RelationView};
use fwd_core::ops;
use std::collections::BTreeMap;

/// The four sections a call named before it could name the memories.
const OTHERS: &str = "questions,assigned,unread,ready";

/// What `fwd context <args>` prints for people as `agent` runs it in widgets.
fn context(s: &Scratch, agent: Agent, args: &[&str]) -> Result<String> {
    s.text(agent, &[&["context"], args].concat())
}

/// The lines of `text` that give the memories: from their heading, or from the first line that says
/// anything of them, to the line on keeping the lists true.
fn of_memories(text: &str) -> Vec<&str> {
    let says = |line: &&str| line.starts_with("Memories (") || line.contains("subagents:") || line.contains("memories");
    text.lines().skip_while(|line| !says(line)).take_while(|line| !line.starts_with("Keep these lists true")).collect()
}

const HEADING_OF_ONE: &str = "Memories (1), each whole with `fwd memory show <id>`:";

/// An agent that is lead-ines in widgets and in relay, and has a memory of widgets attached as both,
/// reads it once, after the lists of both; and one attached to it in relay alone, which lives in
/// widgets, with the name of widgets after it.
#[tokio::test]
async fn a_memory_two_principals_of_the_agent_hold_is_printed_once() -> Result<()> {
    let s = Scratch::new()?;
    let added = s.json(&s.relay, LEAD, &["principal", "add", "lead-ines", "--role", "lead"])?;
    let in_relay = added["record"]["id"].as_str().ok_or_else(|| anyhow!("no id in {added}"))?;
    let shared = s.memory(LEAD, RETRY)?;
    let client = s.client().await?;
    let ends = (entity(&shared)?, entity(in_relay)?);
    let word = RelationKind::AttachedTo.to_string();
    relation_of_a_word::make_relation(&client.graph, ends.1, Some(&word), ends, RelationStatus::Accepted).await?;

    let text = context(&s, LEAD, &[])?;
    let line = format!("{} {RETRY}", short(&shared));
    assert_eq!(of_memories(&text), [HEADING_OF_ONE, &line], "{text}");
    let relays = text.find("in relay.").ok_or_else(|| anyhow!("nothing of relay in {text}"))?;
    assert!(text.find(HEADING_OF_ONE) > Some(relays), "{text}");

    let elsewhere = s.memory(TIDE, BACKOFF)?;
    s.json(&s.relay, LEAD, &["memory", "attach", &elsewhere])?;
    let text = context(&s, LEAD, &[])?;
    let first = format!("{} {BACKOFF} in widgets", short(&elsewhere));
    assert_eq!(of_memories(&text)[1..], [first, line], "{text}");
    Ok(())
}

/// The own thread is told how many memories its session's subagents have, with the command that lists
/// them, and is given none of them; a subagent is given its own and told of no others.
#[test]
fn what_the_sessions_subagents_hold_is_counted_and_not_listed() -> Result<()> {
    let s = Scratch::new()?;
    let (leads, sams) = (s.memory(LEAD, RETRY)?, s.memory(SAM, BACKOFF)?);
    let text = context(&s, LEAD, &[])?;
    let count = "Attached to this session's subagents: 1 (`fwd memory list --session`)";
    assert_eq!(of_memories(&text), [HEADING_OF_ONE, &format!("{} {RETRY}", short(&leads)), count], "{text}");
    let text = context(&s, SAM, &[])?;
    assert_eq!(of_memories(&text), [HEADING_OF_ONE, &format!("{} {BACKOFF}", short(&sams))], "{text}");
    Ok(())
}

/// The own thread of a session of whose agents only a subagent has a memory is given the count alone.
#[test]
fn an_agent_with_no_memory_whose_subagents_have_some_is_given_the_count_alone() -> Result<()> {
    let s = Scratch::new()?;
    s.memory(SAM, RETRY)?;
    let text = context(&s, LEAD, &[])?;
    assert_eq!(of_memories(&text), ["Attached to this session's subagents: 1 (`fwd memory list --session`)"], "{text}");
    Ok(())
}

/// An agent that has no memory attached, nor its subagents, is told of none, whatever another session
/// has or it let go, and neither is a person; and the agent is told how to write one down, which a person,
/// whom the memory commands refuse, is not.
#[test]
fn an_agent_that_holds_no_memory_is_told_of_none() -> Result<()> {
    let s = Scratch::new()?;
    s.memory(TIDE, RETRY)?;
    let let_go = s.memory(LEAD, BACKOFF)?;
    s.json(&s.widgets, LEAD, &["memory", "detach", "--reason", "merged", &let_go])?;
    for agent in [LEAD, SAM, None] {
        let text = context(&s, agent, &[])?;
        assert_eq!(of_memories(&text), Vec::<&str>::new(), "{text}");
        let told = text.contains("; `fwd memory create '<one sentence>' --why <why>` for what");
        assert_eq!((told, text.contains("fwd memory")), (agent.is_some(), agent.is_some()), "{text}");
        assert!(text.contains("\nKeep these lists true as you work"), "{text}");
    }
    Ok(())
}

/// A call that names its sections and not the memories is given the same text and JSON whatever the
/// agent has learned, with nothing of memories in them, the line on keeping the lists true among it; one
/// that names the memories is given them.
#[test]
fn a_call_that_names_its_sections_is_given_the_text_it_had_unless_it_names_the_memories() -> Result<()> {
    let s = Scratch::new()?;
    let named = |sections: &str| -> Result<(String, Value)> {
        let args = ["context", "--include", sections];
        Ok((s.text(LEAD, &args)?, s.json(&s.widgets, LEAD, &args)?))
    };
    let before = named(OTHERS)?;
    let memory = s.memory(LEAD, RETRY)?;
    s.memory(SAM, BACKOFF)?;
    assert_eq!(named(OTHERS)?, before);
    let expected = "fwdcentaur context for lead-ines (lead) in widgets.
Keep these lists true as you work, not at the end: `fwd task hold <id> --reason <why>` when you stop working on a task, `fwd task start <id>` when you go on, `fwd task submit <id> --evidence <what shows it>` once it is merged or finished; `fwd message resolve <id>` when a question you asked is answered, `fwd ask` for a new one; `fwd intention unassign <id>` when an intention no longer guides the work. The person reads them beside your chat as what is current.
Use `fwd task next --claim` to take work, `fwd inbox pop` to read notifications.
";
    assert_eq!(before.0, expected);
    assert_eq!(before.1["sections"].as_array().map(Vec::len), Some(1), "{}", before.1);

    let (text, json) = named("memories")?;
    assert_eq!(of_memories(&text)[..2], [HEADING_OF_ONE, &format!("{} {RETRY}", short(&memory))], "{text}");
    assert_eq!(json["sections"][1]["records"][0]["id"], json!(memory), "{json}");
    assert_eq!(json["principals"][0]["sections"], json!([]), "{json}");
    // Every section but the memories is what a call that names none is given, without what is said of them.
    let whole = context(&s, LEAD, &[])?;
    let without: Vec<&str> = whole.lines().filter(|line| !of_memories(&whole).contains(line)).collect();
    let clauses = "; `fwd memory create '<one sentence>' --why <why>` for what the next reader would otherwise have to learn again, `fwd memory touch --for <what it bore on> <id>` for one that shaped what you did, and only for that, `fwd memory detach --reason <why> <id>` when one no longer bears on the work";
    assert_eq!(format!("{}\n", without.join("\n")).replace(clauses, ""), expected);
    Ok(())
}

/// The text is the same byte for byte while the memories attached are, whoever touched one in between,
/// and changes once one is let go.
#[test]
fn the_text_is_the_same_while_no_memory_changed() -> Result<()> {
    let s = Scratch::new()?;
    let (first, last) = (s.memory(LEAD, RETRY)?, s.memory(LEAD, BACKOFF)?);
    let text = || context(&s, LEAD, &["--include", "memories"]);
    let before = text()?;
    let lines = [format!("{} {BACKOFF}", short(&last)), format!("{} {RETRY}", short(&first))];
    assert_eq!(of_memories(&before)[1..], lines, "{before}");
    assert_eq!(text()?, before);
    s.json(&s.widgets, LEAD, &["memory", "touch", "--for", "the reconnect", &first])?;
    assert_eq!(text()?, before, "a touch moves nothing");
    s.json(&s.widgets, LEAD, &["memory", "detach", "--reason", "merged", &first])?;
    assert_eq!(of_memories(&text()?)[1..], lines[..1]);
    Ok(())
}

/// To be given a memory is not to have used it: no form of the answer, the hook's among them, writes a
/// relation or changes one, so none is touched and none dated.
#[tokio::test]
async fn printing_a_memory_touches_none() -> Result<()> {
    let s = Scratch::new()?;
    let memory = s.memory(LEAD, RETRY)?;
    let client = s.client().await?;
    let relations = async || -> Result<BTreeMap<EntityId, Value>> {
        let all = client.graph.all::<RelationView>().await?;
        all.iter().map(|r| Ok((r.id(), ops::json_of_relation(r)?))).collect()
    };
    let before = relations().await?;
    for format in ["text", "json", "hook"] {
        let out = s.run(&s.widgets, LEAD, &["context", "--format", format])?;
        let printed = String::from_utf8(out.stdout)?;
        assert!(printed.contains(RETRY), "{format}: {printed}{}", String::from_utf8_lossy(&out.stderr));
    }
    let shown = s.json(&s.widgets, LEAD, &["memory", "show", &memory])?;
    assert_eq!(shown["touches"]["count"], 0, "{shown}");
    assert_eq!(relations().await?, before);
    Ok(())
}
