//! What the view shows of a session's work and what `working_set::active` gives as active are the same
//! records: a search that leans toward what is active leans toward what the person sees there.

use super::*;
use fwd_core::memories::{self, Actor, NewMemory};
use fwd_core::subject::Issuer;
use fwd_core::working_set::active::{self, ActiveFor, HowActive};
use fwd_core::working_set::Holder;

/// The ids of the rows of the sections `kinds`, those under an agent's name among them.
fn shown_in(json: &Value, kinds: &[&str]) -> BTreeSet<String> {
    let mut ids = BTreeSet::new();
    for kind in kinds {
        let section = section(json, kind);
        let agents = section["agents"].as_array().into_iter().flatten();
        let records = agents.map(|agent| &agent["records"]).chain([&section["records"]]);
        let rows = records.filter_map(Value::as_array).flatten();
        ids.extend(rows.map(|row| row["id"].as_str().expect("a row's id").to_string()));
    }
    ids
}

/// For a session with principals in two projects and a subagent, the records in the view's Active
/// Intentions, Waiting On You, Active Tasks and Waiting On Others are those given as active and held. Its
/// Backlog, On Hold and Memories are no part of what is active. The two differ in two things, each held
/// here: the view still shows an intention that has ended, until its agent takes it off, and it no longer
/// shows a question that the person has answered and that is still open.
#[tokio::test]
async fn the_view_and_what_is_active_agree_on_what_a_session_holds() -> Result<()> {
    let t = two().await?;
    let subagents = CreateTask { title: "Draw the panel".into(), ..Default::default() };
    let subagents = ops::create_task(&t.alpha, t.tester, subagents).await?;
    ops::start(&t.alpha, t.subagent, subagents, None).await?;
    let in_review = CreateTask { title: "Cap the backoff".into(), needs_review: true, ..Default::default() };
    let in_review = ops::create_task(&t.beta, t.their_tester, in_review).await?;
    ops::start(&t.beta, t.their_lead, in_review, None).await?;
    ops::transition(&t.beta, t.their_lead, in_review, Verb::Submit, Some("commit 61d5e13, its tests")).await?;
    let started = t.assigned("Retry on disconnect", false, false).await?;
    ops::start(&t.alpha, t.lead, started, None).await?;
    let backlog = t.assigned("Log each retry", false, false).await?;
    let on_hold = t.assigned("Name the page", false, false).await?;
    ops::hold(&t.alpha, t.lead, on_hold, "waits for the merge of pull request 12").await?;

    let ask = |by: EntityId, text: &'static str, whom: MessageContext| {
        let alpha = t.alpha.clone();
        async move { ops::post_message(&alpha, by, text, MessagePriority::Next, whom).await }
    };
    let of_no_one = MessageContext { asks_project: true, ..Default::default() };
    let mut questions = vec![
        ask(t.lead, "Is the retry capped?", asking(t.tester)).await?,
        ask(t.lead, "Who reviews the retry?", of_no_one).await?,
        ask(t.tester, "Which delay is right?", asking(t.lead)).await?,
        ask(t.subagent, "Is the backoff doubled?", asking(t.lead)).await?,
    ];
    let answered = ask(t.lead, "Is the page named?", asking(t.tester)).await?;
    let reply = MessageContext { reply_to: Some(answered), ..Default::default() };
    ask(t.tester, "Yes, it is.", reply).await?;
    questions.push(answered);

    let intention = |title: &'static str| intentions::create(&t.alpha, t.tester, title, String::new(), None);
    let (ours, theirs) = (intention("Readers keep their place").await?, intention("Logs name their run").await?);
    let (ended, the_subagents) = (intention("Name the page").await?, intention("Draw the panel").await?);
    intentions::assign(&t.alpha, t.lead, &ours, t.lead).await?;
    intentions::assign(&t.alpha, t.lead, &ended, t.lead).await?;
    intentions::assign(&t.beta, t.their_lead, &theirs, t.their_lead).await?;
    intentions::assign(&t.alpha, t.subagent, &the_subagents, t.subagent).await?;
    intentions::fulfil(&t.alpha, t.tester, &ended, None, None, None).await?;

    let actor = Actor::read(&t.alpha, t.lead, Holder::Agent("claude-code:s1/main")).await?;
    let new =
        NewMemory { title: "Reads alone are retried", why: "a write sent again made two records", description: "" };
    let memory = memories::create(&t.alpha, &actor, new).await?.memory.0.id();

    let json = view(&t.alpha, Reader::Identity("tester")).await?;
    let mut shown = shown_in(&json, &["active_intentions", "waits_on_you", "active_tasks", "waits_on_others"]);
    let session = Issuer::new("claude-code").session("s1");
    let given =
        active::read(&t.alpha, ActiveFor::Session(&session)).await?.expect("the session's principals are known");
    assert_eq!(given.unreadable, BTreeSet::new());
    assert!(given.records.iter().all(|r| r.how != HowActive::WaitsOnThePerson), "{given:?}");
    let mut given: BTreeSet<String> = given.records.iter().map(|r| r.id.to_base64()).collect();

    let ids = |ids: &[EntityId]| -> BTreeSet<String> { ids.iter().map(EntityId::to_base64).collect() };
    assert_eq!(shown_in(&json, &["backlog", "on_hold", "memories"]), ids(&[backlog, on_hold, memory]));
    assert!(shown.remove(&ended.0.id().to_base64()), "the view shows an intention that has ended: {json}");
    assert!(given.remove(&answered.to_base64()), "a question that was answered and is open is active: {given:?}");
    assert_eq!(given, shown);
    questions.retain(|question| *question != answered);
    let expected = [&[started, in_review, subagents, ours.0.id(), theirs.0.id()][..], &questions[..]].concat();
    assert_eq!(given, ids(&expected));
    Ok(())
}
