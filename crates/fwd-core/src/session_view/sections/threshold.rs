//! When a session holds more than it should. A long list is a debt of the session's agents, not
//! something the view arranges for (D332, "Old questions are not collapsed behind a count: a page
//! that spills over is in debt, and past a threshold the asker re-evaluates its questions or stops
//! for answers"): past [`WAITING_THRESHOLD`] the sections that hold too much are over, and say what
//! the session's agents must do, while it has any. The threshold itself leaves no row out. What the
//! pane's document leaves out to stay short is another matter, a guard on its size (`fit`), and
//! takes nothing from these counts.

use super::lists::UnreadableRecords;
use super::{List, ListKind};
use crate::session_view::{Document, HeldRecords};
use crate::subject::SessionFound;

/// The most questions that wait on the person, and the most tasks nobody works on (Backlog and On
/// Hold together), that one session should hold, the two counted apart: with one more of either it
/// is over.
pub const WAITING_THRESHOLD: usize = 7;

/// The section of the questions that wait on the person, and those of the tasks nobody works on.
const QUESTIONS: &[ListKind] = &[ListKind::WaitsOnYou];
const TASKS: &[ListKind] = &[ListKind::Backlog, ListKind::OnHold];

/// All that is counted against the threshold, the sections of each entry together. Active tasks are
/// work in hand, what waits on others is not the person's to read through, and a memory waits for
/// nobody, so none of these is ever over.
const COUNTED: [&[ListKind]; 2] = [QUESTIONS, TASKS];

/// Whether a session that holds `count` of either is over the threshold.
fn is_over(count: usize) -> bool {
    count > WAITING_THRESHOLD
}

/// The two counts of a session held against the threshold ([`crate::session_view::waiting`]),
/// whatever the pane's document leaves out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Waiting {
    /// The questions of the session's agents that wait on the person.
    pub questions: usize,
    /// The tasks nobody works on, Backlog and On Hold together, what retired agents left on hold
    /// among them.
    pub tasks: usize,
    /// Whether both counts are whole, nothing that may belong in either being left out as far as the
    /// view knows. They are not where the view says one of these in its lines:
    /// - the key the session was asked for by is several sessions', so none was read, and the counts
    ///   are of nothing;
    /// - the reader names no person, so no question is counted;
    /// - more than one person has the reader's name in a project, so what is asked of them there is
    ///   not counted;
    /// - a task assigned to the session's agents, or a question they asked, could not be read, so it
    ///   is not counted. A question asked of the session's agents would be in neither count, so one
    ///   that could not be read takes nothing from them.
    ///
    /// What is left out only lowers a count, so where the counts are not whole a session that is
    /// not over may be over all the same. A count can also be too high, and `whole` does not say
    /// so: a question waits until an answer is known to be the person's, so it is counted still
    /// where its answer's author cannot be read or is not known for the person.
    pub whole: bool,
}

impl Waiting {
    pub fn questions_over(&self) -> bool {
        is_over(self.questions)
    }

    pub fn tasks_over(&self) -> bool {
        is_over(self.tasks)
    }
}

impl HeldRecords {
    /// The two counts of these records, those of the session `found`, how many the counted sections
    /// list, and whether they are whole, by what the view's lines are made from.
    pub(in crate::session_view) fn waiting(&self, found: &SessionFound) -> Waiting {
        let listed = self.listed();
        let count = |sections: &[ListKind]| sections.iter().filter_map(|kind| listed.get(kind)).map(Vec::len).sum();
        // Every field is named, so that a new kind of unread record is weighed here too.
        let UnreadableRecords {
            // A question asked of the session's agents would be in neither count.
            asked_of_agents: _,
            assigned,
            asked_of_others,
        } = self.unreadable();
        // A session nobody is bound to holds nothing; of one of several, what it holds is not known.
        let one_session_at_most = !matches!(found, SessionFound::Several(_));
        let whole =
            one_session_at_most && self.person.lines().is_empty() && assigned.is_empty() && asked_of_others.is_empty();
        Waiting { questions: count(QUESTIONS), tasks: count(TASKS), whole }
    }
}

/// Marks those of `sections`, the whole of what a session holds, that are over the threshold. Where
/// the session `has_active_principal`, each says what its agents must do, after whatever else is
/// said of it; where it has none, nobody is there to do it.
pub(super) fn mark_over(sections: &mut [List], has_active_principal: bool) {
    for counted in COUNTED {
        let mut together: Vec<&mut List> = sections.iter_mut().filter(|list| counted.contains(&list.section)).collect();
        if !is_over(together.iter().map(|list| list.of).sum()) {
            continue;
        }
        let several = together.len() > 1;
        for list in &mut together {
            list.over = true;
            if has_active_principal {
                list.lines.push(what_agents_must_do(list.section, several).into());
            }
        }
    }
}

/// What `section`, one that is counted, says over the threshold, `several` sections being over with
/// it or it alone.
fn what_agents_must_do(section: ListKind, several: bool) -> &'static str {
    match (section, several) {
        (ListKind::WaitsOnYou, _) => "Agents must review these, then drop what they can or pause until you answer.",
        (_, true) => "Agents must review both lists and close the tasks nobody will do.",
        (_, false) => "Agents must review this list and close the tasks nobody will do.",
    }
}

impl Document {
    /// The sections of the document counted against the threshold together with `section`, itself
    /// among them, in the document's order; none where `section` is never over.
    pub fn counted_with(&self, section: ListKind) -> impl Iterator<Item = &List> {
        let together = COUNTED.into_iter().find(|kinds| kinds.contains(&section));
        self.sections.iter().filter(move |list| together.is_some_and(|kinds| kinds.contains(&list.section)))
    }
}
