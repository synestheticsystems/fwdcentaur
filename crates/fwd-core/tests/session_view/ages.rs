//! How old each row of the view is, in the session's active hours, with the moment that is counted from: each
//! row's own last use, a question's by a reply of the session's too; that two views are equal while the
//! session is idle; and what wakes a view that stands: the next active hour of the session, and a question's
//! first edit and its first resolving.

use super::*;
use ankurah_commons::messaging::Message;
use ankurah_commons::property::Timestamp;
use ankurah_commons::records::{Edited, EditedView};
use fwd_core::memories::{Actor, NewMemory};
use fwd_core::working_set::Holder;

const LEAD: &str = "claude-code:s1/main";
const SAM: &str = "claude-code:s1/a1";
/// Ten in the morning of 2026-11-13, in UTC, before any moment a test runs at.
const TEN: i64 = 1_794_564_000_000;

/// The message `said` by `by` at `at`, a reply to `reply_to` in its thread where there is one, which asks
/// whom `context` says.
async fn said_at(
    graph: &ProjectGraph,
    by: EntityId,
    at: i64,
    reply_to: Option<EntityId>,
    context: Value,
) -> Result<EntityId> {
    let (placement, said, made, routing) = message::by_hand(graph.project(), by, at, "Is the retry capped?");
    let to = |id: EntityId| Some(Ref::new(id));
    let said = Message { reply_to: reply_to.and_then(to), thread: reply_to.and_then(to), ..said };
    let trx = graph.begin();
    let asking = MessageRouting { context: Json::new(context), ..routing };
    let id = trx.create(&(placement, said, made, asking)).await?.0.id();
    trx.commit().await?;
    Ok(id)
}

/// Each row of the view, those under an agent's name among them, by its id: its section, its age, and the
/// time its one dated tag gives.
async fn aged(graph: &ProjectGraph) -> Result<BTreeMap<String, (String, Value, Value)>> {
    let json = view(graph, Reader::Identity("tester")).await?;
    let mut aged = BTreeMap::new();
    for section in json["sections"].as_array().into_iter().flatten() {
        let of = |holder: &Value| holder["records"].as_array().cloned().unwrap_or_default();
        let agents = section["agents"].as_array().into_iter().flatten().flat_map(of);
        for row in of(section).into_iter().chain(agents) {
            let dated = row["tags"].as_array().into_iter().flatten().find(|tag| !tag["at"].is_null());
            let at = dated.map_or(Value::Null, |tag| tag["at"].clone());
            let said = (section["section"].as_str().unwrap().to_string(), row["age"].clone(), at);
            aged.insert(row["id"].as_str().unwrap().to_string(), said);
        }
    }
    Ok(aged)
}

/// `ms` as the view writes a moment, in UTC to the second, by another calendar than the view's own.
pub(super) fn in_utc(ms: i64) -> Result<String> {
    let written = "SELECT strftime('%Y-%m-%dT%H:%M:%SZ', ?, 'unixepoch')";
    Ok(rusqlite::Connection::open_in_memory()?.query_row(written, [ms / 1000], |row| row.get(0))?)
}

/// The age, in active hours, of the one row of the view.
async fn age_of_the_one_row(graph: &ProjectGraph) -> Result<Value> {
    let aged = aged(graph).await?;
    assert_eq!(aged.len(), 1, "{aged:?}");
    Ok(aged.into_values().next().expect("one").1["active_hours"].clone())
}

/// The live read of `held` that hears the session's next active hour; fails the test where it has none.
fn of_hours(held: &Held) -> LiveRead {
    let hours = |read: &LiveRead| matches!(read, LiveRead::ActiveHours(_) | LiveRead::AnyActiveHour);
    let reads = held.live_reads();
    reads.iter().find(|read| hours(read)).unwrap_or_else(|| panic!("no read of hours: {reads:?}")).clone()
}

async fn read(graph: &ProjectGraph) -> Result<Held> {
    session_view::read(graph, "s1", Reader::Identity("tester")).await
}

