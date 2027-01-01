//! What the view listens to: the live reads that cover what the document is made from.

use super::*;

/// What the view listens to: the projects, the records of the conversation the view was asked for
/// by, which say the session it belongs to, every project's principals of the session, each
/// principal's working set, the threads of the questions that ask the person, answered or not, as one
/// read, the intentions assigned to the principal of the session's own thread, each of those
/// intentions, one that could not be read included, with the relations that join its quotations to it,
/// and each record they join. Asked for by the key of a session some conversation is recorded for, it
/// listens to no conversation's records. The task a question is about is listened to where fwd
/// holds it, which is read from a node, in crates/fwd-core/tests/session_view/; one fwd cannot
/// find gives nothing to listen to. The tasks of the session's retired principals are listened to
/// as one read, those of a principal that left nothing on hold among them, and a retired
/// principal's working set is not. What is attached to the session's principals, active and retired
/// together, is listened to as one read too. The comments on each task on hold are listened to, one
/// that a retired principal left among them, whether or not the task is shown as a row, and those
/// on no other task.
#[test]
fn the_live_reads_cover_what_the_document_is_made_from() {
    let mut about_a_task = ask(11, by(to(30)), 0);
    about_a_task.about = Some(id(98));
    let asked = vec![ask(10, by(to(1)), 0), about_a_task, ask(13, by(to(1)), 0)];
    let assigned = vec![on_hold(41, "waits for the review", ""), task(42, TaskStatus::InProgress, "", 0)];
    let unread = Section { unreadable: vec![id(43)], ..section(SectionKind::Assigned, assigned) };
    let sections = vec![section(SectionKind::YouAsked, asked), unread];
    let lead = Holding { hold_reasons_read_of: vec![id(41), id(43)], ..holding(20, "lead-sam", "main", sections) };
    let mut view = held(vec![lead], person(&[id(10)]));
    view.assigned = vec![id(50), id(51)];
    view.quoted = vec![id(60)];
    let left = vec![section(SectionKind::Assigned, vec![on_hold(40, "waits for the merge", "")])];
    view.records.left_on_hold = vec![Holding {
        sections: left,
        hold_reasons_read_of: vec![id(40)],
        ..holding(70, "impl-done", "a2", Vec::new())
    }];
    view.records.retired = BTreeSet::from([id(70), id(71)]);
    let [subjects] = &view.session.listened[..] else { panic!("one: {:?}", view.session) };
    let session = |n| LiveRead::SessionPrincipals { project: project(n), subjects: subjects.clone() };
    let expected = BTreeSet::from([
        LiveRead::Projects,
        LiveRead::AnySessionConversation,
        session(0),
        session(1),
        session(2),
        LiveRead::QuestionsTo(id(20)),
        LiveRead::QuestionsBy(id(20)),
        LiveRead::QuestionsByName { project: project(0), handle: "lead-sam".into(), of_no_one: false },
        LiveRead::TasksAssignedTo(id(20)),
        LiveRead::TasksAssignedToAny(BTreeSet::from([id(70), id(71)])),
        LiveRead::MemoriesAttachedToAny(BTreeSet::from([id(20), id(70), id(71)])),
        LiveRead::CommentsOnTask(id(40)),
        LiveRead::CommentsOnTask(id(41)),
        LiveRead::CommentsOnTask(id(43)),
        LiveRead::AnswersToAny(BTreeSet::from([id(10), id(13)])),
        LiveRead::IntentionsAssignedTo(id(20)),
        LiveRead::AssignedIntention(id(50)),
        LiveRead::AssignedIntention(id(51)),
        LiveRead::QuotationsOf(id(50)),
        LiveRead::QuotationsOf(id(51)),
        LiveRead::Quotation(id(60)),
    ]);
    assert_eq!(view.live_reads(), expected);
    view.conversation_records = None;
    let of_a_conversation =
        |read: &LiveRead| matches!(read, LiveRead::SessionOfConversation(_) | LiveRead::AnySessionConversation);
    assert!(!view.live_reads().iter().any(of_a_conversation));
}

/// A session none of whose agents asked the person anything listens to no thread.
#[test]
fn a_session_that_asked_the_person_nothing_listens_to_no_thread() {
    let asked = vec![section(SectionKind::YouAsked, vec![ask(11, by(to(30)), 0)])];
    let view = held(vec![holding(20, "lead-sam", "main", asked)], person(&[]));
    assert!(!view.live_reads().iter().any(|read| matches!(read, LiveRead::AnswersToAny(_))));
}

/// The attachments of memories to the session's principals are one live read whatever the number of
/// the principals, so that a session gains none with each subagent it starts; a session no
/// principal is bound to has none.
#[test]
fn the_attachments_of_all_the_sessions_principals_are_one_live_read_whatever_their_number() {
    let attached = |view: &Held| -> Vec<LiveRead> {
        let of_memories = |read: &LiveRead| matches!(read, LiveRead::MemoriesAttachedToAny(_));
        view.live_reads().into_iter().filter(of_memories).collect()
    };
    assert_eq!(attached(&held(Vec::new(), person(&[]))), []);
    let subagents = (30..60).map(|n| holding(n, "impl-sam", &format!("a{n}"), Vec::new()));
    let mut view = held(subagents.collect(), person(&[]));
    view.records.retired = (60..90).map(id).collect();
    assert_eq!(attached(&view), [LiveRead::MemoriesAttachedToAny((30..90).map(id).collect())]);
}
