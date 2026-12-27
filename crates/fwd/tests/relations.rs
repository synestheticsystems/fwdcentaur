//! The relations that `fwd relations`, `fwd task show --include relations`, `fwd task explain` and `fwd
//! graph` print, on a store that holds relations of kinds this build does not know, as one in which
//! another build wrote may: each command answers with the relations it knows and says how many it passed
//! over and of which words, and says nothing where it passed over none; what is no kind fails it; and no
//! command changes such a relation. And what reads no relation, or only those of the kinds it names, goes
//! on answering on such a store, the daemon's start and its routing among them. Each test runs the CLI
//! against a scratch daemon of its own.

#[path = "common/checkout.rs"]
mod checkout;
#[path = "../../fwd-core/tests/common/relation_of_a_word.rs"]
mod relation_of_a_word;

use ankurah::EntityId;
use anyhow::{anyhow, Result};
use checkout::Checkout;
use fwd_core::model::{AgentRole, RelationStatus, RelationView};
use fwd_core::ops;
use relation_of_a_word::relation_of;
use serde_json::{json, Value};

impl Checkout {
    /// A relation that the person `tester` makes from the first of `ends` to the second, whose kind is
    /// stored as `word`, with `status`.
    async fn related(&self, word: Option<&str>, ends: (&str, &str), status: RelationStatus) -> Result<String> {
        let client = self.client().await?;
        let ends = (ends.0.parse()?, ends.1.parse()?);
        let made = relation_of(client.graph.project(), self.tester()?, word, ends);
        let trx = client.graph.begin();
        let id = trx.create(&relation_of_a_word::Relation { status, ..made }).await?.id();
        trx.commit().await?;
        Ok(id.to_base64())
    }

    /// What `fwd --format <format> <args>`, which must succeed, prints and what it says on standard error.
    fn saying(&self, format: &str, args: &[&str]) -> Result<(String, String)> {
        let out = self.output(format, args)?;
        let said = String::from_utf8(out.stderr)?;
        match out.status.success() {
            true => Ok((String::from_utf8(out.stdout)?, said)),
            false => Err(anyhow!("fwd {} failed: {said}", args.join(" "))),
        }
    }

    /// Every relation of the project as it is stored, whichever kind it has.
    async fn relations(&self) -> Result<Vec<Value>> {
        let mut all: Vec<RelationView> = self.client().await?.graph.all().await?;
        all.sort_by_key(|r| r.id());
        all.iter().map(|r| Ok(json!([ops::json_of_relation(r)?, r.project()?.id()?.to_base64()]))).collect()
    }
}

/// The task the reads are about, and what it is joined to.
struct Joined {
    task: String,
    /// A task it depends on, and one that depends on it.
    prerequisite: String,
    dependent: String,
}

/// A task with a relation from it and one to it of a kind this build knows.
fn joined(s: &Checkout) -> Result<Joined> {
    let prerequisite = s.made(&["task", "create", "Pick the store"])?;
    let task = s.made(&["task", "create", "Write the catalog", "--after", &prerequisite])?;
    let dependent = s.made(&["task", "create", "Publish the catalog", "--after", &task])?;
    Ok(Joined { task, prerequisite, dependent })
}

/// The four reads that print relations, for `task`.
fn reads(task: &str) -> [Vec<&str>; 4] {
    [
        vec!["graph"],
        vec!["relations", task],
        vec!["task", "show", task, "--include", "relations"],
        vec!["task", "explain", task],
    ]
}

/// The relations in `answer`, what one of [`reads`] prints as JSON: the ids of each kind's ends, sorted.
fn printed(answer: &Value) -> Vec<(String, String, String)> {
    let lists = match answer {
        Value::Array(_) => vec![answer],
        _ if answer["relations"].is_array() => vec![&answer["relations"]],
        _ if answer["relations"].is_object() => vec![&answer["relations"]["out"], &answer["relations"]["in"]],
        _ => vec![&answer["relations_out"], &answer["relations_in"]],
    };
    let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
    let mut found: Vec<_> = lists
        .into_iter()
        .flat_map(|list| list.as_array().expect("a list of relations"))
        .map(|r| (text(&r["kind"]), text(&r["from"]), text(&r["to"])))
        .collect();
    found.sort();
    found
}

