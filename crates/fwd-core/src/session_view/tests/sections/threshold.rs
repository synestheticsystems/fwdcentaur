//! When a session holds more than it should: which sections are over, at what count, and what they
//! say its agents must do. The number is pinned in one test; every other follows
//! [`WAITING_THRESHOLD`].

use super::*;

/// What Waiting On You says over the threshold, and what the backlog and the tasks on hold say,
/// where the session has both and where it has one of them.
const REVIEW_THE_QUESTIONS: &str = "Agents must review these, then drop what they can or pause until you answer.";
const REVIEW_BOTH_LISTS: &str = "Agents must review both lists and close the tasks nobody will do.";
const REVIEW_THIS_LIST: &str = "Agents must review this list and close the tasks nobody will do.";

/// What one principal holds, by ids from `first` on: `questions` that wait on the person, and
/// tasks: `active` in progress, `open`, and `parked` on hold.
fn holds(first: u8, questions: usize, active: usize, open: usize, parked: usize) -> Vec<Section> {
    let mut ids = first..;
    let mut next = || ids.next().expect("an id for each");
    let asked = (0..questions).map(|_| ask(next(), by(to(1)), 0)).collect();
    let mut tasks: Vec<Record> = (0..active).map(|_| task(next(), TaskStatus::InProgress, "", 0)).collect();
    tasks.extend((0..open).map(|_| task(next(), TaskStatus::Open, "", 0)));
    tasks.extend((0..parked).map(|_| on_hold(next(), "waits", "")));
    vec![section(SectionKind::YouAsked, asked), section(SectionKind::Assigned, tasks)]
}

/// The document of a session whose one agent holds those.
fn one_agent(questions: usize, active: usize, open: usize, parked: usize) -> Document {
    held(vec![holding(200, "lead-sam", "main", holds(0, questions, active, open, parked))], person(&[])).document(PAGE)
}

/// The sections of `document` that are over, each with what it says. One that is not says nothing,
/// and every section gives the threshold.
fn over(document: &Document) -> Vec<(ListKind, String)> {
    let sections = &document.sections[1..];
    for list in sections {
        assert_eq!((list.threshold, list.over), (WAITING_THRESHOLD, !list.lines.is_empty()), "{:?}", list.section);
    }
    sections.iter().filter(|list| list.over).map(|list| (list.section, list.lines.concat())).collect()
}

/// The number itself: a session may hold seven questions that wait on the person, and seven tasks
/// nobody works on, and is over at the eighth of either.
#[test]
fn seven_are_not_over_and_eight_are() {
    let sections_over = |questions, open, parked| -> Vec<ListKind> {
        over(&one_agent(questions, 0, open, parked)).into_iter().map(|(section, _)| section).collect()
    };
    assert_eq!(sections_over(7, 4, 3), []);
    assert_eq!(sections_over(8, 4, 3), [ListKind::WaitsOnYou]);
    assert_eq!(sections_over(7, 4, 4), [ListKind::Backlog, ListKind::OnHold]);
}

/// As many questions waiting on the person as the threshold are not over it, and one more is: the
/// section then says what its agents must do, and still shows every question.
#[test]
fn what_waits_on_the_person_is_over_at_one_more_than_the_threshold() {
    assert_eq!(over(&one_agent(WAITING_THRESHOLD, 0, 0, 0)), []);
    let one_more = one_agent(WAITING_THRESHOLD + 1, 0, 0, 0);
    assert_eq!(over(&one_more), [(ListKind::WaitsOnYou, REVIEW_THE_QUESTIONS.into())]);
    let waits = one_more.section(ListKind::WaitsOnYou).expect("what waits");
    assert_eq!(
        (waits.records.len(), waits.shown, waits.of),
        (WAITING_THRESHOLD + 1, WAITING_THRESHOLD + 1, WAITING_THRESHOLD + 1)
    );
}

/// The tasks nobody works on are counted together: the backlog and the tasks on hold are both over,
/// each speaking of both lists, once the two hold one more than the threshold between them, though
/// neither does alone, and neither is while they hold as many as it. Where one of the two holds
/// them all, it alone stands and speaks of itself.
#[test]
fn the_backlog_and_the_tasks_on_hold_are_over_together_or_not_at_all() {
    assert_eq!(over(&one_agent(0, 0, WAITING_THRESHOLD - 3, 3)), []);
    let both = [ListKind::Backlog, ListKind::OnHold].map(|kind| (kind, REVIEW_BOTH_LISTS.to_string()));
    assert_eq!(over(&one_agent(0, 0, WAITING_THRESHOLD - 3, 4)), both);
    assert_eq!(over(&one_agent(0, 0, WAITING_THRESHOLD + 1, 0)), [(ListKind::Backlog, REVIEW_THIS_LIST.into())]);
    assert_eq!(over(&one_agent(0, 0, 0, WAITING_THRESHOLD + 1)), [(ListKind::OnHold, REVIEW_THIS_LIST.into())]);
}

