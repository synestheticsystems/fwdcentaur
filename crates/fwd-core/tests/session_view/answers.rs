//! The answers in the threads of the questions a session asked the person: which of them wake a view that
//! stands, by the one read it listens to them by, and what the view says once it is read again.

use super::*;
use ankurah_commons::messaging::Message;
use ankurah_storage_sqlite::SqliteStorageEngine;
use std::future::ready;

/// A question `graph`'s lead asks the person there.
async fn asked(graph: &ProjectGraph, lead: EntityId, text: &str, person: EntityId) -> Result<EntityId> {
    ops::post_message(graph, lead, text, MessagePriority::Next, asking(person)).await
}

async fn reply(graph: &ProjectGraph, by: EntityId, text: &str, to: EntityId) -> Result<EntityId> {
    let reply = MessageContext { reply_to: Some(to), ..Default::default() };
    ops::post_message(graph, by, text, MessagePriority::Next, reply).await
}

/// The titles of what waits on the person, in the view read through `graph`.
async fn waiting(graph: &ProjectGraph) -> Result<Vec<String>> {
    let json = view(graph, Reader::Identity("tester")).await?;
    Ok(rows(&json, "waits_on_you").iter().filter_map(|row| row["title"].as_str()).map(str::to_string).collect())
}

/// One live read hears an answer in the thread of any question the session asked the person, in whichever
/// project, whoever wrote it, and whether it replies to the question or to a reply in its thread; the
/// person's is then their answer.
#[tokio::test]
async fn one_live_read_hears_an_answer_in_the_thread_of_any_question_asked_of_the_person() -> Result<()> {
    let t = two().await?;
    let ours = asked(&t.alpha, t.lead, "Is the retry capped?", t.tester).await?;
    let theirs = asked(&t.beta, t.their_lead, "Is the backoff doubled?", t.their_tester).await?;
    let answers = LiveRead::AnswersToAny(BTreeSet::from([ours, theirs]));
    let held = session_view::read(&t.alpha, "s1", Reader::Identity("tester")).await?;
    let mut following = follow(&t.alpha, &held).await?;

    let first = reply(&t.alpha, t.subagent, "At two seconds, as it stands.", ours).await?;
    following.until(&answers, 2).await;
    assert_eq!(waiting(&t.alpha).await?, ["Is the retry capped?", "Is the backoff doubled?"], "no answer of theirs");
    reply(&t.beta, t.their_tester, "Yes.", theirs).await?;
    following.until(&answers, 3).await;
    assert_eq!(waiting(&t.alpha).await?, ["Is the retry capped?"]);
    reply(&t.alpha, t.tester, "Then it is.", first).await?;
    following.until(&answers, 4).await;
    assert_eq!(waiting(&t.alpha).await?, Vec::<String>::new());
    Ok(())
}

/// The person's answer that stands in the page's own store alone, the connection to the daemon lost as it
/// was sent, wakes the view the page follows, which once it is connected again no longer has the question
/// wait on them, while the daemon, which has no such answer, still does: the page sets the answer apart by
/// that.
#[tokio::test]
async fn an_answer_in_the_pages_own_store_alone_wakes_the_view_the_page_follows() -> Result<()> {
    let daemon = durable::open(SqliteStorageEngine::open_in_memory().await?).await?;
    let t = two_of(&daemon).await?;
    let question = asked(&t.alpha, t.lead, "Is the retry capped?", t.tester).await?;
    asked(&t.alpha, t.lead, "Is the backoff doubled?", t.tester).await?;
    let page = peers::client_of(&daemon, |_| ready(())).await?;
    let uuid = t.alpha.projects().await?.into_iter().find(|p| p.name == "alpha").expect("alpha").uuid;
    let pages = ProjectGraph::open(page.context_async(DEFAULT_CONTEXT).await?, uuid).await?;
    let held = session_view::read(&pages, "s1", Reader::Identity("tester")).await?;
    let answers = held.live_reads().into_iter().find(|read| matches!(read, LiveRead::AnswersToAny(_)));
    let mut following = follow(&pages, &held).await?;

    let (placement, said, made, routing) = message::by_hand(t.alpha.project(), t.tester, 0, "Yes, at two seconds.");
    let trx = pages.begin();
    let answer = Message { reply_to: Some(Ref::new(question)), thread: Some(Ref::new(question)), ..said };
    trx.create(&(placement, answer, made, routing)).await?;
    peers::part(&page, &daemon);
    trx.commit().await?;
    following.until(&answers.expect("the view listens to the answers"), 2).await;
    peers::join(&page, &daemon, |_| ready(())).await?;
    assert_eq!(waiting(&pages).await?, ["Is the backoff doubled?"]);
    assert_eq!(waiting(&t.alpha).await?, ["Is the retry capped?", "Is the backoff doubled?"]);
    Ok(())
}
