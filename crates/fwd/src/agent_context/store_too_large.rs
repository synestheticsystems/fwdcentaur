//! What `fwd context` prints on a store that holds more records than SQLite takes values in one
//! statement: a read that named a property no record carries yet would load the whole store in one
//! statement and fail, and an agent whose context starts over would be given nothing. And where a read of
//! its memories fails, it is given all the rest.

use super::{Answer, Contents, Format, Held, Notices};
use crate::common;
use ankurah::policy::DEFAULT_CONTEXT;
use ankurah::property::{Json, Ref};
use ankurah::EntityId;
use ankurah_storage_sqlite::SqliteStorageEngine;
use anyhow::{anyhow, Result};
use fwd_core::memories::{self, Actor, NewMemory};
use fwd_core::model::{
    AgentRole, MessagePriority, NotificationType, PrincipalKind, Relation, RelationKind, RelationStatus,
};
use fwd_core::ops::{self, CreateScope, CreateTask, MessageContext};
use fwd_core::project_graph::ProjectGraph;
use fwd_core::working_set::Holder;
use fwd_core::{durable, intentions};
use serde_json::{json, Value};
use uuid::Uuid;

const LEAD: &str = "claude-code:s1/main";
const SAM: &str = "claude-code:s1/a1";

/// What the agent [`LEAD`] is given as its context starts over, in `format`, in the project of `graph`.
async fn start(graph: &ProjectGraph, format: Format) -> Result<String> {
    let held = Held::read(graph, Holder::Agent(LEAD), &[], Some(graph.record())).await?;
    let notices = Notices::to(graph, held.holdings[0].principal, None).await?;
    let whole = "fwd context --format text".to_string();
    let contents = Contents::new(graph, format, held, None, None, None, crate::daemon_page(1), whole).await?;
    Ok(match contents.answer(None, &notices.lines()) {
        Answer::Text(text) => text,
        Answer::Json(json, _) => json.to_string(),
    })
}

/// A store in use that holds no memory: the project widgets, with the principals of [`LEAD`] and of its
/// subagent [`SAM`] there.
struct InUse {
    widgets: ProjectGraph,
    lead: EntityId,
    sam: EntityId,
}

/// A store in use, made in `store`: the lead holds one of each record the text gives.
async fn in_use(store: SqliteStorageEngine) -> Result<InUse> {
    let ctx = durable::open(store).await?.context_async(DEFAULT_CONTEXT).await?;
    let widgets = ProjectGraph::ensure(ctx.clone(), Uuid::new_v4(), "widgets").await?;
    let relay = ProjectGraph::ensure(ctx, Uuid::new_v4(), "relay").await?;
    let omar = ops::ensure_principal(&widgets, "omar", "Omar", PrincipalKind::Human, None).await?;
    let agent =
        |graph, name, role, subject| ops::add_principal(graph, name, Some(role), None, None, None, Some(subject));
    let lead = agent(&widgets, "lead-ines", AgentRole::Lead, LEAD).await?;
    agent(&relay, "lead-ines", AgentRole::Lead, LEAD).await?;
    let sam = agent(&widgets, "impl-sam", AgentRole::Implementer, SAM).await?;

    // One of each record the text gives, so that every property its reads name has a column.
    let words = "The list stays where I left it.".to_string();
    let it = intentions::create(&widgets, omar, "Readers keep their place", words, Some(omar)).await?;
    intentions::assign(&widgets, lead, &it, lead).await?;
    ops::create_scope(&widgets, omar, CreateScope { title: "Reconnects".into(), ..Default::default() }).await?;
    let task = |title: &str| ops::create_task(&widgets, omar, CreateTask { title: title.into(), ..Default::default() });
    let started = task("Cap the backoff").await?;
    ops::start(&widgets, lead, started, None).await?;
    let on_hold = task("Draw the panel").await?;
    ops::start(&widgets, lead, on_hold, None).await?;
    ops::hold(&widgets, lead, on_hold, "waits for the merge of pull request 12").await?;
    let ready = task("Log each retry").await?;
    let to = |id: EntityId| MessageContext { to: Some(id.to_base64()), ..Default::default() };
    ops::post_message(&widgets, lead, "Which cap?", MessagePriority::Now, to(omar)).await?;
    ops::post_message(&widgets, omar, "Is it the page too?", MessagePriority::Next, to(lead)).await?;
    let about = json!({"type": "Task", "id": ready.to_base64()});
    ops::create_notification(&widgets, lead, NotificationType::TaskProposed, MessagePriority::Later, about, json!({}))
        .await?;
    Ok(InUse { widgets, lead, sam })
}

/// Writes down the memory `title` in widgets as the agent `subject`, whose principal there is `me`, and
/// answers its id.
async fn learned(widgets: &ProjectGraph, me: EntityId, subject: &str, title: &str) -> Result<EntityId> {
    let actor = Actor::read(widgets, me, Holder::Agent(subject)).await?;
    let new = NewMemory { title, why: "a write sent again made two records", description: "" };
    Ok(memories::create(widgets, &actor, new).await?.memory.0.id())
}

