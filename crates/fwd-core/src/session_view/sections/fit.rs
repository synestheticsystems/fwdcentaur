//! The document as the pane beside the chat takes it. The pane reads what `fwd session view` prints
//! line by line, so the document it is given is kept well under 100,000 characters: past a budget,
//! rows are left out, from what concerns the person least, and each section that lost rows says how
//! many it shows of how many it holds, with the page's own list of them where there is one. Every
//! other string is capped where it is made (`text`), and an agent's heading goes with the last of
//! its rows, so the budget holds whatever the records hold. The companion view makes its document in
//! the page and has no such line to keep short, so it shows all of it ([`Held::document`]).

use super::{List, ListKind};
use crate::route::{page_path, Route};
use crate::session_view::{Document, Held};
use crate::working_set::Addressee;

/// The most bytes a document takes, as it is printed. Bytes are never fewer than characters, so it
/// bounds those too.
const BUDGET: usize = 60_000;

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
        cut_to_budget(&mut document, |section| self.more(section));
        document
    }

    /// The page's own list of what the section `section` holds, where the page has one that lists
    /// all of it: of what waits on the person, their Questions page in the project every one of
    /// those questions is in, when each asks their principal there, by its id or by their name as
    /// the question wrote it, which is all that page lists: a question that moved to a project
    /// since asks the principal they have where it was asked. No page lists what a session's agents
    /// hold or what they asked others.
    fn more(&self, section: ListKind) -> Option<String> {
        if section != ListKind::WaitsOnYou {
            return None;
        }
        let (_, first, _) = self.waiting_on_the_person().next()?;
        let project = &first.project;
        let me = self.person.principal_in(project.record)?;
        let asks_me = |to: &Addressee| match to {
            Addressee::Principal(party) => party.id == me,
            Addressee::Name(name) => self.person.handle.as_ref() == Some(name),
            Addressee::NoOne => false,
        };
        if !self.waiting_on_the_person().all(|(_, r, to)| r.project.record == project.record && asks_me(to)) {
            return None;
        }
        let theirs = Route::Questions { question: None, whose: Some(me.to_base64()), scope: None };
        Some(page_path(project.uuid, &theirs))
    }
}

/// Leaves rows out of `document` until it takes [`BUDGET`] bytes or fewer, each from the end of the
/// section that concerns the person least of those with any left. Each section that lost rows says
/// how many it shows of how many, and gives `more(section)`, the page's own list of them, where
/// there is one.
fn cut_to_budget(document: &mut Document, more: impl Fn(ListKind) -> Option<String>) {
    let mut total = json_len(document);
    for section in LEAST_CONCERN_FIRST {
        if total <= BUDGET {
            return;
        }
        let Some(list) = document.sections.iter_mut().find(|s| s.section == section) else { continue };
        let more = more(section);
        // Its first cut makes a section say so, which takes no more than its line with every row
        // shown, and the comma before it, and its `more` in place of null.
        let saying_so = json_len(&cut_line(list.of, list.of, &more))
            + 1
            + more.as_ref().map_or(0, |more| json_len(more) - json_len(&()));
        while total > BUDGET {
            let Some(freed) = leave_out_last_row(list) else { break };
            if list.shown == list.of {
                total += saying_so;
            }
            list.shown -= 1;
            total -= freed;
        }
        if list.shown < list.of {
            list.lines.push(cut_line(list.shown, list.of, &more));
            list.more = more;
        }
    }
}

/// Takes the last row out of `list`, and the heading of the agent it stood under where it was the
/// agent's last, and gives how many bytes that frees in the printed document; none where the list
/// has no row.
fn leave_out_last_row(list: &mut List) -> Option<usize> {
    // What is popped, and the comma before it.
    fn popped<T: serde::Serialize>(from: &mut Vec<T>) -> Option<usize> {
        let last = from.pop()?;
        Some(json_len(&last) + usize::from(!from.is_empty()))
    }
    let Some(agent) = list.agents.last_mut() else { return popped(&mut list.records) };
    let row = popped(&mut agent.records)?;
    let heading = if agent.records.is_empty() { popped(&mut list.agents)? } else { 0 };
    Some(row + heading)
}

/// What a list that shows `shown` of its `of` rows says, given the page's list of them, `more`.
fn cut_line(shown: usize, of: usize, more: &Option<String>) -> String {
    let rest = match more {
        Some(_) => "the page lists them all",
        None => "the rest are left out to keep this view short",
    };
    format!("{shown} of {of} shown; {rest}.")
}

/// How many bytes `value` takes as the document writes it.
fn json_len(value: &impl serde::Serialize) -> usize {
    serde_json::to_string(value).expect("the view's document always serializes: its keys are strings").len()
}

