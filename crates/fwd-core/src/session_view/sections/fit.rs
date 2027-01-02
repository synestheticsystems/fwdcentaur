//! The document as the pane beside the chat takes it. The pane reads what `fwd session view` prints
//! line by line, so the document it is given is kept well under 100,000 characters: past a budget,
//! rows are left out, from what concerns the person least, and each section that lost rows says how
//! many it shows of how many it holds. That is a guard, not how a long list is met: a session that
//! holds more than it should is told so by count, whatever is left out (`threshold`). Every other
//! string is capped where it is made (`text`), and an agent's heading goes with the last of
//! its rows, so the budget holds whatever the records hold. The companion view makes its document in
//! the page and has no such line to keep short, so it shows all of it ([`Held::document`]).

use super::{List, ListKind};
use crate::session_view::{Document, Held};

/// The most bytes a document takes, as it is printed. Bytes are never fewer than characters, so it
/// bounds those too.
const BUDGET: usize = 70_000;

/// The sections by how soon each loses rows, what concerns the person least first: the
/// memories, then the backlog, the tasks on hold, what waits on others, the active tasks, and, last
/// of what the session's principals hold, what waits on the person. The session's active intentions
/// lose rows only once nothing else has any. A section that is not here is never cut.
const LEAST_CONCERN_FIRST: [ListKind; 7] = [
    ListKind::Memories,
    ListKind::Backlog,
    ListKind::OnHold,
    ListKind::WaitsOnOthers,
    ListKind::ActiveTasks,
    ListKind::WaitsOnYou,
    ListKind::ActiveIntentions,
];

impl Held {
    /// [`Held::document`] cut to the size the pane takes, as `fwd session view` prints it.
    pub fn document_for_pane(&self, page: &str) -> Document {
        let mut document = self.document(page);
        cut_to_budget(&mut document);
        document
    }
}

impl List {
    /// Whether rows were left out of it.
    pub(in crate::session_view) fn is_cut(&self) -> bool {
        self.shown < self.of
    }
}

/// Leaves rows out of `document` until it takes [`BUDGET`] bytes or fewer, each from the section
/// that concerns the person least of those with any left, and no more of them than must go in that
/// order. Each section that lost rows says how many it shows of how many it holds, before anything
/// else said of it.
fn cut_to_budget(document: &mut Document) {
    let mut printed = json_len(document);
    for section in LEAST_CONCERN_FIRST {
        if printed <= BUDGET {
            return;
        }
        let Some(list) = document.sections.iter_mut().find(|s| s.section == section) else { continue };
        if section == ListKind::WaitsOnYou {
            leave_out_questions(list, &mut printed);
        } else {
            leave_out_last_rows(list, &mut printed);
        }
        if list.is_cut() {
            list.lines.insert(0, cut_line(list));
        }
    }
}

/// Leaves rows out of `list` from its end, the last agent's first where it is divided by agent,
/// while the document, `printed` bytes long, is past the budget. An agent's heading goes with the
/// last of its rows.
fn leave_out_last_rows(list: &mut List, printed: &mut usize) {
    while *printed > BUDGET {
        let freed = match list.agents.last_mut() {
            Some(agent) => {
                let row = take_last(&mut agent.records);
                let heading = if agent.records.is_empty() { take_last(&mut list.agents) } else { None };
                row.map(|row| row + heading.unwrap_or(0))
            }
            None => take_last(&mut list.records),
        };
        let Some(freed) = freed else { return };
        count_one_out(list, freed, printed);
    }
}

/// Leaves questions out of `waiting`, what waits on the person in its order, by priority and then
/// the oldest first, while the document, `printed` bytes long, is past the budget: the least urgent
/// priority first, and of a priority the oldest first. The oldest question is the likeliest to be
/// dead, and one an agent asks today must not go unseen behind it.
fn leave_out_questions(waiting: &mut List, printed: &mut usize) {
    while *printed > BUDGET {
        let Some(least_urgent) = waiting.records.last().map(|row| row.priority) else { return };
        let oldest = waiting.records.partition_point(|row| row.priority != least_urgent);
        let mut kept_from = oldest;
        while *printed > BUDGET && kept_from < waiting.records.len() {
            let freed = json_len(&waiting.records[kept_from]) + usize::from(waiting.shown > 1);
            count_one_out(waiting, freed, printed);
            kept_from += 1;
        }
        waiting.records.drain(oldest..kept_from);
    }
}

/// Takes the last of `from` out and gives how many bytes that frees in the printed document, those
/// of the comma beside it among them; none where there is nothing to take.
fn take_last<T: serde::Serialize>(from: &mut Vec<T>) -> Option<usize> {
    let last = from.pop()?;
    Some(json_len(&last) + usize::from(!from.is_empty()))
}

