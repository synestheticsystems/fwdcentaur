//! The memories attached to the session: those of a subagent whose job has ended among them, the
//! order they stand in and what dates them, what a row opens into, how the view hears of one
//! attached, touched or detached, how each names its project whichever project the view is read
//! through, and the view read and followed on a store too large to read whole, before the first
//! memory is written and after.

use super::*;
use fwd_core::memories::{self, Actor, NewMemory, Occasion, PlacedMemory};
use fwd_core::working_set::Holder;

const LEAD: &str = "claude-code:s1/main";
const SAM: &str = "claude-code:s1/a1";

/// A moment later than any a test runs at, in milliseconds since the epoch: 2100-01-01T00:00:00Z.
const IN_2100: i64 = 4_102_444_800_000;

/// The agent `subject`, running a command that acts as `me` in `graph`'s project.
async fn agent(graph: &ProjectGraph, me: EntityId, subject: &str) -> Result<Actor> {
    Actor::read(graph, me, Holder::Agent(subject)).await
}

/// A memory titled `title` that `actor` writes down in `graph`'s project.
async fn memory(graph: &ProjectGraph, actor: &Actor, title: &str) -> Result<PlacedMemory> {
    let new = NewMemory { title, why: "a write sent again made two records", description: "" };
    Ok(memories::create(graph, actor, new).await?.memory)
}

/// Touches `memory` as `actor`, at `at`.
async fn touch(graph: &ProjectGraph, actor: &Actor, memory: &PlacedMemory, at: i64) -> Result<()> {
    let occasion = Occasion { words: "the reconnect", scope: None, at };
    memories::touch(graph, actor, std::slice::from_ref(memory), occasion).await?;
    Ok(())
}

/// Attaches the memory `memory` to the principal `to` as if at `at`, in milliseconds since the epoch,
/// which no act of fwd's takes, whether or not the node holds a record of that id.
async fn attached_at(graph: &ProjectGraph, memory: EntityId, to: EntityId, at: i64) -> Result<()> {
    let attachment = Relation {
        project: graph.project(),
        kind: RelationKind::AttachedTo,
        from_id: memory,
        to_id: to,
        status: RelationStatus::Accepted,
        created_by: Ref::new(to),
        created: at,
        via: Json::new(json!({})),
        note: None,
        position: None,
        closed_by: None,
        closed: None,
        closed_reason: None,
        last_used: None,
    };
    let trx = graph.begin();
    trx.create(&attachment).await?;
    trx.commit().await?;
    Ok(())
}

/// Of each memory of the view's section, its title and when its row says it was last touched.
fn dated(json: &Value) -> Vec<(&str, &Value)> {
    let mut dated = Vec::new();
    for row in rows(json, "memories") {
        let touched = row["tags"].as_array().and_then(|tags| tags.last()).expect("a tag");
        assert_eq!(touched["text"], session_view::TOUCHED, "{row}");
        dated.push((row["title"].as_str().expect("a title"), &touched["at"]));
    }
    dated
}

fn titles(json: &Value) -> Vec<&str> {
    dated(json).into_iter().map(|(title, _)| title).collect()
}

/// What a subagent wrote down stays on the view once it has finished and its principal has retired,
/// under its name; and what the session's own thread wrote down, once every agent of the session
/// has retired, names no one still.
#[tokio::test]
async fn the_memories_of_a_subagent_that_has_finished_stay_on_the_view() -> Result<()> {
    let t = two().await?;
    memory(&t.alpha, &agent(&t.alpha, t.subagent, SAM).await?, "Reads alone are retried").await?;
    memory(&t.beta, &agent(&t.beta, t.their_lead, LEAD).await?, "The cap is two seconds").await?;
    let said = |json: &Value| -> BTreeMap<String, Value> {
        rows(json, "memories").iter().map(|r| (r["title"].to_string(), r["agent"]["whose"].clone())).collect()
    };
    let expected = BTreeMap::from([
        (json!("Reads alone are retried").to_string(), json!("attached to impl-sam")),
        (json!("The cap is two seconds").to_string(), Value::Null),
    ]);
    assert_eq!(said(&view(&t.alpha, Reader::Identity("tester")).await?), expected);
    for (graph, name) in [(&t.alpha, "impl-sam"), (&t.alpha, "lead-sam"), (&t.beta, "lead-sam")] {
        ops::retire_principal(graph, name).await?;
        let json = view(&t.alpha, Reader::Identity("tester")).await?;
        assert_eq!(said(&json), expected, "{name} has retired");
    }
    Ok(())
}

