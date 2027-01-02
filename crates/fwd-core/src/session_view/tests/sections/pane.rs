//! The document the pane beside the chat takes: the view's, which holds everything, cut to a size,
//! and what the cut leaves as it was, the counts of what the session holds. How many rows a cut
//! takes, and from which section, is tested beside it (sections/fit.rs).

use super::*;

/// The most bytes the pane's document takes as it is printed, as docs/design/cli.md gives them.
const PANE_TAKES: usize = 70_000;

/// `n` questions the person is asked in alpha, by their principal there, each as long as a record's
/// text is shown.
fn long_questions(n: u8) -> Vec<Record> {
    (0..n).map(|n| Record { text: Some("word ".repeat(400)), ..ask(n, by(to(1)), 0) }).collect()
}

fn printed_len(document: &Document) -> usize {
    serde_json::to_string(document).expect("a document serializes").len()
}

/// The view holds everything the session holds, however much that is, for the page to show: every
/// question and the one task its agent works on, with nothing said of rows left out. The pane's
/// document of the same session is cut to the size the pane takes, the task before any question,
/// and each section that lost rows says so before anything else said of it, and gives no other page
/// for the rest.
#[test]
fn the_document_holds_every_row_and_the_panes_is_cut_to_the_size_the_pane_takes() {
    let asked = section(SectionKind::YouAsked, long_questions(80));
    let works = section(SectionKind::Assigned, vec![task(90, TaskStatus::InProgress, "", 0)]);
    let view = held(vec![holding(20, "lead-sam", "main", vec![asked, works])], person(&[]));

    let whole = view.document(PAGE);
    assert!(printed_len(&whole) > PANE_TAKES);
    let counts = |document: &Document| -> Vec<(ListKind, usize, usize)> {
        document.sections.iter().skip(1).map(|s| (s.section, s.rows().count(), s.of)).collect()
    };
    assert_eq!(counts(&whole), [(ListKind::WaitsOnYou, 80, 80), (ListKind::ActiveTasks, 1, 1)]);
    assert!(whole.sections.iter().all(|s| !s.is_cut()));
    let [over] = &whole.sections[1].lines[..] else { panic!("80 questions are over the threshold and no more") };
    assert_eq!(whole.sections[2].lines, [""; 0]);

    let cut = view.document_for_pane(PAGE);
    assert!(printed_len(&cut) <= PANE_TAKES);
    let shown = cut.sections[1].shown;
    assert_eq!(counts(&cut), [(ListKind::WaitsOnYou, shown, 80), (ListKind::ActiveTasks, 0, 1)]);
    assert!(shown > 0 && shown < 80, "{shown}");
    let said = format!("{shown} of 80 shown: the least urgent are left out first, then the oldest.");
    assert_eq!(cut.sections[1].lines, [said.as_str(), over]);
    assert_eq!(cut.sections[2].lines, ["0 of 1 shown."]);
    let json = printed(&cut);
    assert!(
        json["sections"].as_array().expect("sections").iter().all(|s| s.get("more") == Some(&Value::Null)),
        "{json}"
    );
}

/// The address of the session's page is the same in the pane's document as in the whole one, by what the
/// session holds and not by the rows a cut leaves: here the most is a backlog in beta, and the cut leaves
/// more of the questions of alpha than of it.
#[test]
fn the_panes_document_has_the_address_of_the_whole_one_whatever_rows_the_cut_leaves() {
    let asks = vec![section(SectionKind::YouAsked, long_questions(20))];
    let open = (100..140).map(|n| task(n, TaskStatus::Open, &"word ".repeat(400), 1)).collect();
    let backlog = in_beta(holding(21, "lead-sam", "main", vec![section(SectionKind::Assigned, open)]));
    let view = held(vec![holding(20, "lead-sam", "main", asks), backlog], person(&[]));

    let (whole, cut) = (view.document(PAGE), view.document_for_pane(PAGE));
    let shown = |kind| cut.section(kind).expect("a section").shown;
    assert!(shown(ListKind::Backlog) < shown(ListKind::WaitsOnYou), "the cut leaves the most in alpha");
    assert_eq!(whole.companion, Some(format!("{PAGE}?p={}#/sessions/s1", project(1).uuid)));
    assert_eq!(cut.companion, whole.companion);
}

/// The threshold is held against what the session holds and not against the rows a cut leaves: the
/// questions are over it still where the pane is shown no more of them than it, and so are the
/// backlog and the tasks on hold where the pane is shown none.
#[test]
fn a_section_is_over_the_threshold_by_what_the_session_holds_whatever_the_pane_is_shown() {
    let waiting = |n: u8| {
        let asked = section(SectionKind::YouAsked, long_questions(n));
        let open = (100..104).map(|n| task(n, TaskStatus::Open, "", 0));
        let parked = (104..104 + WAITING_THRESHOLD as u8).map(|n| on_hold(n, "waits", ""));
        let assigned = section(SectionKind::Assigned, open.chain(parked).collect());
        held(vec![holding(20, "lead-sam", "main", vec![asked, assigned])], person(&[]))
    };
    let mut view = waiting(WAITING_THRESHOLD as u8 + 1);
    // Active intentions as long as questions, which lose rows last, leave the questions little room.
    let rows = waiting(22).document(PAGE).section(ListKind::WaitsOnYou).expect("what waits").records.clone();
    view.intentions = rows.into_iter().map(|row| IntentionRow { row, project: project(0), touched: Some(0) }).collect();
    let (whole, cut) = (view.document(PAGE), view.document_for_pane(PAGE));
    for kind in [ListKind::WaitsOnYou, ListKind::Backlog, ListKind::OnHold] {
        let [whole, cut] = [&whole, &cut].map(|document| document.section(kind).expect("a section over the threshold"));
        assert!(cut.is_cut() && cut.shown <= WAITING_THRESHOLD, "{kind:?}: {} shown", cut.shown);
        assert!(whole.over && cut.over, "{kind:?}");
        assert_eq!((cut.of, cut.lines.last()), (whole.of, whole.lines.last()), "{kind:?}");
    }
}