/// Counts one row of `list` as left out, which frees `freed` bytes of the document's `printed` and
/// changes what `list` says of how many it shows.
fn count_one_out(list: &mut List, freed: usize, printed: &mut usize) {
    let said = count_len(list);
    list.shown -= 1;
    *printed = *printed + count_len(list) - said - freed;
}

/// How many bytes `list` takes to say how many rows it shows: the number, and, once it is cut, the
/// line that says so ([`cut_line`]), which [`cut_to_budget`] has yet to put before its others.
fn count_len(list: &List) -> usize {
    let line = if list.is_cut() { json_len(&cut_line(list)) + usize::from(!list.lines.is_empty()) } else { 0 };
    json_len(&list.shown) + line
}

/// What `list` says of the rows left out of it: how many it shows of how many it holds, and, of
/// what waits on the person while any of it is shown, which go first ([`leave_out_questions`]).
fn cut_line(list: &List) -> String {
    let shown = format!("{} of {} shown", list.shown, list.of);
    match list.section {
        ListKind::WaitsOnYou if list.shown > 0 => {
            format!("{shown}: the least urgent are left out first, then the oldest.")
        }
        _ => format!("{shown}."),
    }
}

/// How many bytes `value` takes as the document writes it.
fn json_len(value: &impl serde::Serialize) -> usize {
    serde_json::to_string(value).expect("the view's document always serializes: its keys are strings").len()
}

#[cfg(test)]
mod tests {
    use super::super::{AgentWork, Row, RowAge, RowKind};
    use super::*;
    use crate::model::MessagePriority;
    use crate::session_view::TITLE;
    use ankurah::EntityId;

    fn id(n: usize) -> EntityId {
        let mut bytes = [0; 32];
        bytes[..8].copy_from_slice(&n.to_le_bytes());
        EntityId::from_bytes(bytes)
    }

    fn row(n: usize) -> Row {
        Row {
            id: id(n),
            kind: RowKind::Task,
            title: format!("Task {n}"),
            title_is_cut: false,
            priority: None,
            about: None,
            agent: None,
            hold_reason: None,
            tags: Vec::new(),
            age: Some(RowAge { active_hours: n, last_use: "2026-11-13T21:52:49Z".into() }),
            lines: vec!["word ".repeat(250)],
            attribution: None,
            holders: None,
            path: None,
            actions: Vec::new(),
        }
    }

    fn list(section: ListKind, rows: usize) -> List {
        section.list(Vec::new(), (0..rows).map(row).collect())
    }

    /// The active tasks of `agents` agents, each with `rows` rows of its own, under a name of 200
    /// characters.
    fn active_tasks_of(agents: usize, rows: usize) -> List {
        let work = |agent| AgentWork {
            id: id(agent),
            title: "x".repeat(200),
            tags: Vec::new(),
            records: (agent * rows..(agent + 1) * rows).map(row).collect(),
        };
        List {
            shown: agents * rows,
            of: agents * rows,
            agents: (0..agents).map(work).collect(),
            ..list(ListKind::ActiveTasks, 0)
        }
    }

    /// `whole`, a section that shows all it holds, as it stands with its first `shown` rows alone,
    /// each agent's name over those of them that are the agent's.
    fn first_of(whole: &List, shown: usize) -> List {
        let mut left = shown;
        let mut cut = List { shown, ..whole.clone() };
        cut.records.truncate(left);
        for agent in &mut cut.agents {
            agent.records.truncate(left);
            left -= agent.records.len();
        }
        cut.agents.retain(|agent| !agent.records.is_empty());
        cut.lines = vec![format!("{shown} of {} shown.", whole.of)];
        cut
    }

    fn document(sections: Vec<List>) -> Document {
        let page = Some("http://127.0.0.1:1/".into());
        Document { title: TITLE.into(), page, companion: None, lines: Vec::new(), sections }
    }

    fn printed_len(document: &Document) -> usize {
        serde_json::to_string(document).unwrap().len()
    }