/// Each of the four reads answers with every relation of a kind this build knows, and says that it passed
/// over three others and of which words: in a field where the JSON is an object, on standard error where
/// it is a list, and for people in the last line. A relation of an unknown kind that touches none of the
/// tasks `fwd graph` lists is not one it left out.
#[tokio::test]
async fn each_read_of_relations_passes_over_those_of_unknown_kinds_and_says_so() -> Result<()> {
    let s = Checkout::new("widgets")?;
    let j = joined(&s)?;
    let (task, accepted, proposed) = (&j.task, RelationStatus::Accepted, RelationStatus::Proposed);
    s.related(Some("seconded_by"), (task, &j.prerequisite), accepted).await?;
    s.related(Some("seconded_by"), (&j.dependent, task), proposed).await?;
    s.related(Some("borrowed_from"), (task, task), accepted).await?;
    let (gone, away) = (s.made(&["task", "create", "Sort the kinds"])?, s.made(&["task", "create", "Count them"])?);
    s.related(Some("seconded_by"), (&gone, &away), accepted).await?;
    for closed in [&gone, &away] {
        s.json(&["task", "cancel", closed, "--reason", "no longer needed"])?;
    }

    let line = "fwd: passed over 3 relations of kinds this build does not know: borrowed_from 1, seconded_by 2\n";
    let mut known = vec![
        ("depends_on".to_string(), task.clone(), j.prerequisite.clone()),
        ("depends_on".to_string(), j.dependent.clone(), task.clone()),
    ];
    known.sort();
    for args in reads(task) {
        let (json, said) = s.saying("json", &args)?;
        let answer: Value = serde_json::from_str(&json)?;
        assert_eq!(printed(&answer), known, "{args:?}: {answer}");
        if answer.is_array() {
            assert_eq!(said, line, "{args:?}");
        } else {
            let expected = json!({"count": 3, "kinds": {"borrowed_from": 1, "seconded_by": 2}});
            assert_eq!((&answer["relations_passed_over"], said.as_str()), (&expected, ""), "{args:?}: {answer}");
        }
        let (text, said) = s.saying("text", &args)?;
        assert!(text.ends_with(&format!("\n{line}")) && text.matches("passed over").count() == 1, "{args:?}: {text}");
        assert_eq!(said, "", "{args:?}");
    }
    Ok(())
}

/// Where every relation is of a kind this build knows, no read says anything of those it passed over: no
/// line, for people or on standard error, and no field.
#[test]
fn a_read_that_passes_over_no_relation_says_nothing_of_it() -> Result<()> {
    let s = Checkout::new("widgets")?;
    let j = joined(&s)?;
    for args in reads(&j.task) {
        for format in ["json", "text"] {
            let (printed, said) = s.saying(format, &args)?;
            assert!(!printed.contains("passed"), "{args:?}: {printed}");
            assert_eq!(said, "", "{args:?}");
        }
    }
    Ok(())
}

/// A read of the relations of one kind reads no other, so it passes over none.
#[tokio::test]
async fn a_read_of_the_relations_of_one_kind_passes_over_none() -> Result<()> {
    let s = Checkout::new("widgets")?;
    let j = joined(&s)?;
    s.related(Some("seconded_by"), (&j.task, &j.prerequisite), RelationStatus::Accepted).await?;
    let (json, said) = s.saying("json", &["relations", &j.task, "--kind", "depends_on"])?;
    assert_eq!((printed(&serde_json::from_str(&json)?).len(), said.as_str()), (2, ""));
    Ok(())
}

/// A relation of a kind this build knows whose other end is a relation of one it does not is shown by
/// each read, that end named as a relation, by its id, of a kind this build does not know, with the word.
#[tokio::test]
async fn a_known_relation_to_one_of_an_unknown_kind_is_shown_with_that_end_named() -> Result<()> {
    let s = Checkout::new("widgets")?;
    let j = joined(&s)?;
    // Made elsewhere than on the task, so that no read passes over it.
    let other = s.made(&["task", "create", "Sort the kinds"])?;
    let unknown = s.related(Some("seconded_by"), (&other, &other), RelationStatus::Accepted).await?;
    s.json(&["task", "cancel", &other, "--reason", "no longer needed"])?;
    s.made(&["link", &j.task, "relates_to", &unknown])?;
    let name = "a relation of a kind this build does not know, `seconded_by`";
    let end = json!({"id": unknown, "kind": "relation", "name": name});
    for args in reads(&j.task) {
        let answer = s.json(&args)?;
        assert_eq!(printed(&answer).len(), 3, "{args:?}: {answer}");
        assert!(answer.to_string().contains(&format!("\"other\":{end}")), "{args:?}: {answer}");
        assert!(!answer.to_string().contains("passed_over"), "{args:?}: {answer}");
    }
    let text = s.text(&["task", "show", &j.task, "--include", "relations"])?;
    let line = format!("  this relates_to {name} (relation, {})", &unknown[..8]);
    assert!(text.lines().any(|l| l == line), "{text}");
    Ok(())
}

/// A relation whose kind is missing, or is no well-formed word, fails each read, as JSON and as text.
#[tokio::test]
async fn a_relation_of_no_kind_fails_each_read() -> Result<()> {
    for (word, why) in [(None, "property is missing"), (Some("Seconded by"), "invalid value")] {
        let s = Checkout::new("widgets")?;
        let j = joined(&s)?;
        s.related(word, (&j.task, &j.prerequisite), RelationStatus::Accepted).await?;
        for args in reads(&j.task) {
            for format in ["json", "text"] {
                let out = s.output(format, &args)?;
                let said = String::from_utf8(out.stderr)?;
                assert!(!out.status.success() && said.contains(why), "{word:?} {args:?}: {said}");
            }
        }
    }
    Ok(())
}