#[cfg(test)]
mod tests {
    use super::super::{AgentWork, Prominence, Row, RowKind};
    use super::*;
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
            lines: vec!["word ".repeat(250)],
            attribution: None,
            holders: None,
            path: None,
            actions: Vec::new(),
        }
    }

    fn list(section: ListKind, rows: usize) -> List {
        List {
            section,
            prominence: Prominence::Secondary,
            title: String::new(),
            lines: Vec::new(),
            shown: rows,
            of: rows,
            blockers: None,
            more: None,
            records: (0..rows).map(row).collect(),
            agents: Vec::new(),
        }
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
        cut.lines = vec![format!("{shown} of {} shown; the rest are left out to keep this view short.", whole.of)];
        cut
    }

    fn document(sections: Vec<List>) -> Document {
        let page = Some("http://127.0.0.1:1/".into());
        Document { title: TITLE.into(), page, companion: None, lines: Vec::new(), sections }
    }

    fn printed_len(document: &Document) -> usize {
        serde_json::to_string(document).unwrap().len()
    }

    /// Past the budget rows go from the end of the section that concerns the person least, and no
    /// more of them than must: with one more row the document would pass the budget. The section
    /// that lost some keeps its first rows, and one that lost all of them stays, each saying how
    /// many it shows of how many it holds; one that lost none says nothing.
    #[test]
    fn past_the_budget_only_as_many_rows_go_as_must_each_from_the_end_of_its_section() {
        // What waits on the person takes about three quarters of the budget, so that the rest holds
        // some of one more section, not all of it.
        let [waits, active, others] =
            [ListKind::WaitsOnYou, ListKind::ActiveTasks, ListKind::WaitsOnOthers].map(|section| list(section, 32));
        let mut cut = document(vec![waits.clone(), active.clone(), others.clone()]);
        cut_to_budget(&mut cut, |_| None);
        let kept = cut.sections[1].shown;
        assert!(kept > 0 && kept < 32, "{kept}");
        let left = |active_rows| document(vec![waits.clone(), first_of(&active, active_rows), first_of(&others, 0)]);
        assert_eq!(cut, left(kept));
        assert!(printed_len(&cut) <= BUDGET && printed_len(&left(kept + 1)) > BUDGET, "{kept} of the active tasks");
    }

    /// What a section cut short says of it, and the page's list it gives, are counted against the
    /// budget with the rows, so that a document of any size is within it once it is cut: here one
    /// after another, each a few bytes longer than the last, over the length of a whole row.
    #[test]
    fn what_a_section_says_of_its_cut_is_counted_with_its_rows_whatever_size_the_document_is() {
        let short = |n| Row { lines: Vec::new(), ..row(n) };
        let rows = List { records: (0..400).map(short).collect(), ..list(ListKind::WaitsOnYou, 400) };
        for longer_by in (0..json_len(&short(0))).step_by(8) {
            let title = "x".repeat(longer_by);
            let mut cut = Document { title, ..document(vec![rows.clone()]) };
            assert!(printed_len(&cut) > BUDGET);
            cut_to_budget(&mut cut, |_| Some("#/questions".into()));
            assert!(printed_len(&cut) <= BUDGET, "longer by {longer_by}: {} bytes", printed_len(&cut));
        }
    }

    /// A section that lost rows says that the page lists them all, and gives the page's list, where
    /// the page has one.
    #[test]
    fn a_section_cut_short_gives_the_pages_list_of_it_where_there_is_one() {
        let mut many = document(vec![list(ListKind::WaitsOnYou, 80)]);
        cut_to_budget(&mut many, |section| (section == ListKind::WaitsOnYou).then(|| "#/questions".to_string()));
        assert!(printed_len(&many) <= BUDGET);
        let waits = &many.sections[0];
        assert!(waits.shown < 80);
        assert_eq!(waits.more.as_deref(), Some("#/questions"));
        assert_eq!(waits.lines, [format!("{} of 80 shown; the page lists them all.", waits.shown)]);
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
            cut_to_budget(&mut doc, |_| None);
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
        cut_to_budget(&mut cut, |_| None);
        let kept = cut.sections[0].shown;
        assert!(kept > 30 && kept < 60, "the third agent's all, then some of the second's: {kept}");
        assert_eq!(cut, document(vec![first_of(&whole, kept)]));
        assert!(printed_len(&cut) <= BUDGET);
        assert!(printed_len(&document(vec![first_of(&whole, kept + 1)])) > BUDGET, "{kept} of the active tasks");

        let mut names = document(vec![active_tasks_of(400, 1)]);
        cut_to_budget(&mut names, |_| None);
        assert!(printed_len(&names) <= BUDGET);
        let active = &names.sections[0];
        assert!(active.shown > 0 && active.agents.len() == active.shown, "{} of 400", active.shown);
    }

    /// Within the budget nothing is left out, and nothing is said.
    #[test]
    fn within_the_budget_nothing_is_left_out() {
        let mut doc = document(vec![list(ListKind::WaitsOnYou, 3), active_tasks_of(2, 1)]);
        let before = doc.clone();
        cut_to_budget(&mut doc, |_| Some("#/x".into()));
        assert_eq!(doc, before);
    }
}