/// An intention assigned to the lead, as the person's words.
async fn intention(t: &Two) -> Result<()> {
    let it = intentions::create(&t.alpha, t.tester, "Readers keep their place", String::new(), None).await?;
    intentions::assign(&t.alpha, t.lead, &it, t.lead).await?;
    Ok(())
}

async fn memory(t: &Two) -> Result<()> {
    let sam = Actor::read(&t.alpha, t.subagent, Holder::Agent(SAM)).await?;
    let new = NewMemory { title: "Reads alone are retried", why: "a write was made twice", description: "" };
    fwd_core::memories::create(&t.alpha, &sam, new).await?;
    Ok(())
}

/// A row of every section carries how many active hours of the session have begun since its own last use, in
/// whichever project, with that moment, which for each of these is the one its dated tag gives. A question
/// asked long before the rest was made is aged from its asking. While the session is idle, here since the
/// hour after that asking, two views are equal, and no age has grown by the time that passed.
#[tokio::test]
async fn a_row_carries_its_age_in_active_hours_and_two_views_are_equal_while_the_session_is_idle() -> Result<()> {
    let t = two().await?;
    let old = said_at(&t.alpha, t.lead, TEN, None, json!({"to": t.tester.to_base64()})).await?.to_base64();
    said_at(&t.alpha, t.tester, fwd_core::now_ms(), None, json!({"to": t.lead.to_base64()})).await?;
    said_at(&t.beta, t.their_lead, fwd_core::now_ms(), None, json!({"asks": "project"})).await?;
    intention(&t).await?;
    memory(&t).await?;
    t.assigned("Cap the backoff", false, false).await?;
    let started = t.assigned("Draw the panel", false, false).await?;
    ops::start(&t.alpha, t.lead, started, None).await?;
    let parked = t.assigned("Name the page", false, false).await?;
    ops::hold(&t.alpha, t.lead, parked, "waits for the merge").await?;
    let made = fwd_core::now_ms();
    for at in [TEN, TEN + HOUR] {
        opens_an_hour(&t.alpha, LEAD, at).await?;
    }

    let ages = async |of_the_old: usize, of_the_rest: usize| {
        let aged = aged(&t.alpha).await?;
        let sections: BTreeSet<&str> = aged.values().map(|(section, ..)| section.as_str()).collect();
        let every = ["active_intentions", "active_tasks", "backlog", "memories", "on_hold"];
        assert_eq!(sections, every.into_iter().chain(["waits_on_others", "waits_on_you"]).collect());
        for (id, (section, age, at)) in &aged {
            let hours = if *id == old { of_the_old } else { of_the_rest };
            assert_eq!(age, &json!({"active_hours": hours, "last_use": at}), "{section}");
        }
        assert_eq!(aged[&old].2, "2026-11-13T10:00:00Z");
        anyhow::Ok(())
    };
    ages(1, 0).await?;
    let idle = view(&t.alpha, Reader::Identity("tester")).await?;
    assert_eq!(view(&t.alpha, Reader::Identity("tester")).await?, idle);

    opens_an_hour(&t.beta, LEAD, made + HOUR).await?;
    opens_an_hour(&t.alpha, SAM, made + 3 * HOUR).await?;
    ages(3, 2).await?;
    Ok(())
}

/// The hours are read from the last use of whatever the session has not used for the longest, so that a
/// session's one row is aged whether it is of a question, a task, an intention or a memory.
#[tokio::test]
async fn a_sessions_one_row_is_aged_from_its_last_use_whatever_kind_it_is_of() -> Result<()> {
    for kind in ["question", "task", "intention", "memory"] {
        let t = two().await?;
        match kind {
            "question" => {
                said_at(&t.alpha, t.lead, fwd_core::now_ms(), None, json!({"asks": "project"})).await?;
            }
            "task" => {
                t.assigned("Cap the backoff", false, false).await?;
            }
            "intention" => intention(&t).await?,
            _ => memory(&t).await?,
        }
        let made = fwd_core::now_ms();
        for hour in [1, 2] {
            opens_an_hour(&t.alpha, LEAD, made + hour * HOUR).await?;
        }
        assert_eq!(age_of_the_one_row(&t.alpha).await?, 2, "{kind}");
    }
    Ok(())
}