/// Approving or rejecting a relation of a kind this build does not know is refused with its word, and `fwd
/// link` and `fwd unlink` take no word that is no kind of this build's; the project's relations stay as
/// they were.
#[tokio::test]
async fn no_command_changes_a_relation_of_an_unknown_kind_or_makes_one() -> Result<()> {
    let s = Checkout::new("widgets")?;
    let j = joined(&s)?;
    let relation = s.related(Some("seconded_by"), (&j.task, &j.prerequisite), RelationStatus::Proposed).await?;
    let before = s.relations().await?;
    for args in [&["relation", "approve", &relation][..], &["relation", "reject", &relation, "--reason", "not now"]] {
        let refusal = s.refusal(args)?;
        assert!(refusal.contains(&relation) && refusal.contains("`seconded_by`"), "{args:?}: {refusal}");
    }
    for args in [
        &["link", &j.task, "seconded_by", &j.prerequisite][..],
        &["unlink", &j.task, "seconded_by", &j.prerequisite, "--reason", "not now"],
    ] {
        let refusal = s.refusal(args)?;
        assert!(refusal.contains("invalid value 'seconded_by'"), "{args:?}: {refusal}");
    }
    assert_eq!(s.relations().await?, before);
    Ok(())
}

/// On a store that holds relations of a kind this build does not know, one of them proposed and told of in
/// an agent's inbox, the daemon starts, and what reads no relation of the kind answers: `fwd context`, the
/// session view, the inbox, the list of tasks, a task without its relations and its thread.
#[tokio::test]
async fn what_reads_no_relation_of_an_unknown_kind_answers_beside_one() -> Result<()> {
    let s = Checkout::new("widgets")?;
    let j = joined(&s)?;
    let comment = s.made(&["comment", &j.task, "the kinds first"])?;
    let accepted = s.related(Some("seconded_by"), (&j.task, &j.prerequisite), RelationStatus::Accepted).await?;
    let proposed = s.related(Some("seconded_by"), (&comment, &j.task), RelationStatus::Proposed).await?;
    let client = s.client().await?;
    let subject = Some("claude-code:s1/main");
    let agent =
        ops::add_principal(&client.graph, "impl-sam", Some(AgentRole::Implementer), None, None, None, subject).await?;
    s.json(&["task", "assign", &j.task, "impl-sam"])?;
    ops::create_notification(
        &client.graph,
        agent,
        fwd_core::model::NotificationType::TaskProposed,
        fwd_core::model::MessagePriority::Next,
        json!({"type": "Relation", "id": proposed}),
        json!({"actor_id": s.tester()?.to_base64(), "relation_id": proposed}),
    )
    .await?;
    s.made(&["ask", "--to", "tester", "--about", &j.task, &format!("Does [[{accepted}]] still stand?")])?;
    drop(client);
    s.text(&["daemon", "stop"])?;

    let named = "a relation of a kind this build does not know, `seconded_by`";
    let inbox = s.json(&["--as", "impl-sam", "inbox"])?;
    assert!(inbox.to_string().contains(&format!("proposed {named}, from ")), "{inbox}");
    let context = s.text(&["--as", "impl-sam", "context", "--include", "assigned,unread"])?;
    assert!(context.contains("Write the catalog") && context.contains(named), "{context}");
    let view = s.json(&["session", "view", "s1"])?;
    assert!(view.to_string().contains("Write the catalog"), "{view}");
    assert_eq!(s.json(&["task", "list"])?.as_array().map(Vec::len), Some(3));
    let shown = s.json(&["task", "show", &j.task, "--include", "messages"])?;
    assert!(shown["messages"][0]["content"] == "the kinds first", "{shown}");
    assert_eq!(s.json(&["message", "show", &comment])?["content"], "the kinds first");
    Ok(())
}

/// Routing passes over a new relation of a kind this build does not know, says so in the daemon's log, and
/// goes on: what is written after it is told.
#[tokio::test]
async fn routing_passes_over_a_new_relation_of_an_unknown_kind_and_goes_on() -> Result<()> {
    let s = Checkout::new("widgets")?;
    let j = joined(&s)?;
    s.json(&["principal", "add", "impl-sam", "--role", "implementer"])?;
    let relation = s.related(Some("seconded_by"), (&j.task, &j.prerequisite), RelationStatus::Proposed).await?;
    s.json(&["task", "assign", &j.task, "impl-sam"])?;
    s.text(&["--as", "impl-sam", "watch", "--count", "1", "--timeout", "60"])?;
    let log = std::fs::read_to_string(s.paths().log_path())?;
    let relation: EntityId = relation.parse()?;
    let line =
        format!("routing passes over the relation {relation}, of a kind this build does not know, `seconded_by`");
    assert_eq!(log.matches(&line).count(), 1, "{log}");
    Ok(())
}