    /// Past the budget rows go from the section that concerns the person least, from its end but for
    /// what waits on the person (below), and no more of them than must: with one more row the
    /// document would pass the budget. The section that lost some keeps its first rows, and one
    /// that lost all of them stays, each saying how many it shows of how many it holds; one that
    /// lost none says nothing.
    #[test]
    fn past_the_budget_the_active_tasks_and_what_waits_on_others_lose_as_many_rows_as_must_from_their_ends() {
        // What waits on the person takes about three quarters of the budget, so that the rest holds
        // some of one more section, not all of it.
        let [waits, active, others] =
            [ListKind::WaitsOnYou, ListKind::ActiveTasks, ListKind::WaitsOnOthers].map(|section| list(section, 32));
        let mut cut = document(vec![waits.clone(), active.clone(), others.clone()]);
        cut_to_budget(&mut cut);
        let kept = cut.sections[1].shown;
        assert!(kept > 0 && kept < 32, "{kept}");
        let left = |active_rows| document(vec![waits.clone(), first_of(&active, active_rows), first_of(&others, 0)]);
        assert_eq!(cut, left(kept));
        assert!(printed_len(&cut) <= BUDGET && printed_len(&left(kept + 1)) > BUDGET, "{kept} of the active tasks");
    }

    /// No more rows go than must: a document that takes the budget to the byte once some rows of a
    /// section are gone loses just those, whatever the rest of the section then says of them and
    /// however many digits that takes; a byte longer, it loses one more. So where the last question
    /// goes, which leaves the section little to say, every active intention stays. The active tasks
    /// are cut the same, divided by agent or not.
    #[test]
    fn a_cut_that_leaves_the_document_at_the_budget_to_the_byte_takes_no_row_more() {
        let intentions = list(ListKind::ActiveIntentions, 20);
        let before = "Said of it before the cut.".to_string();
        let questions = List { lines: vec![before.clone()], ..list(ListKind::WaitsOnYou, 12) };
        let newest_questions = |shown: usize| {
            let rule = if shown > 0 { ": the least urgent are left out first, then the oldest" } else { "" };
            let lines = vec![format!("{shown} of 12 shown{rule}."), before.clone()];
            List { shown, lines, records: questions.records[12 - shown..].to_vec(), ..questions.clone() }
        };
        let (tasks, divided) = (list(ListKind::ActiveTasks, 12), active_tasks_of(4, 3));
        for shown in 0..12 {
            for (whole, left) in [
                (&questions, newest_questions(shown)),
                (&tasks, first_of(&tasks, shown)),
                (&divided, first_of(&divided, shown)),
            ] {
                let cut_titled = |title: &str| {
                    let mut cut = document(vec![intentions.clone(), whole.clone()]);
                    cut.title = title.into();
                    cut_to_budget(&mut cut);
                    cut
                };
                let mut left = document(vec![intentions.clone(), left]);
                left.title = "x".repeat(left.title.len() + BUDGET - printed_len(&left));
                let case = format!("{shown} of 12, {:?}, {} agents", whole.section, whole.agents.len());
                assert_eq!(cut_titled(&left.title), left, "{case}");
                let a_byte_longer = cut_titled(&format!("{}x", left.title));
                assert!(printed_len(&a_byte_longer) <= BUDGET, "a byte longer than {case}");
            }
        }
    }

    /// What a section cut short says of it is counted against the budget with the rows, so that a
    /// document of any size is within it once it is cut: here one after another, each a few bytes
    /// longer than the last, over the length of a whole row.
    #[test]
    fn what_a_section_says_of_its_cut_is_counted_with_its_rows_whatever_size_the_document_is() {
        let short = |n| Row { lines: Vec::new(), ..row(n) };
        let rows = List { records: (0..400).map(short).collect(), ..list(ListKind::WaitsOnYou, 400) };
        for longer_by in (0..json_len(&short(0))).step_by(8) {
            let title = "x".repeat(longer_by);
            let mut cut = Document { title, ..document(vec![rows.clone()]) };
            assert!(printed_len(&cut) > BUDGET);
            cut_to_budget(&mut cut);
            assert!(printed_len(&cut) <= BUDGET, "longer by {longer_by}: {} bytes", printed_len(&cut));
        }
    }

    /// What waits on the person loses its least urgent questions first, and within a priority the
    /// oldest, so that of the last priority the cut reaches the newest are kept; those that stay
    /// keep their order, and the section says by which rule the others went. No more go than must
    /// here either.
    #[test]
    fn what_waits_on_the_person_keeps_the_most_urgent_and_the_newest_of_the_last_priority_kept() {
        let by_priority = [MessagePriority::Now, MessagePriority::Next, MessagePriority::Later];
        let question = |n: usize| Row { priority: Some(by_priority[n / 30]), ..row(n) };
        let whole = ListKind::WaitsOnYou.list(Vec::new(), (0..90).map(question).collect());
        // Its first thirty, the blockers, and the last of its second thirty.
        let keeping = |shown: usize| {
            let kept = whole.records[..30].iter().chain(&whole.records[90 - shown..60]);
            let said = format!("{shown} of 90 shown: the least urgent are left out first, then the oldest.");
            document(vec![List { shown, lines: vec![said], records: kept.cloned().collect(), ..whole.clone() }])
        };
        let mut cut = document(vec![whole.clone()]);
        cut_to_budget(&mut cut);
        let shown = cut.sections[0].shown;
        assert!(shown > 30 && shown < 60, "every blocker, and some of those wanted next: {shown}");
        assert_eq!(cut, keeping(shown));
        assert!(printed_len(&cut) <= BUDGET && printed_len(&keeping(shown + 1)) > BUDGET, "{shown} of 90");
    }

