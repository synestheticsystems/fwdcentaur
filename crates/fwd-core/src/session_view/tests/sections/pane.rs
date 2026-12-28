//! The document the pane beside the chat takes: the view's, which holds everything, cut to a size,
//! and the page that Waiting On You gives where it is cut short. Which rows a cut takes is tested
//! beside it (sections/fit.rs).

use super::*;

/// The most bytes the pane's document takes as it is printed, as docs/design/cli.md gives them.
const PANE_TAKES: usize = 60_000;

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
/// and each section that lost rows says how many it holds.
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
    assert!(whole.sections[1..].iter().all(|s| s.lines.is_empty() && s.more.is_none() && s.shown == s.of));

    let cut = view.document_for_pane(PAGE);
    assert!(printed_len(&cut) <= PANE_TAKES);
    let shown = cut.sections[1].shown;
    assert_eq!(counts(&cut), [(ListKind::WaitsOnYou, shown, 80), (ListKind::ActiveTasks, 0, 1)]);
    assert!(shown > 0 && shown < 80, "{shown}");
    assert_eq!(cut.sections[1].lines, [format!("{shown} of 80 shown; the page lists them all.")]);
    assert_eq!(cut.sections[2].lines, ["0 of 1 shown; the rest are left out to keep this view short."]);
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

/// What waits on the person, cut to keep the pane's document short, gives a page only where that
/// page lists every question of it: the person's own Questions page in the one project all of them
/// are in, whichever of the session's principals asked, when each asks their principal there, by its
/// id or by their name. A question they have answered waits no longer, wherever it is. With a
/// question in another project there is no such page, nor with one that asks the principal they have
/// in another project, as one that moved to this project since does, nor where they have no
/// principal of their own; the line then says no more than that rows are left out.
#[test]
fn what_waits_on_the_person_cut_short_gives_their_questions_page_only_where_it_lists_them_all() {
    // The page and the line the pane's document gives, where alpha's principal asked the 80 long
    // questions and beta's asked `theirs`, the person having answered `answered`.
    let cut = |theirs: Record, answered: &[EntityId]| {
        let asks = |questions| vec![section(SectionKind::YouAsked, questions)];
        let in_beta = Holding { project: project(1), ..holding(21, "lead-sam", "main", asks(vec![theirs])) };
        let view = held(vec![holding(20, "lead-sam", "main", asks(long_questions(80))), in_beta], person(answered));
        let waits = view.document_for_pane(PAGE).section(ListKind::WaitsOnYou).expect("what waits").clone();
        assert!(waits.shown < waits.of, "{} of {}", waits.shown, waits.of);
        (waits.more, waits.lines.concat())
    };
    let listed_in_alpha = Some(format!("?p={}#/questions?for={}", project(0).uuid, id(1).to_base64()));
    for all_in_alpha in [ask(90, by(to(1)), 0), ask(90, by(Addressee::Name("tester".into())), 0)] {
        let (more, line) = cut(all_in_alpha, &[]);
        assert_eq!(more, listed_in_alpha);
        assert!(line.ends_with(" of 81 shown; the page lists them all."), "{line}");
    }
    assert_eq!(cut(ask(90, by(to(2)), 1), &[id(90)]).0, listed_in_alpha, "beta's one question is answered");
    for (elsewhere, why) in [
        (ask(90, by(to(2)), 1), "in beta, whose questions are on a page of their own"),
        (ask(90, by(to(2)), 0), "moved to alpha since, it asks the person's principal in beta"),
    ] {
        let (more, line) = cut(elsewhere, &[]);
        assert_eq!(more, None, "{why}");
        assert!(line.ends_with(" of 81 shown; the rest are left out to keep this view short."), "{why}: {line}");
    }

    // Every question now in gamma, where the person has no principal.
    let in_gamma = long_questions(80).into_iter().map(|r| Record { project: project(2), ..r }).collect();
    let lead = holding(20, "lead-sam", "main", vec![section(SectionKind::YouAsked, in_gamma)]);
    let view = held(vec![lead], person(&[]));
    assert_eq!(view.document_for_pane(PAGE).section(ListKind::WaitsOnYou).expect("what waits").more, None);
}