/// A session that holds nothing has no age to show, so its view reads no hour and listens for none.
#[tokio::test]
async fn a_session_that_holds_nothing_listens_for_no_hour() -> Result<()> {
    let t = two().await?;
    opens_an_hour(&t.alpha, LEAD, TEN).await?;
    let reads = read(&t.alpha).await?.live_reads();
    let hours = |read: &LiveRead| matches!(read, LiveRead::ActiveHours(_) | LiveRead::AnyActiveHour);
    assert!(!reads.iter().any(hours), "{reads:?}");
    Ok(())
}

/// The first active hour of all wakes a view that stands, and then each of the session's own, in whichever
/// project and by whichever of its agents, one of the past that is recorded later among them. A second
/// command in an hour records none and wakes nothing, nor does another session's hour, nor one from before
/// the last use of anything the view shows: by the time a change made after them all is heard, the hours have
/// called no more.
#[tokio::test]
async fn an_hour_opened_wakes_the_view_and_a_second_command_in_it_opens_none_and_wakes_nothing_by_itself() -> Result<()>
{
    let t = two().await?;
    t.assigned("Cap the backoff", false, false).await?;
    let made = fwd_core::now_ms();
    let held = read(&t.alpha).await?;
    assert_eq!(of_hours(&held), LiveRead::AnyActiveHour);
    let mut following = follow(&t.alpha, &held).await?;
    opens_an_hour(&t.alpha, LEAD, made + HOUR).await?;
    following.until(&LiveRead::AnyActiveHour, 2).await;
    assert_eq!(age_of_the_one_row(&t.alpha).await?, 1);

    let held = read(&t.alpha).await?;
    let hours = of_hours(&held);
    assert_ne!(hours, LiveRead::AnyActiveHour, "the node holds an hour");
    let mut following = follow(&t.alpha, &held).await?;
    opens_an_hour(&t.beta, SAM, made + 3 * HOUR).await?;
    following.until(&hours, 2).await;
    assert_eq!(age_of_the_one_row(&t.alpha).await?, 2);
    opens_an_hour(&t.alpha, LEAD, made + 2 * HOUR).await?;
    following.until(&hours, 3).await;
    assert_eq!(age_of_the_one_row(&t.alpha).await?, 3);

    opens_an_hour(&t.beta, LEAD, made + 3 * HOUR + 1).await?;
    opens_an_hour(&t.alpha, "claude-code:s2/main", made + 4 * HOUR).await?;
    opens_an_hour(&t.alpha, LEAD, TEN).await?;
    t.assigned("Draw the panel", false, false).await?;
    following.until(&LiveRead::TasksAssignedTo(t.lead), 2).await;
    assert_eq!(following.heard[&hours], 3);
    Ok(())
}