    /// A section the cut leaves nothing of keeps its place and says how many it holds, what waits on
    /// the person too, which then says nothing of which went first.
    #[test]
    fn a_section_the_cut_empties_stays_and_says_that_none_of_it_is_shown() {
        let mut cut = document(vec![list(ListKind::ActiveIntentions, 60), list(ListKind::WaitsOnYou, 5)]);
        cut_to_budget(&mut cut);
        let waits = &cut.sections[1];
        assert_eq!((waits.section, waits.shown, waits.of), (ListKind::WaitsOnYou, 0, 5));
        assert_eq!((waits.records.len(), &waits.lines[..]), (0, &["0 of 5 shown.".to_string()][..]));
    }

    /// The sections lose their rows in one order: the memories, then the backlog, the tasks on
    /// hold, what waits on others, the active tasks, what waits on the person, and last the
    /// session's active intentions. Whatever the document's size, a section has lost a row only
    /// once every section that concerns the person less is empty, and as the document grows each is
    /// cut in its turn.
    #[test]
    fn a_section_loses_rows_only_once_every_one_that_concerns_the_person_less_is_empty() {
        let as_they_stand = [
            ListKind::ActiveIntentions,
            ListKind::WaitsOnYou,
            ListKind::ActiveTasks,
            ListKind::Backlog,
            ListKind::OnHold,
            ListKind::WaitsOnOthers,
            ListKind::Memories,
        ];
        // By how soon each is cut, by its place in the document.
        let cut_first = [6, 3, 4, 5, 2, 1, 0];
        let mut cut_into = [false; 7];
        for rows in (6..=60).step_by(2) {
            let mut doc = document(as_they_stand.map(|section| list(section, rows)).into());
            cut_to_budget(&mut doc);
            assert!(printed_len(&doc) <= BUDGET, "{rows} rows a section");
            let shown: Vec<usize> = cut_first.iter().map(|&at| doc.sections[at].shown).collect();
            for (later, &kept) in shown.iter().enumerate() {
                let emptied_before = shown[..later].iter().all(|&earlier| earlier == 0);
                assert!(kept == rows || emptied_before, "{rows} rows a section, in the order of the cut: {shown:?}");
                cut_into[later] |= kept < rows;
            }
        }
        assert_eq!(cut_into, [true; 7], "which sections a cut reached, in its order");
    }

    /// Where the active tasks are divided by agent, the last agent's rows go before the first's,
    /// each agent's from its end, and an agent's name goes with the last of its rows, so that no
    /// name stands over nothing and the names of however many agents keep the document within the
    /// budget. No more go than must here either.
    #[test]
    fn an_agents_name_goes_with_the_last_of_its_rows_and_the_last_agents_go_first() {
        let whole = active_tasks_of(3, 30);
        let mut cut = document(vec![whole.clone()]);
        cut_to_budget(&mut cut);
        let kept = cut.sections[0].shown;
        assert!(kept > 30 && kept < 60, "the third agent's all, then some of the second's: {kept}");
        assert_eq!(cut, document(vec![first_of(&whole, kept)]));
        assert!(printed_len(&cut) <= BUDGET);
        assert!(printed_len(&document(vec![first_of(&whole, kept + 1)])) > BUDGET, "{kept} of the active tasks");

        let mut names = document(vec![active_tasks_of(400, 1)]);
        cut_to_budget(&mut names);
        assert!(printed_len(&names) <= BUDGET);
        let active = &names.sections[0];
        assert!(active.shown > 0 && active.agents.len() == active.shown, "{} of 400", active.shown);
    }

    /// Within the budget nothing is left out, and nothing is said.
    #[test]
    fn within_the_budget_nothing_is_left_out() {
        let mut doc = document(vec![list(ListKind::WaitsOnYou, 3), active_tasks_of(2, 1)]);
        let before = doc.clone();
        cut_to_budget(&mut doc);
        assert_eq!(doc, before);
    }
}