/// Attaches `memory` to `principal` as often again as one statement takes values once the store's cap is
/// lowered, so that one read of its attachments then finds too many.
async fn attach_often(widgets: &ProjectGraph, memory: EntityId, principal: EntityId) -> Result<()> {
    let trx = widgets.begin();
    for created in 0..common::VALUES_PER_STATEMENT.into() {
        let attachment = Relation {
            project: widgets.project(),
            kind: RelationKind::AttachedTo,
            from_id: memory,
            to_id: principal,
            status: RelationStatus::Accepted,
            created_by: Ref::new(principal),
            created,
            via: Json::new(json!({})),
            note: None,
            position: None,
            closed_by: None,
            closed: None,
            closed_reason: None,
            last_used: None,
        };
        trx.create(&attachment).await?;
    }
    trx.commit().await?;
    Ok(())
}

/// An agent of a store in use is given all it holds, in the text and in the JSON, though the store
/// holds no memory; and once its session has some, those too.
#[tokio::test]
async fn the_context_is_read_on_a_store_too_large_to_read_whole_that_holds_no_memory() -> Result<()> {
    let (store, cap) = common::store_to_cap().await?;
    let InUse { widgets, lead, sam } = in_use(store).await?;
    cap.lower().await?;

    let text = start(&widgets, Format::Hook).await?;
    let headings = [
        "Active Intentions (1):",
        "fwdcentaur context for lead-ines (lead) in widgets.",
        "Questions asked of you (1):",
        "Questions you asked (1):",
        "Active tasks (1):",
        "On hold: 1",
        "Unread notifications (1):",
        "Ready to start (1):",
        "fwdcentaur context for lead-ines (lead) in relay.",
    ];
    let stands =
        |line: &str| headings.contains(&line) || line.starts_with("Memories") || line.starts_with("Attached to");
    assert_eq!(text.lines().filter(|line| stands(line)).collect::<Vec<_>>(), headings, "{text}");
    let json: Value = serde_json::from_str(&start(&widgets, Format::Json).await?)?;
    let memories = json["sections"].as_array().into_iter().flatten().find(|s| s["section"] == "memories");
    let counts = memories.map(|section| (&section["of"], &section["of_subagents"]));
    assert_eq!(counts, Some((&json!(0), &json!(0))), "{json}");

    for (me, subject, title) in [(lead, LEAD, "Reads alone are retried"), (sam, SAM, "The cap is two seconds")] {
        learned(&widgets, me, subject, title).await?;
    }
    let text = start(&widgets, Format::Hook).await?;
    let given: Vec<&str> = text.lines().skip_while(|line| !line.starts_with("Memories (1)")).skip(1).take(2).collect();
    assert!(given[0].ends_with(" Reads alone are retried"), "{text}");
    assert_eq!(given[1], "Attached to this session's subagents: 1 (`fwd memory list --session`)", "{text}");
    Ok(())
}

/// Where more attachments were made to the agent, or to its subagent, than one read finds, so that the read
/// of its own memories or the count of its subagent's fails, the agent is given all else that it holds as
/// it is given it where the read answers, in the text and in the JSON, and one line in place of the memories
/// with the start of the store's error, which holds a whole statement.
#[tokio::test]
async fn a_start_whose_memories_cannot_be_read_gives_all_the_rest_and_says_so_in_their_place() -> Result<()> {
    for attached_often in [LEAD, SAM] {
        let (store, cap) = common::store_to_cap().await?;
        let InUse { widgets, lead, sam } = in_use(store).await?;
        let of_lead = learned(&widgets, lead, LEAD, "Reads alone are retried").await?;
        let of_sam = learned(&widgets, sam, SAM, "The cap is two seconds").await?;
        let (memory, to) = if attached_often == LEAD { (of_lead, lead) } else { (of_sam, sam) };
        attach_often(&widgets, memory, to).await?;
        let (text, json) = (start(&widgets, Format::Hook).await?, start(&widgets, Format::Json).await?);
        cap.lower().await?;
        let (unread_text, unread_json) = (start(&widgets, Format::Hook).await?, start(&widgets, Format::Json).await?);

        let given = |line: &&str| !line.starts_with("Memories (1)");
        let before = text.lines().take_while(given).collect::<Vec<_>>();
        let after = text.lines().skip_while(|line| !line.starts_with("Keep these lists true"));
        let said = unread_text.lines().nth(before.len()).unwrap_or_default();
        let whole: Vec<&str> = before.into_iter().chain([said]).chain(after).collect();
        assert_eq!(unread_text.lines().collect::<Vec<_>>(), whole, "{attached_often}: {text}");
        let why = said
            .strip_prefix("Your memories could not be read (")
            .and_then(|rest| rest.strip_suffix("); `fwd memory list` may say more."));
        let why = why.ok_or_else(|| anyhow!("{attached_often}: {unread_text}"))?;
        assert!(why.contains("SELECT") && why.ends_with('…') && why.chars().count() == 201, "{attached_often}: {why}");

        let mut expected: Value = serde_json::from_str(&json)?;
        assert_eq!(expected["sections"][1]["of"], 1, "{attached_often}: {json}");
        expected["sections"][1] = json!({"section": "memories", "state": "unavailable", "reason": why});
        assert_eq!(serde_json::from_str::<Value>(&unread_json)?, expected, "{attached_often}");
    }
    Ok(())
}