/// The questions and the tasks nobody works on are counted apart, as many of each as the threshold
/// being over nothing; and the tasks an agent works on are counted in neither and are never over.
#[test]
fn questions_and_tasks_nobody_works_on_are_counted_apart_and_active_tasks_not_at_all() {
    assert_eq!(over(&one_agent(WAITING_THRESHOLD, WAITING_THRESHOLD + 1, 1, WAITING_THRESHOLD - 1)), []);
}

/// It is the session that is counted, not its agents or their projects: records split between two
/// agents, or between the two projects one agent works in, are over where as many of one agent in
/// one project are, though no principal holds more than the threshold.
#[test]
fn a_session_is_over_by_what_all_its_agents_hold_in_every_project() {
    let whole = one_agent(WAITING_THRESHOLD + 1, 0, WAITING_THRESHOLD, 1);
    let first = holding(200, "lead-sam", "main", holds(0, WAITING_THRESHOLD, 0, WAITING_THRESHOLD, 0));
    let of_another_agent = holding(201, "impl-sam", "a1", holds(100, 1, 0, 0, 1));
    let in_another_project =
        Holding { project: project(1), ..holding(202, "lead-ines", "main", holds(100, 1, 0, 0, 1)) };
    for rest in [of_another_agent, in_another_project] {
        let split = held(vec![first.clone(), rest], person(&[])).document(PAGE);
        assert_eq!(over(&split), over(&whole));
        assert_eq!(over(&split).len(), 3, "the questions, the backlog and the tasks on hold");
    }
}

/// A session with nothing is over nothing, whether an agent of it is there and holds nothing or
/// none was ever bound to it.
#[test]
fn a_session_that_holds_nothing_is_over_nothing() {
    let no_agent = held(Vec::new(), person(&[])).document(PAGE);
    for nothing in [one_agent(0, 0, 0, 0), no_agent] {
        let [intentions] = &nothing.sections[..] else { panic!("the active intentions alone: {nothing:?}") };
        assert_eq!((intentions.section, intentions.over), (ListKind::ActiveIntentions, false));
    }
}

/// Where every agent of the session has retired, nobody is there to review what one of them left on
/// hold: the section is over, and says nothing of what agents must do.
#[test]
fn a_session_whose_agents_have_all_retired_is_over_and_asks_nothing_of_them() {
    let mut view = held(Vec::new(), person(&[]));
    view.records.retired = BTreeSet::from([id(200)]);
    view.records.left_on_hold = vec![holding(200, "impl-done", "a1", holds(0, 0, 0, 0, WAITING_THRESHOLD + 1))];
    let document = view.document(PAGE);
    let parked = document.section(ListKind::OnHold).expect("what was left on hold");
    assert_eq!((parked.of, parked.over, &parked.lines[..]), (WAITING_THRESHOLD + 1, true, &[][..]));
}

/// The counts of `view`, which must be what its document gives: each the sum of the sections
/// counted for it, and over exactly where each of those is.
fn waiting(view: &Held) -> Waiting {
    let (waiting, document) = (view.records.waiting(&view.session.found), view.document(PAGE));
    let of = |kinds: &[ListKind]| {
        let lists: Vec<&List> = kinds.iter().filter_map(|kind| document.section(*kind)).collect();
        let over = lists.iter().any(|list| list.over);
        assert!(lists.iter().all(|list| list.over == over), "{document:?}");
        (lists.iter().map(|list| list.of).sum::<usize>(), over)
    };
    assert_eq!((waiting.questions, waiting.questions_over()), of(&[ListKind::WaitsOnYou]));
    assert_eq!((waiting.tasks, waiting.tasks_over()), of(&[ListKind::Backlog, ListKind::OnHold]));
    waiting
}

/// The two counts had without the document are those of its sections, over in the one, in the other
/// or in neither as those are: the questions every agent of the session asks the person, less one
/// the person has answered, one that asks someone else and one that asks another agent of the
/// session by its name, and every agent's tasks nobody works on, one proposed among them, with what a
/// retired one left on hold and less those in progress.
#[test]
fn the_counts_had_without_the_document_are_those_of_its_sections() {
    let view = |questions: usize, open: usize, parked: usize| {
        let mut lead = holds(0, questions, 2, open, 0);
        let of_an_agent = by(Addressee::Name("impl-sam".into()));
        lead[0].records.extend([ask(90, by(to(1)), 0), ask(91, by(to(30)), 0), ask(92, of_an_agent, 0)]);
        let mut its = holds(100, 1, 1, 1, 1);
        its[1].records.push(task(120, TaskStatus::Proposed, "", 0));
        its.push(section(SectionKind::AskedOfYou, vec![ask(92, from(200), 0)]));
        let holdings = vec![holding(200, "lead-sam", "main", lead), holding(201, "impl-sam", "a1", its)];
        let mut view = held(holdings, person(&[id(90)]));
        view.records.retired = BTreeSet::from([id(202)]);
        view.records.left_on_hold = vec![holding(202, "impl-done", "a2", holds(150, 0, 0, 0, parked))];
        view
    };
    let most = WAITING_THRESHOLD;
    assert_eq!(waiting(&view(most, 1, 1)), Waiting { questions: most + 1, tasks: 5, whole: true });
    assert_eq!(waiting(&view(1, 3, most - 5)), Waiting { questions: 2, tasks: most + 1, whole: true });
    assert_eq!(waiting(&view(most - 1, 3, most - 6)), Waiting { questions: most, tasks: most, whole: true });
    assert_eq!(waiting(&held(Vec::new(), person(&[]))), Waiting { questions: 0, tasks: 0, whole: true });
}

