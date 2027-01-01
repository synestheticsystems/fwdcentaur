//! The counts held against the threshold, read without the view (`session_view::waiting`), which must
//! be the ones the view's sections give. What is counted is tested beside the sections
//! (src/session_view/tests/sections/threshold.rs).

use super::*;
use fwd_core::project_graph::ProjectRecord;
use fwd_core::session_view::{JoinedProjectNotHeld, Waiting, WAITING_THRESHOLD};

/// The counts of `s1` for `reader`, which must be the sums of the counted sections of the view.
async fn counts_of_the_view(graph: &ProjectGraph, reader: Reader<'_>) -> Result<Waiting> {
    let counts = session_view::waiting(graph, "s1", reader).await?;
    let json = view(graph, reader).await?;
    let of = |kinds: &[&str]| kinds.iter().filter_map(|kind| section(&json, kind)["of"].as_u64()).sum::<u64>();
    let over = |kinds: &[&str]| kinds.iter().any(|kind| section(&json, kind)["over"] == true);
    let (questions, tasks) = (["waits_on_you"].as_slice(), ["backlog", "on_hold"].as_slice());
    assert_eq!((counts.questions as u64, counts.questions_over()), (of(questions), over(questions)), "{json}");
    assert_eq!((counts.tasks as u64, counts.tasks_over()), (of(tasks), over(tasks)), "{json}");
    Ok(counts)
}

/// The counts of `s1` for its person ([`counts_of_the_view`]), which must be the same however the
/// session is named, whichever project it is read through.
async fn waiting(t: &Two, conversation: &str) -> Result<Waiting> {
    let tester = Reader::Identity("tester");
    let counts = counts_of_the_view(&t.alpha, tester).await?;
    assert_eq!(session_view::waiting(&t.beta, "s1", tester).await?, counts);
    assert_eq!(session_view::waiting(&t.alpha, conversation, tester).await?, counts);
    Ok(counts)
}

/// A session is counted from the node as its view is: the questions its agents asked the person in
/// both projects, and the tasks nobody works on, and the counts are said to be whole. A task whose
/// reason to be on hold does not read is a row of no section, and is not counted, so that they are
/// whole no more. The session is over by its questions alone, and by neither once the person has
/// answered one. Once an agent has retired, the question it asked waits no more, and the task it left
/// on hold is counted still.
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
    let parked = t.assigned("Draw the panel", false, false).await?;
    let left = t.assigned("Cap the backoff", false, false).await?;
    ops::assign(&t.alpha, t.tester, left, Some(t.subagent)).await?;
    for task in [parked, left] {
        ops::hold(&t.alpha, t.lead, task, "waits for the review").await?;
    }
    let task = t.assigned("Retry on disconnect", false, false).await?;
    ops::start(&t.alpha, t.lead, task, None).await?;

    let whole = Waiting { questions: WAITING_THRESHOLD + 1, tasks: 3, whole: true };
    assert_eq!(waiting(&t, conversation).await?, whole);
    let unreadable = t.assigned("Trim the rows", false, false).await?;
    ops::hold(&t.alpha, t.lead, unreadable, "waits for the review").await?;
    let trx = t.node.begin();
    let comment = unreadable_message::on_task(t.alpha.project(), unreadable, t.lead, i64::MAX, "waits for the merge");
    trx.create(&comment).await?;
    trx.commit().await?;
    assert_eq!(waiting(&t, conversation).await?, Waiting { whole: false, ..whole });
    let reply = MessageContext { reply_to: Some(answered), ..Default::default() };
    ops::post_message(&t.alpha, t.tester, "Yes, at two seconds.", MessagePriority::Next, reply).await?;
    assert_eq!(waiting(&t, conversation).await?, Waiting { questions: WAITING_THRESHOLD, tasks: 3, whole: false });
    ops::retire_principal(&t.alpha, "impl-sam").await?;
    let of_the_lead_alone = Waiting { questions: WAITING_THRESHOLD - 1, tasks: 3, whole: false };
    assert_eq!(waiting(&t, conversation).await?, of_the_lead_alone);
    Ok(())
}

/// For a reader who names no person nothing waits, as in the view, which says so in its first line,
/// and the counts are not whole; the tasks are counted as for anyone.
#[tokio::test]
async fn the_counts_for_a_reader_who_names_no_person_are_not_whole() -> Result<()> {
    let t = two().await?;
    ops::post_message(&t.alpha, t.lead, "Is the retry capped?", MessagePriority::Next, asking(t.tester)).await?;
    t.assigned("Name the page", false, false).await?;
    let one_of_each = Waiting { questions: 1, tasks: 1, whole: true };
    assert_eq!(counts_of_the_view(&t.alpha, Reader::Identity("tester")).await?, one_of_each);
    let nobody = Reader::Identity("nobody");
    assert_eq!(counts_of_the_view(&t.alpha, nobody).await?, Waiting { questions: 0, whole: false, ..one_of_each });
    let said =
        "no person is named nobody in any project fwd holds, so nothing here waits on you and nothing can be answered.";
    assert_eq!(view(&t.alpha, nobody).await?["lines"], json!([said]));
    Ok(())
}