/// The questions a cut takes from Waiting On You are the least urgent of all the session's agents
/// asked, and of the last priority it reaches the oldest, whatever the order they were asked and
/// read in: those it leaves stand as the whole document has them. Here two agents asked them, of
/// the three priorities by turns, each agent's read newest first.
#[test]
fn questions_asked_by_turns_of_each_priority_leave_the_pane_least_urgent_first_and_then_oldest() {
    const EACH: u8 = 20;
    let urgencies = [MessagePriority::Later, MessagePriority::Now, MessagePriority::Next];
    let long = |n: u8| Record { text: Some("word ".repeat(400)), ..asked_you(n, urgencies[usize::from(n % 3)]) };
    let asks = |first: u8| vec![section(SectionKind::YouAsked, (first..3 * EACH).step_by(2).rev().map(long).collect())];
    let agents = vec![holding(200, "lead-sam", "main", asks(0)), holding(201, "impl-sam", "a1", asks(1))];
    let view = held(agents, person(&[]));
    let shown = |document: Document| -> Vec<EntityId> {
        document.section(ListKind::WaitsOnYou).expect("what waits").records.iter().map(|row| row.id).collect()
    };
    let of = |remainder: u8| (0..EACH).map(move |n| id(3 * n + remainder));
    let whole: Vec<EntityId> = of(1).chain(of(2)).chain(of(0)).collect();
    assert_eq!(shown(view.document(PAGE)), whole, "the blockers, then Soon, then Someday, each oldest first");

    let left = shown(view.document_for_pane(PAGE));
    let (blockers, soon) = (usize::from(EACH), left.len() - usize::from(EACH));
    assert!(soon > 0 && soon < blockers, "every blocker and some asked for soon: {}", left.len());
    assert_eq!(left, [&whole[..blockers], &whole[2 * blockers - soon..2 * blockers]].concat());
}

/// The blockers are counted before the section is cut to the size the pane takes, so that the person
/// is told of those they are not shown.
#[test]
fn blockers_the_panes_document_leaves_out_are_counted_still() {
    let long = |n: u8| Record { text: Some("word ".repeat(400)), ..asked_you(n, MessagePriority::Now) };
    let sections = vec![section(SectionKind::YouAsked, (0..80u8).map(long).collect())];
    let document = held(vec![holding(20, "lead-sam", "main", sections)], person(&[])).document_for_pane(PAGE);
    let waits = document.section(ListKind::WaitsOnYou).expect("what waits");
    assert!(waits.shown < 80, "{}", waits.shown);
    assert_eq!(waits.blockers, Some(80));
}

/// A session that holds no more than the pane takes gives the pane the whole document, and an agent
/// and a task with names of any length are no more than it takes.
#[test]
fn a_session_the_pane_takes_whole_gives_it_the_whole_document() {
    let enormous = "x".repeat(100_001);
    let mut long = task(17, TaskStatus::InProgress, "", 0);
    long.title = enormous.clone();
    let subagent = holding(21, &enormous, "a1", vec![section(SectionKind::Assigned, vec![long])]);
    let working = vec![section(SectionKind::Assigned, vec![task(18, TaskStatus::InProgress, "", 0)])];
    let view = held(vec![holding(20, "lead-sam", "main", working), subagent], person(&[]));
    assert_eq!(view.document_for_pane(PAGE), view.document(PAGE));
}

/// While the daemon is out of reach, or after a read that failed, the pane is given its last document
/// again: the one line that says so, however often it is said, is all that can take it past the size
/// the pane takes.
#[test]
fn the_panes_last_document_given_again_is_longer_by_no_more_than_the_line_that_says_why() {
    let asked = section(SectionKind::YouAsked, long_questions(80));
    let cut = held(vec![holding(20, "lead-sam", "main", vec![asked])], person(&[])).document_for_pane(PAGE);
    let error = anyhow!("a read that failed");
    let failed = cut.unreadable(&error);
    for (again, state) in [
        (cut.out_of_reach(), "out of reach"),
        (failed.unreadable(&error), "a second read failed"),
        (failed.out_of_reach(), "out of reach after a read that failed"),
        (cut.out_of_reach().unreadable(&error), "a read failed once the daemon answered again"),
    ] {
        assert_eq!(again.lines.len(), 1, "{state}: {:?}", again.lines);
        let without_it = Document { lines: Vec::new(), ..again };
        assert!(printed_len(&without_it) <= PANE_TAKES, "{state}: {} bytes", printed_len(&without_it));
    }
}