/// A memory attached to several subagents gives them by name, in whichever order they named themselves
/// and it was attached to them.
#[tokio::test]
async fn a_memory_attached_to_several_subagents_gives_them_by_name() -> Result<()> {
    let t = two().await?;
    let written = memory(&t.alpha, &agent(&t.alpha, t.subagent, SAM).await?, "Reads alone are retried").await?;
    for (name, thread) in [("impl-tide", "a2"), ("impl-cap", "a3"), ("impl-queue", "a4")] {
        let subject = format!("claude-code:s1/{thread}");
        let role = Some(AgentRole::Implementer);
        let id = ops::add_principal(&t.alpha, name, role, None, None, None, Some(&subject)).await?;
        memories::attach(&t.alpha, &agent(&t.alpha, id, &subject).await?, std::slice::from_ref(&written)).await?;
    }
    let json = view(&t.alpha, Reader::Identity("tester")).await?;
    let whose = &rows(&json, "memories")[0]["agent"]["whose"];
    assert_eq!(whose, "attached to impl-cap, impl-queue, impl-sam and impl-tide");
    Ok(())
}

/// What a memory's description and its why cite is named, a task as a link to its page, and the row says
/// who wrote the memory down and the day, though the memory is attached to another since.
#[tokio::test]
async fn a_memorys_texts_name_what_they_cite_and_its_row_says_who_wrote_it_down() -> Result<()> {
    let t = two().await?;
    let (sam, lead) = (agent(&t.alpha, t.subagent, SAM).await?, agent(&t.alpha, t.lead, LEAD).await?);
    let (retry, cap) =
        (t.assigned("Retry on disconnect", false, false).await?, t.assigned("Cap it", false, false).await?);
    let [description, why] = [("Seen in", retry), ("Two records came of", cap)]
        .map(|(words, task)| format!("{words} [[{}]].", task.to_base64()));
    let new = NewMemory { title: "Reads alone are retried", why: &why, description: &description };
    let written = memories::create(&t.alpha, &sam, new).await?.memory;
    memories::attach(&t.alpha, &lead, std::slice::from_ref(&written)).await?;
    memories::detach(&t.alpha, &sam, std::slice::from_ref(&written), &[], "its job ended").await?;

    let json = view(&t.beta, Reader::Identity("tester")).await?;
    let row = rows(&json, "memories")[0];
    let alpha = t.alpha.projects().await?.into_iter().find(|p| p.name == "alpha").expect("alpha").uuid;
    let link = |title: &str, task: EntityId| format!("[{title}]({PAGE}?p={alpha}#/tasks/{})", task.to_base64());
    let lines = [
        format!("Seen in {}.", link("Retry on disconnect", retry)),
        format!("Why: Two records came of {}.", link("Cap it", cap)),
    ];
    assert_eq!(row["lines"], json!(lines));
    let day = fwd_core::decision_log::date(written.1 .4.created()?.unix_millis());
    assert_eq!((&row["agent"], &row["attribution"]), (&Value::Null, &json!({"by": "impl-sam", "at": day})));
    Ok(())
}