/// The counts are whole but where the view says it could not count everything: for a reader who names
/// no person, where their name is shared in a project, and where a task of the session's agents, a
/// retired one's among them, or a question they asked could not be read. A question asked of the
/// agents that could not be read is said too, and would be in neither count.
#[test]
fn the_counts_are_whole_but_where_the_view_says_it_could_not_count_everything() {
    let unread = |kind| vec![Section { unreadable: vec![id(40)], ..section(kind, Vec::new()) }];
    let of_the_lead = |sections| held(vec![holding(200, "lead-sam", "main", sections)], person(&[]));
    let for_reader = |person| held(vec![holding(200, "lead-sam", "main", holds(0, 1, 1, 1, 1))], person);
    let mut left = for_reader(person(&[]));
    left.records.left_on_hold = vec![holding(202, "impl-done", "a2", unread(SectionKind::Assigned))];
    let nobody = Person { handle: None, principals: BTreeMap::new(), said: Some("no one".into()), ..person(&[]) };
    let shared = Person { shared: vec![project(1)], ..person(&[]) };
    for (view, says_something, whole, which) in [
        (for_reader(person(&[])), false, true, "everything read"),
        (for_reader(nobody), true, false, "a reader who names no person"),
        (for_reader(shared), true, false, "a name two people share"),
        (of_the_lead(unread(SectionKind::Assigned)), true, false, "a task"),
        (left, true, false, "a task of a retired agent"),
        (of_the_lead(unread(SectionKind::YouAsked)), true, false, "a question they asked"),
        (of_the_lead(unread(SectionKind::AskedOfYou)), true, true, "a question asked of them"),
    ] {
        let document = view.document(PAGE);
        // The first section, the active intentions, says that there are none.
        let mut lines = document.lines.iter().chain(document.sections[1..].iter().flat_map(|list| &list.lines));
        assert_eq!((lines.next().is_some(), waiting(&view).whole), (says_something, whole), "{which}");
    }
}

/// What waits on others is not the person's to read through, and is never over.
#[test]
fn what_waits_on_others_is_never_over() {
    let asked = (0..=WAITING_THRESHOLD as u8).map(|n| ask(n, by(to(30)), 0)).collect();
    let sections = vec![section(SectionKind::YouAsked, asked)];
    let document = held(vec![holding(200, "lead-sam", "main", sections)], person(&[])).document(PAGE);
    assert_eq!(document.section(ListKind::WaitsOnOthers).expect("what waits on others").of, WAITING_THRESHOLD + 1);
    assert_eq!(over(&document), []);
}

/// The memories are never over, however many are attached to the session, and count toward nothing
/// else that is: beside as many questions and tasks nobody works on as the threshold, no section is
/// over. The section gives the threshold as every one does, and says of its rows what it says of
/// any number of them.
#[test]
fn the_memories_are_never_over_and_are_counted_with_nothing() {
    let holdings = vec![holding(20, "lead-sam", "main", holds(0, WAITING_THRESHOLD, 0, WAITING_THRESHOLD, 0))];
    let with_memories = |n: usize| {
        let memories = (100..).take(n).map(|id| memories::memory(id, &[memories::own_thread(0)])).collect();
        Held { memories, ..held(holdings.clone(), person(&[])) }.document(PAGE)
    };
    let document = with_memories(WAITING_THRESHOLD + 1);
    assert!(document.sections.iter().all(|list| !list.over), "{document:?}");
    assert_eq!(document.counted_with(ListKind::Memories).count(), 0);
    let many = document.section(ListKind::Memories).expect("the memories");
    assert_eq!((many.of, many.threshold), (WAITING_THRESHOLD + 1, WAITING_THRESHOLD));
    assert_eq!(many.lines, with_memories(1).section(ListKind::Memories).expect("the one memory").lines);
}

/// The sections counted together with one are given in the document's order, whichever of them is
/// asked for: the backlog and the tasks on hold with each other, what waits on the person with
/// itself alone, and none with a section that is never over.
#[test]
fn a_section_is_counted_with_those_that_share_its_threshold() {
    let document = one_agent(1, 1, 1, 1);
    let counted_with = |section| document.counted_with(section).map(|list| list.section).collect::<Vec<ListKind>>();
    for nobody_works_on in [ListKind::Backlog, ListKind::OnHold] {
        assert_eq!(counted_with(nobody_works_on), [ListKind::Backlog, ListKind::OnHold]);
    }
    assert_eq!(counted_with(ListKind::WaitsOnYou), [ListKind::WaitsOnYou]);
    assert_eq!(counted_with(ListKind::ActiveTasks), []);
}
