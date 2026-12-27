//! What the view listens to: the live reads that cover what the document is made from.

use super::*;

/// What the view listens to: the projects, the records of the conversation the view was asked for
/// by, which say the session it belongs to, every project's principals of the session, each
/// principal's working set, the thread of each question that asks the person, answered or not, the
/// intentions assigned to the principal of the session's own thread, each of those intentions, one
/// that could not be read included, with the relations that join its quotations to it, and each
/// record they join. Asked for by the key of a session some conversation is recorded for, it
/// listens to no conversation's records. The task a question is about is listened to where fwd
/// holds it, which is read from a node, in crates/fwd-core/tests/session_view/; one fwd cannot
/// find gives nothing to listen to. The tasks of the session's retired principals are listened to
/// as one read, those of a principal that left nothing on hold among them, and a retired
/// principal's working set is not. The comments on each task on hold are listened to, one that a
/// retired principal left among them, whether or not the task is shown as a row, and those on no
/// other task.
#[test]
fn the_live_reads_cover_what_the_document_is_made_from() {
    let mut about_a_task = ask(11, by(to(30)), 0);
    about_a_task.about = Some(id(98));
    let asked = vec![ask(10, by(to(1)), 0), about_a_task];
    let assigned = vec![on_hold(41, "waits for the review", ""), task(42, TaskStatus::InProgress, "", 0)];
    let unread = Section { unreadable: vec![id(43)], ..section(SectionKind::Assigned, assigned) };
    let sections = vec![section(SectionKind::YouAsked, asked), unread];
    let lead = Holding { hold_reasons_read_of: vec![id(41), id(43)], ..holding(20, "lead-sam", "main", sections, 0) };
    let mut view = held(vec![lead], person(&[id(10)]));
    view.assigned = vec![id(50), id(51)];
    view.quoted = vec![id(60)];
    let left = vec![section(SectionKind::Assigned, vec![on_hold(40, "waits for the merge", "")])];
    view.left_on_hold = vec![Holding {
        sections: left,
        hold_reasons_read_of: vec![id(40)],
        ..holding(70, "impl-done", "a2", Vec::new(), 0)
    }];
    view.retired = BTreeSet::from([id(70), id(71)]);
    let session = |n| LiveRead::SessionPrincipals { project: project(n), session: "s1".into() };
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
        LiveRead::CommentsOnTask(id(40)),
        LiveRead::CommentsOnTask(id(41)),
        LiveRead::CommentsOnTask(id(43)),
        LiveRead::Unread { project: project(0), principal: id(20) },
        LiveRead::AnswersTo(id(10)),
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