/// The memories stand by when each first came to the session, the newest first, and each row is
/// dated by its memory's last use: a touch of the one that came first makes its age young and
/// leaves it where it stands. Attached to a second agent since, a memory keeps its place too, and
/// is dated by that.
#[tokio::test]
async fn the_memories_go_by_when_each_came_and_are_dated_by_their_last_use() -> Result<()> {
    let t = two().await?;
    let lead = agent(&t.alpha, t.lead, LEAD).await?;
    let mut made = Vec::new();
    for (title, at) in [("First", 1_700_000_000_000), ("Second", 1_710_000_000_000), ("Third", 1_720_000_000_000)] {
        let written = memory(&t.alpha, &lead, title).await?;
        memories::detach(&t.alpha, &lead, std::slice::from_ref(&written), &[], "attached anew below").await?;
        attached_at(&t.alpha, written.0.id(), t.lead, at).await?;
        made.push(written);
    }
    let shown = async || {
        let json = view(&t.alpha, Reader::Identity("tester")).await?;
        Ok::<_, anyhow::Error>(dated(&json).into_iter().map(|(title, at)| json!([title, at])).collect::<Vec<_>>())
    };
    let [third, second, first] = [
        json!(["Third", "2024-07-03T09:46:40Z"]),
        json!(["Second", "2024-03-09T16:00:00Z"]),
        json!(["First", "2023-11-14T22:13:20Z"]),
    ];
    assert_eq!(shown().await?, [third.clone(), second.clone(), first]);

    touch(&t.alpha, &lead, &made[0], 1_740_000_000_000).await?;
    let first = json!(["First", "2025-02-19T21:20:00Z"]);
    assert_eq!(shown().await?, [third.clone(), second, first.clone()]);

    attached_at(&t.alpha, made[1].0.id(), t.subagent, 1_730_000_000_000).await?;
    assert_eq!(shown().await?, [third, json!(["Second", "2024-10-27T03:33:20Z"]), first]);
    Ok(())
}

/// What is attached to the session and cannot be read, here a record the node does not hold, is said by
/// count over the memories that can.
#[tokio::test]
async fn a_memory_that_cannot_be_read_is_counted_over_those_that_can() -> Result<()> {
    let t = two().await?;
    memory(&t.alpha, &agent(&t.alpha, t.lead, LEAD).await?, "Reads alone are retried").await?;
    attached_at(&t.alpha, EntityId::from_bytes([7; 32]), t.lead, 1_700_000_000_000).await?;
    let json = view(&t.alpha, Reader::Identity("tester")).await?;
    assert_eq!(titles(&json), ["Reads alone are retried"]);
    let lines = section(&json, "memories")["lines"].as_array().expect("lines");
    let said = "fwd could not read 1 of the memories attached to this session.";
    assert!(lines.iter().any(|line| line == said), "{lines:?}");
    Ok(())
}

/// The view listens to what is attached to the session's principals by one read of its own, called
/// by a memory attached to one of them, by a touch and by a detachment, each of which the view read
/// again then shows.
#[tokio::test]
async fn a_memory_attached_or_detached_alone_wakes_the_view() -> Result<()> {
    let t = two().await?;
    let (lead, sam) = (agent(&t.alpha, t.lead, LEAD).await?, agent(&t.alpha, t.subagent, SAM).await?);
    let of_session = LiveRead::MemoriesAttachedToAny(BTreeSet::from([t.lead, t.their_lead, t.subagent]));
    let reads = session_view::read(&t.alpha, "s1", Reader::Identity("tester")).await?.live_reads();
    assert!(reads.contains(&of_session), "{reads:?}");
    let mut following = Following::open(&t.alpha, BTreeSet::from([of_session.clone()]))?;
    following.until(&of_session, 1).await;
    let shown = async || view(&t.alpha, Reader::Identity("tester")).await;
    assert_eq!(titles(&shown().await?), Vec::<&str>::new());

    let written = memory(&t.alpha, &sam, "Reads alone are retried").await?;
    following.until(&of_session, 2).await;
    assert_eq!(titles(&shown().await?), ["Reads alone are retried"]);

    touch(&t.alpha, &sam, &written, IN_2100).await?;
    following.until(&of_session, 3).await;
    let used = json!("2100-01-01T00:00:00Z");
    assert_eq!(dated(&shown().await?), [("Reads alone are retried", &used)]);

    memories::detach(&t.alpha, &lead, &[written], &[], "the client was replaced").await?;
    following.until(&of_session, 4).await;
    assert_eq!(titles(&shown().await?), Vec::<&str>::new());
    Ok(())
}

