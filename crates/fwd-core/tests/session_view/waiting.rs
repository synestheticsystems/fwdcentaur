//! The counts held against the threshold, read without the view (`session_view::waiting`), which must
//! be the ones the view's sections give. What is counted is tested beside the sections
//! (src/session_view/tests/sections/threshold.rs).

use super::*;
use fwd_core::session_view::{Waiting, WAITING_THRESHOLD};

/// The counts of `s1`, which must be the sums of the counted sections of the view, however the
/// session is named, whichever project it is read through.
async fn waiting(t: &Two, conversation: &str) -> Result<Waiting> {
    let tester = Reader::Identity("tester");
    let counts = session_view::waiting(&t.alpha, "s1", tester).await?;
    let json = view(&t.alpha, tester).await?;
    let of = |kinds: &[&str]| kinds.iter().filter_map(|kind| section(&json, kind)["of"].as_u64()).sum::<u64>();
    let over = |kinds: &[&str]| kinds.iter().any(|kind| section(&json, kind)["over"] == true);
    let (questions, tasks) = (["waits_on_you"].as_slice(), ["backlog", "on_hold"].as_slice());
    assert_eq!((counts.questions as u64, counts.questions_over()), (of(questions), over(questions)), "{json}");
    assert_eq!((counts.tasks as u64, counts.tasks_over()), (of(tasks), over(tasks)), "{json}");
    assert_eq!(session_view::waiting(&t.beta, "s1", tester).await?, counts);
    assert_eq!(session_view::waiting(&t.alpha, conversation, tester).await?, counts);
    Ok(counts)
}

/// A session is counted from the node as its view is: the questions its agents asked the person in
/// both projects, and the tasks nobody works on. A task whose reason to be on hold does not read is a
/// row of no section, and is not counted. The session is over by its questions alone, and by neither
/// once the person has answered one. Once an agent has retired, the question it asked waits no more,
/// and the task it left on hold is counted still.
#[tokio::test]
async fn a_session_is_counted_from_the_node_as_its_view_counts_it() -> Result<()> {
    let t = two().await?;
    let conversation = "33333333-3333-4333-8333-333333333333";
    conversations::record(&t.alpha, conversation, "s1").await?;
    let ask = async |graph: &ProjectGraph, by, to| {
        ops::post_message(graph, by, "Is the retry capped?", MessagePriority::Next, asking(to)).await
    };
    ask(&t.beta, t.their_lead, t.their_tester).await?;
    ask(&t.alpha, t.lead, t.subagent).await?;
    ask(&t.alpha, t.subagent, t.tester).await?;
    let answered = ask(&t.alpha, t.lead, t.tester).await?;
    for _ in 2..WAITING_THRESHOLD {
        ask(&t.alpha, t.lead, t.tester).await?;
    }
    t.assigned("Name the page", false, false).await?;
    let (parked, left, unreadable) = ("Draw the panel", "Cap the backoff", "Trim the rows");
    for title in [parked, left, unreadable] {
        let task = t.assigned(title, false, false).await?;
        if title == left {
            ops::assign(&t.alpha, t.tester, task, Some(t.subagent)).await?;
        }
        ops::hold(&t.alpha, t.lead, task, "waits for the review").await?;
        if title == unreadable {
            let trx = t.node.begin();
            let comment = unreadable_message::on_task(t.alpha.project(), task, t.lead, i64::MAX, "waits for the merge");
            trx.create(&comment).await?;
            trx.commit().await?;
        }
    }
    let task = t.assigned("Retry on disconnect", false, false).await?;
    ops::start(&t.alpha, t.lead, task, None).await?;

    assert_eq!(waiting(&t, conversation).await?, Waiting { questions: WAITING_THRESHOLD + 1, tasks: 3 });
    let reply = MessageContext { reply_to: Some(answered), ..Default::default() };
    ops::post_message(&t.alpha, t.tester, "Yes, at two seconds.", MessagePriority::Next, reply).await?;
    assert_eq!(waiting(&t, conversation).await?, Waiting { questions: WAITING_THRESHOLD, tasks: 3 });
    ops::retire_principal(&t.alpha, "impl-sam").await?;
    assert_eq!(waiting(&t, conversation).await?, Waiting { questions: WAITING_THRESHOLD - 1, tasks: 3 });
    Ok(())
}