/// A question is as old to the session as the last reply to it by one of its agents, one that has retired
/// among them, in the thread of a question the session asked as of one it is asked, while the tag that dates
/// the row still says when it was asked. No reply by anyone else counts, nor one that a migration wrote under
/// a writer it guessed. Such a reply wakes the view that stands.
#[tokio::test]
async fn a_question_the_session_replied_to_is_as_fresh_as_its_reply() -> Result<()> {
    let t = two().await?;
    let asked = said_at(&t.alpha, t.lead, TEN, None, json!({"asks": "project"})).await?;
    let asked_of_it = said_at(&t.alpha, t.tester, TEN, None, json!({"to": t.lead.to_base64()})).await?;
    for hour in 0..6 {
        opens_an_hour(&t.alpha, LEAD, TEN + hour * HOUR).await?;
    }
    let held = read(&t.alpha).await?;
    let answers = LiveRead::AnswersToAny(BTreeSet::from([asked, asked_of_it]));
    let mut following = follow(&t.alpha, &held).await?;
    let ages = async |expected: [(EntityId, usize, &str); 2]| {
        let aged = aged(&t.alpha).await?;
        let expected = expected.map(|(id, hours, last_use)| {
            let age = json!({"active_hours": hours, "last_use": last_use});
            (id.to_base64(), (age, json!("2026-11-13T10:00:00Z")))
        });
        let aged: BTreeMap<_, _> = aged.into_iter().map(|(id, (_, age, at))| (id, (age, at))).collect();
        assert_eq!(aged, expected.into());
        anyhow::Ok(())
    };
    let as_asked = "2026-11-13T10:00:00Z";
    ages([(asked, 5, as_asked), (asked_of_it, 5, as_asked)]).await?;

    let (role, subject) = (Some(AgentRole::Implementer), Some("claude-code:s2/main"));
    let elsewhere = ops::add_principal(&t.alpha, "impl-tide", role, None, None, None, subject).await?;
    for anyone in [t.tester, elsewhere] {
        said_at(&t.alpha, anyone, TEN + 4 * HOUR, Some(asked), json!({})).await?;
    }
    let (placement, said, made, routing) = message::by_hand(t.alpha.project(), t.lead, TEN + 4 * HOUR, "Held.");
    let trx = t.alpha.begin();
    let said = Message { reply_to: Some(Ref::new(asked)), thread: Some(Ref::new(asked)), ..said };
    let migration = Migrated { migration: "ankurah-0.10".into() };
    trx.create(&(placement, said, made, routing, migration)).await?;
    trx.commit().await?;
    following.until(&answers, 4).await;
    ages([(asked, 5, as_asked), (asked_of_it, 5, as_asked)]).await?;

    said_at(&t.alpha, t.lead, TEN + 3 * HOUR + 5, Some(asked_of_it), json!({})).await?;
    let first = said_at(&t.alpha, t.subagent, TEN + 2 * HOUR, Some(asked), json!({})).await?;
    said_at(&t.alpha, t.lead, TEN + HOUR, Some(asked), json!({})).await?;
    following.until(&answers, 7).await;
    let of_it = (asked_of_it, 2, "2026-11-13T13:00:00Z");
    ages([(asked, 3, "2026-11-13T12:00:00Z"), of_it]).await?;
    ops::retire_principal(&t.alpha, "impl-sam").await?;
    ages([(asked, 3, "2026-11-13T12:00:00Z"), of_it]).await?;

    // In its thread, and a reply to the reply.
    let (placement, said, made, routing) = message::by_hand(t.alpha.project(), t.lead, TEN + 5 * HOUR, "So it is.");
    let trx = t.alpha.begin();
    let said = Message { reply_to: Some(Ref::new(first)), thread: Some(Ref::new(asked)), ..said };
    trx.create(&(placement, said, made, routing)).await?;
    trx.commit().await?;
    ages([(asked, 0, "2026-11-13T15:00:00Z"), of_it]).await?;
    Ok(())
}

/// A question is as old to the session as whichever is later, the last edit of its text or the session's last
/// reply to it: an edit after a reply makes it as old as the edit, and a reply after that edit as old as the
/// reply, while the tag that dates the row goes by the edit alone.
#[tokio::test]
async fn a_question_edited_after_the_session_replied_to_it_is_as_fresh_as_its_edit_until_the_next_reply() -> Result<()>
{
    let t = two().await?;
    let question = said_at(&t.alpha, t.lead, TEN, None, json!({"asks": "project"})).await?;
    for hour in 0..6 {
        opens_an_hour(&t.alpha, LEAD, TEN + hour * HOUR).await?;
    }
    let row = async |hours: usize, last_use: &str, tagged: &str| {
        let [(_, age, at)] = &aged(&t.alpha).await?.into_values().collect::<Vec<_>>()[..] else { panic!("one row") };
        assert_eq!((age, at), (&json!({"active_hours": hours, "last_use": last_use}), &json!(tagged)));
        anyhow::Ok(())
    };
    said_at(&t.alpha, t.lead, TEN + HOUR, Some(question), json!({})).await?;
    row(4, "2026-11-13T11:00:00Z", "2026-11-13T10:00:00Z").await?;

    let placement: PlacementView = t.alpha.get(question).await?;
    let trx = t.alpha.begin();
    let edited = Edited { edited: Timestamp::from_unix_millis(TEN + 3 * HOUR), by: Some(Ref::new(t.lead)) };
    trx.edit(&placement)?.add_components(edited).await?;
    trx.commit().await?;
    row(2, "2026-11-13T13:00:00Z", "2026-11-13T13:00:00Z").await?;

    said_at(&t.alpha, t.lead, TEN + 4 * HOUR, Some(question), json!({})).await?;
    row(1, "2026-11-13T14:00:00Z", "2026-11-13T13:00:00Z").await?;
    Ok(())
}