/// A session with one memory of each of two projects shows the same document whichever of the two
/// it is read through. Both attached to a principal of alpha, the one of beta names its project and
/// the other does not; once the one of beta is attached to a principal there too, each names its
/// own.
#[tokio::test]
async fn a_memory_says_its_project_by_the_same_rule_whichever_project_the_view_is_read_through() -> Result<()> {
    let t = two().await?;
    let (sam, there) = (agent(&t.alpha, t.subagent, SAM).await?, agent(&t.beta, t.their_lead, LEAD).await?);
    memory(&t.alpha, &sam, "Of alpha").await?;
    let of_beta = memory(&t.beta, &there, "Of beta").await?;
    memories::detach(&t.beta, &there, std::slice::from_ref(&of_beta), &[], "only the subagent needs it").await?;
    memories::attach(&t.alpha, &sam, std::slice::from_ref(&of_beta)).await?;
    let projects = async || {
        let mut documents = Vec::new();
        for graph in [&t.alpha, &t.beta] {
            documents.push(view(graph, Reader::Identity("tester")).await?);
        }
        assert_eq!(documents[0], documents[1], "read through alpha, and through beta");
        let named = |row: &&Value| (row["title"].to_string(), tags_but_touched(row));
        Ok::<_, anyhow::Error>(rows(&documents[0], "memories").iter().map(named).collect::<BTreeMap<_, _>>())
    };
    let tag = |project: &str| json!([{"text": format!("in {project}"), "tone": null, "at": null}]);
    let titled = |alpha: Value, beta: Value| {
        BTreeMap::from([(json!("Of alpha").to_string(), alpha), (json!("Of beta").to_string(), beta)])
    };
    assert_eq!(projects().await?, titled(json!([]), tag("beta")));
    memories::attach(&t.beta, &there, std::slice::from_ref(&of_beta)).await?;
    assert_eq!(projects().await?, titled(tag("alpha"), tag("beta")));
    Ok(())
}

/// A memory touched by an agent of this session is as old to it as the touch, and one touched by an agent of
/// another session that has it too is as old as it was: here two memories of both, each touched in one of them
/// two active hours after they came to this one.
#[tokio::test]
async fn a_memory_touched_in_this_session_is_as_fresh_as_the_touch_and_one_touched_in_another_is_not() -> Result<()> {
    let t = two().await?;
    let sam = agent(&t.alpha, t.subagent, SAM).await?;
    let (role, subject) = (Some(AgentRole::Implementer), "claude-code:s2/main");
    let elsewhere = ops::add_principal(&t.alpha, "impl-tide", role, None, None, None, Some(subject)).await?;
    let tide = agent(&t.alpha, elsewhere, subject).await?;
    let ours = memory(&t.alpha, &sam, "Reads alone are retried").await?;
    let theirs = memory(&t.alpha, &sam, "Writes are not").await?;
    memories::attach(&t.alpha, &tide, &[ours.clone(), theirs.clone()]).await?;
    let now = fwd_core::now_ms();
    for hour in 1..=3 {
        opens_an_hour(&t.alpha, SAM, now + hour * HOUR).await?;
    }
    let ages = async || {
        let json = view(&t.alpha, Reader::Identity("tester")).await?;
        let aged = |row: &&Value| (row["title"].as_str().unwrap().to_string(), row["age"]["active_hours"].clone());
        anyhow::Ok(rows(&json, "memories").iter().map(aged).collect::<BTreeMap<_, _>>())
    };
    let titled = |ours: usize, theirs: usize| {
        let ages = [("Reads alone are retried", ours), ("Writes are not", theirs)];
        BTreeMap::from(ages.map(|(title, age)| (title.to_string(), json!(age))))
    };
    assert_eq!(ages().await?, titled(3, 3));
    touch(&t.alpha, &sam, &ours, now + 2 * HOUR).await?;
    touch(&t.alpha, &tide, &theirs, now + 2 * HOUR).await?;
    assert_eq!(ages().await?, titled(1, 3));
    Ok(())
}