/// Read through the graph of a project the node holds no record of, the view and its counts are both
/// refused, though the session's principals in the other projects hold what could be shown: what
/// the principals of that project hold would be missing without a word.
#[tokio::test]
async fn neither_the_view_nor_its_counts_are_read_through_a_project_the_node_holds_no_record_of() -> Result<()> {
    let t = two().await?;
    t.assigned("Name the page", false, false).await?;
    let gone = ProjectRecord { record: EntityId::random(), uuid: uuid::Uuid::new_v4(), name: "gone".into() };
    let (through_it, tester) = (t.alpha.graph_of_project(&gone), Reader::Identity("tester"));
    let view = session_view::read(&through_it, "s1", tester).await.expect_err("the view of a project not held");
    assert!(view.is::<JoinedProjectNotHeld>(), "{view:#}");
    let counts = session_view::waiting(&through_it, "s1", tester).await.expect_err("counts of a project not held");
    assert!(counts.is::<JoinedProjectNotHeld>(), "{counts:#}");
    Ok(())
}

/// A record a text cites, as a writer that left a field out stores one: by a component of the name
/// fwd's record is read by, with fewer properties.
mod sparse {
    use ankurah::{Component, Ref};
    use fwd_core::model::Project;
    use serde::{Deserialize, Serialize};

    /// A place in the code that names no file.
    #[derive(Component, Debug, Clone, Serialize, Deserialize)]
    #[component(no_ffi)]
    pub struct CodeAnchor {
        pub project: Ref<Project>,
    }
}

/// A session of another issuer is counted as any, by its key alone and by its full id. Its key alone
/// names no one session once another issuer's agent is bound under it too: nothing is counted then,
/// and the counts say that they are not whole, where each session's own, by its full id, are. The
/// counts of a key nobody is bound under are whole: no session is left out of them.
#[tokio::test]
async fn a_key_of_several_sessions_counts_nothing_and_is_not_whole_and_each_full_id_counts_its_own() -> Result<()> {
    let t = two().await?;
    let tester = Reader::Identity("tester");
    let counts = async |name: &str| session_view::waiting(&t.alpha, name, tester).await;
    let of = |questions, tasks, whole| Waiting { questions, tasks, whole };
    let holding = async |handle: &str, subject: &str, tasks: usize| {
        let role = Some(AgentRole::Lead);
        let lead = ops::add_principal(&t.alpha, handle, role, None, None, None, Some(subject)).await?;
        ops::post_message(&t.alpha, lead, "Is the retry capped?", MessagePriority::Next, asking(t.tester)).await?;
        for n in 0..tasks {
            let spec = CreateTask { title: format!("{handle}'s task {n}"), ..Default::default() };
            let task = ops::create_task(&t.alpha, t.tester, spec).await?;
            ops::assign(&t.alpha, t.tester, task, Some(lead)).await?;
        }
        Ok::<_, anyhow::Error>(())
    };
    assert_eq!(counts("s7").await?, of(0, 0, true));
    holding("lead-zed", "zed9:s7/main", 2).await?;
    for name in ["s7", "zed9:s7"] {
        assert_eq!(counts(name).await?, of(1, 2, true), "{name}");
    }
    holding("lead-yak", "yak3:s7/s7", 1).await?;
    assert_eq!(counts("s7").await?, of(0, 0, false));
    assert_eq!(counts("zed9:s7").await?, of(1, 2, true));
    assert_eq!(counts("yak3:s7").await?, of(1, 1, true));
    Ok(())
}

/// The counts read what bears on them and not the whole view: where a question cites a record that
/// does not read, one written by hand since fwd refuses to post it, the view, which names what its
/// texts cite, fails, and the counts are given, whole.
#[tokio::test]
async fn the_counts_are_given_where_a_record_only_the_view_reads_does_not_read() -> Result<()> {
    let t = two().await?;
    let trx = t.node.begin();
    let cited = trx.create(&sparse::CodeAnchor { project: t.alpha.project() }).await?.id();
    let words = format!("Is [[{}]] the place?", cited.to_base64());
    let (placement, said, written, routing) = message::by_hand(t.alpha.project(), t.lead, 1, &words);
    let routing = MessageRouting { context: Json::new(json!({"to": t.tester.to_base64()})), ..routing };
    trx.create(&(placement, said, written, routing)).await?;
    trx.commit().await?;
    let tester = Reader::Identity("tester");
    let failed = session_view::read(&t.alpha, "s1", tester).await.expect_err("the view names what it cites");
    assert!(is_of_a_field(&failed), "{failed:#}");
    let counts = session_view::waiting(&t.alpha, "s1", tester).await?;
    assert_eq!(counts, Waiting { questions: 1, tasks: 0, whole: true });
    Ok(())
}