/// A question's first edit and its first resolving, each of which gives the record a component that it did
/// not have, reach a view that stands: the edit makes the question as old as the edit, and resolved it is no
/// longer there.
#[tokio::test]
async fn a_first_edit_and_a_first_resolving_of_a_question_reach_the_open_view() -> Result<()> {
    let t = two().await?;
    let question = said_at(&t.alpha, t.lead, TEN, None, json!({"to": t.tester.to_base64()})).await?;
    opens_an_hour(&t.alpha, LEAD, TEN + HOUR).await?;
    assert_eq!(age_of_the_one_row(&t.alpha).await?, 1);
    let asked_by_lead = LiveRead::QuestionsBy(t.lead);
    let mut following = follow(&t.alpha, &read(&t.alpha).await?).await?;

    ops::edit_message(&t.alpha, t.lead, question, "Is the retry capped at two seconds?").await?;
    following.until(&asked_by_lead, 2).await;
    let json = view(&t.alpha, Reader::Identity("tester")).await?;
    let [row] = rows(&json, "waits_on_you")[..] else { panic!("one question: {json}") };
    assert_eq!(row["title"], "Is the retry capped at two seconds?");
    let placement: PlacementView = t.alpha.get(question).await?;
    let edited = t.alpha.component_of::<EditedView>(&placement).await?.expect("edited").edited()?.unix_millis();
    assert!(edited > TEN + HOUR);
    let touched = row["tags"].as_array().and_then(|tags| tags.last()).expect("a tag");
    assert_eq!(touched["at"], in_utc(edited)?);
    assert_eq!(row["age"], json!({"active_hours": 0, "last_use": in_utc(edited)?}));

    ops::resolve_message(&t.alpha, t.lead, question).await?;
    following.until(&asked_by_lead, 3).await;
    assert_eq!(aged(&t.alpha).await?, BTreeMap::new());
    Ok(())
}

/// On a store that holds more records than SQLite takes values in one statement (`common`), the ages of what
/// a session holds are read, and its hours followed, while the store holds no active hour and once it holds
/// some, where a read that named a property no record has yet would load the whole store in one statement and
/// fail; and so are the replies to its questions.
#[tokio::test]
async fn ages_are_read_and_followed_on_a_store_too_large_to_read_whole_before_and_after_the_first_hour() -> Result<()> {
    let (store, cap) = common::store_to_cap().await?;
    let t = two_over(store).await?;
    super::memories::before_the_first_memory(&t).await?;
    let made = fwd_core::now_ms();
    cap.lower().await?;
    let all = async |expected: usize| {
        let aged = aged(&t.alpha).await?;
        assert!(aged.len() == 4 && aged.values().all(|(_, age, _)| age["active_hours"] == expected), "{aged:?}");
        anyhow::Ok(())
    };
    for hour in 0..2 {
        all(hour).await?;
        let held = read(&t.alpha).await?;
        let (hours, before) = (of_hours(&held), hour == 0);
        assert_eq!(hours == LiveRead::AnyActiveHour, before, "{hours:?}");
        assert!(held.live_reads().iter().any(|read| matches!(read, LiveRead::AnswersToAny(_))));
        let mut following = follow(&t.alpha, &held).await?;
        opens_an_hour(&t.alpha, LEAD, made + (hour as i64 + 1) * HOUR).await?;
        following.until(&hours, 2).await;
    }
    all(2).await
}