/// What a store in use holds of the session before its first memory: an active intention in
/// someone's words, a task of the lead's, one that a retired subagent left on hold with its reason,
/// a question the lead asks the person with a reply in its thread, and a former id, so that every
/// property that the view reads by has a column. None of its relations has a time of a last use,
/// and no record is a memory.
pub(super) async fn before_the_first_memory(t: &Two) -> Result<()> {
    let words = "The list stays where I left it.".to_string();
    let it = intentions::create(&t.alpha, t.tester, "Readers keep their place", words, Some(t.tester)).await?;
    intentions::assign(&t.alpha, t.lead, &it, t.lead).await?;
    t.assigned("Cap the backoff", false, false).await?;
    let spec = CreateTask { title: "Draw the panel".into(), ..Default::default() };
    let parked = ops::create_task(&t.alpha, t.tester, spec).await?;
    ops::start(&t.alpha, t.subagent, parked, None).await?;
    ops::hold(&t.alpha, t.subagent, parked, "waits for the merge of pull request 12").await?;
    ops::retire_principal(&t.alpha, "impl-sam").await?;
    let asked = "Should the primer name the page?";
    let question = ops::post_message(&t.alpha, t.lead, asked, MessagePriority::Now, asking(t.tester)).await?;
    let reply = MessageContext { reply_to: Some(question), ..Default::default() };
    ops::post_message(&t.alpha, t.lead, "It costs forty characters.", MessagePriority::Next, reply).await?;
    let trx = t.alpha.begin();
    let former = EntityId::from_bytes([7; 32]).to_base64();
    trx.create(&FormerId { project: t.alpha.project(), former, record: it.0.id() }).await?;
    trx.commit().await?;
    Ok(())
}

/// The view of a session with active and retired agents, on a store that holds more records than
/// SQLite takes values in one statement (`common`) and no memory: it is read, and every live read
/// it opens calls with its first results, where a read that named a property no record has yet
/// would load the whole store in one statement and fail. The first memory then wakes the view,
/// which shows it, and so does the first touch, which dates it.
#[tokio::test]
async fn the_view_is_read_and_followed_on_a_store_too_large_to_read_whole_that_holds_no_memory() -> Result<()> {
    let (store, cap) = common::store_to_cap().await?;
    let t = two_over(store).await?;
    before_the_first_memory(&t).await?;
    cap.lower().await?;

    let held = session_view::read(&t.alpha, "s1", Reader::Identity("tester")).await?;
    let json = serde_json::to_value(held.document(PAGE))?;
    let sections = json["sections"].as_array().into_iter().flatten().map(|s| &s["section"]);
    assert_eq!(sections.collect::<Vec<_>>(), ["active_intentions", "waits_on_you", "backlog", "on_hold"], "{json}");
    let reads = held.live_reads();
    let mut following = Following::open(&t.alpha, reads.clone())?;
    for read in &reads {
        following.until(read, 1).await;
    }
    let of_session = LiveRead::MemoriesAttachedToAny(BTreeSet::from([t.lead, t.their_lead, t.subagent]));
    assert!(reads.contains(&of_session), "{reads:?}");

    let lead = agent(&t.alpha, t.lead, LEAD).await?;
    let written = memory(&t.alpha, &lead, "Reads alone are retried").await?;
    following.until(&of_session, 2).await;
    assert_eq!(titles(&view(&t.alpha, Reader::Identity("tester")).await?), ["Reads alone are retried"]);

    touch(&t.alpha, &lead, &written, IN_2100).await?;
    following.until(&of_session, 3).await;
    let used = json!("2100-01-01T00:00:00Z");
    assert_eq!(dated(&view(&t.alpha, Reader::Identity("tester")).await?), [("Reads alone are retried", &used)]);
    Ok(())
}
