//! The box by which a control on a task's panel takes a name: whom to assign the task to
//! (`assignee.rs`), or which scope to add it to (`task_scopes.rs`). The name may be an id from
//! before a renumbering, which the page asks the daemon about, so what the box is taken for is
//! known only once the daemon has answered. Meanwhile the person may type on, close the box or take
//! it again, and the header's `as` may change.
//!
//! The daemon's answer is for the box as it stood when it was taken ([`NameBox::take`]). Typed in,
//! closed or taken again since, the box leaves the answer behind, though it holds the same name
//! again: that name is taken when its writer takes it. An answer that still stands moves the task
//! as whoever the page acted as when the box was taken ([`NameBox::answered`]).
//!
//! Leaving the panel takes nothing back: a box is taken as the person clicks away from it too, and
//! that click may be on another task, which removes the panel before the daemon has answered. The
//! move is made all the same, and a refusal that has no box left to show it is logged.
//!
//! The box closes as the move begins, so a name whose move then fails has no box to stay in. It shows
//! apart, after the control, with why, to be read and sent again, until the person dismisses it
//! (`thread/unsent.rs`): it is never put in a box opened since, which is for another name. A move that
//! failed may have been made all the same, where the connection to the daemon dropped while it was
//! written; why it failed then says so.
//!
//! The person may be back on the task before the answer is, with a new panel and a new box there. Where
//! a move takes the place of the one before, as an assignment does, the boxes of one task share a count
//! of the task's changes across its panels ([`TaskChanges`]), so that a name taken in the new box, an
//! assignee seen there, or an unassignment made there leaves the answer for the old one behind, and an
//! earlier name is never set over a later choice. A box opened there, typed in or closed takes nothing
//! back that was taken before it, and neither does an earlier move of the control's own that shows only
//! then ([`NameBox::close_for_own_move`]). Where moves add up, as the scopes a task is added to do, the
//! boxes share nothing.
//!
//! The pickers of the new-task form go by another rule (`new_task.rs`): an answer there is for the
//! name the box holds, whoever typed it when, since it writes nothing and only fills in the form.

use crate::thread::unsent::Apart;
use ankurah::EntityId;
use leptos::prelude::*;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError, Weak};

/// The box of one control: `Copy` handles, which the control's elements and callbacks share.
#[derive(Clone, Copy)]
pub struct NameBox {
    /// Whether the box is open, in place of the button that opens it.
    open: RwSignal<bool>,
    /// What is typed in it.
    typed: RwSignal<String>,
    /// Why the name last taken was refused, until the box is typed in or closed. The box holds that name
    /// to be mended, unless a move of the control's own closed it before the refusal came.
    refused_name: RwSignal<Option<String>>,
    /// Why the control's last move failed, where it was one the box had no part in, such as taking the
    /// task out of a scope: how it ended says nothing of the name in the box.
    failed_move: RwSignal<Option<String>>,
    /// The names taken from the box whose move failed, each with why.
    unsent: Apart,
    /// By these an answer knows whether it still stands. A taking shares them, which the control's
    /// panel would otherwise take with it when it is left.
    changes: StoredValue<Changes>,
}

/// The counts that tell whether an answer for the box still stands ([`Taken::stands`]).
#[derive(Clone, Default)]
struct Changes {
    /// How many times the box was typed in or closed.
    of_box: Arc<AtomicU64>,
    /// How many times a name was taken in the box or the box closed for a change of the task
    /// ([`NameBox::close`]), in this box and in those it shares the count with ([`TaskChanges`]).
    of_task: Arc<AtomicU64>,
}

impl Changes {
    /// What the two stand at, the box's first.
    fn now(&self) -> [u64; 2] {
        [&self.of_box, &self.of_task].map(|count| count.load(Ordering::Relaxed))
    }
}

/// What one control's panels share of each task, which outlives the task's panel: a task's is kept while
/// a panel of the task is on the page or an answer or a write for one is to come.
pub struct SharedByTask<T>(Mutex<BTreeMap<EntityId, Weak<T>>>);

/// The counts of the tasks' changes that one control's boxes share.
pub type TaskChanges = SharedByTask<AtomicU64>;

impl<T: Default> SharedByTask<T> {
    pub const fn new() -> SharedByTask<T> {
        SharedByTask(Mutex::new(BTreeMap::new()))
    }

    /// What is shared of `task`: what its panels, their answers and their writes hold, else a new one.
    pub fn of(&self, task: EntityId) -> Arc<T> {
        let mut by_task = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        by_task.retain(|_, shared| shared.strong_count() > 0);
        if let Some(shared) = by_task.get(&task).and_then(Weak::upgrade) {
            return shared;
        }
        let shared = Arc::default();
        by_task.insert(task, Arc::downgrade(&shared));
        shared
    }
}

/// The box as it stood when it was taken: what was typed in it, and who takes it. Whose move it is
/// comes back out with the answer alone ([`NameBox::answered`]).
pub struct Taken {
    text: String,
    by: EntityId,
    /// The box's counts, and what they stood at when the box was taken.
    changes: Changes,
    changes_then: [u64; 2],
}

impl Taken {
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Whether the box was neither typed in nor closed since, whether or not it is still on the page,
    /// and no box of its task, this one or another, was taken with a name in it or closed for a change
    /// of the task.
    fn stands(&self) -> bool {
        self.changes.now() == self.changes_then
    }
}

/// The move a taking of the box comes to: principal `by` moves the task to `record`, the one `name`,
/// as it was typed in the box, names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NamedMove {
    pub by: EntityId,
    pub record: EntityId,
    pub name: String,
}

impl NameBox {
    /// Closed, with nothing typed, and sharing no count with another box.
    pub fn new() -> NameBox {
        NameBox::counting(Arc::default())
    }

    /// Closed, with nothing typed, for a control on `task`'s panel whose boxes share a count of the
    /// task's changes in `changes`. Making it is no change: a name taken in an earlier panel still
    /// stands.
    pub fn of_task(task: EntityId, changes: &TaskChanges) -> NameBox {
        NameBox::counting(changes.of(task))
    }

    fn counting(of_task: Arc<AtomicU64>) -> NameBox {
        NameBox {
            open: RwSignal::new(false),
            typed: RwSignal::new(String::new()),
            refused_name: RwSignal::new(None),
            failed_move: RwSignal::new(None),
            unsent: Apart::new(),
            changes: StoredValue::new(Changes { of_task, ..Changes::default() }),
        }
    }

    /// Whether the box is open; the closure asking runs again when that changes.
    pub fn is_open(self) -> bool {
        self.open.get()
    }

    /// What is typed in the box; the closure asking runs again when that changes.
    pub fn typed(self) -> String {
        self.typed.get()
    }

    /// Whether the box holds no name, for an event's callback.
    pub fn is_blank(self) -> bool {
        self.typed.with_untracked(|typed| typed.trim().is_empty())
    }

    /// Why the name last taken was refused, then why the control's last move failed where no name was
    /// taken for it, of which the control says each after itself; the closure asking runs again when
    /// either changes.
    pub fn failures(self) -> Vec<String> {
        [self.refused_name.get(), self.failed_move.get()].into_iter().flatten().collect()
    }

    /// The names whose move failed, each with why and a button that dismisses it, for after the control.
    pub fn unsent_names(self) -> impl IntoView {
        self.unsent.view()
    }

    pub fn open(self) {
        self.open.set(true);
    }

    /// The person types: the box holds `text` now.
    pub fn type_in(self, text: String) {
        self.typed.set(text);
        self.box_changed();
        self.refused_name.set(None);
        self.failed_move.set(None);
    }

    /// Closes the box, empty, for a change of the task that no name taken before, in this box or in
    /// another of the task's, is to be set over, such as a new assignee or an unassignment. Why
    /// the box's name was refused goes with the name, and why the last move failed stays.
    pub fn close(self) {
        self.task_changed();
        self.empty();
    }

    /// Closes the box, empty, for a move of the control's own that shows only now. The person may have
    /// taken another name meanwhile, the later choice, whose answer still stands; so this counts as no
    /// change of the box or of the task.
    pub fn close_for_own_move(self) {
        self.clear();
    }

    /// Closes the box, empty, and says no more of any failure: the person is done with it all, but for a
    /// name whose move failed, which is dismissed by itself. A name taken in another of the task's boxes
    /// still stands.
    pub fn dismiss(self) {
        self.empty();
        self.failed_move.set(None);
    }

    /// Closes the box, empty, which is no change of a box that is closed already: one that closed for a
    /// move of the control's own is told that it was left as the browser takes it away.
    fn empty(self) {
        if self.open.get_untracked() {
            self.box_changed();
        }
        self.clear();
    }

    fn clear(self) {
        self.open.set(false);
        self.typed.set(String::new());
        self.refused_name.set(None);
    }

    /// Takes the box as it stands, for `by`, the principal the page acts as now. Where it holds a name,
    /// no name taken earlier whose answer is still to come stands any longer, in this box or in another
    /// of the task's; taken blank it comes to no move, and a name taken in another still stands.
    pub fn take(self, by: EntityId) -> Taken {
        if !self.is_blank() {
            self.task_changed();
        }
        let changes = self.changes.get_value();
        let changes_then = changes.now();
        Taken { text: self.typed.get_untracked(), by, changes, changes_then }
    }

    /// The daemon has answered for the name `taken` from the box, which names `named`: a record,
    /// none where the box was blank, or no record, and why. Nothing comes of it where it no longer
    /// stands ([`Taken::stands`]). Else a refusal is said, and leaves the name to mend where the box
    /// still holds it, and anything else closes the box, if it is still on the page. Gives the move to
    /// make, if any.
    #[must_use = "the move is the caller's to make"]
    pub fn answered(self, taken: Taken, named: Result<Option<EntityId>, String>) -> Option<NamedMove> {
        if !taken.stands() {
            return None;
        }
        match named {
            Ok(named) => {
                if !self.changes.is_disposed() {
                    self.dismiss();
                }
                Some(NamedMove { by: taken.by, record: named?, name: taken.text })
            }
            Err(why) => {
                say_or_log(self.refused_name, Some(why));
                None
            }
        }
    }

    /// A move of the control's ended: the one that `name`, taken from the box, came to, or for none one
    /// the box had no part in. Where it failed, why stands with the name, or is said by itself for none;
    /// nothing more is said of the last such move. Why a name still in the box was refused stands.
    pub fn moved(self, name: Option<String>, moved: Result<(), String>) {
        let failed = match (name, moved.err()) {
            (Some(name), Some(why)) if self.changes.is_disposed() => Some(format!("`{name}`: {why}")),
            (Some(name), Some(why)) => self.unsent.put_back(None, name, why),
            (_, why) => why,
        };
        say_or_log(self.failed_move, failed);
    }

    fn box_changed(self) {
        self.changes.with_value(|changes| changes.of_box.fetch_add(1, Ordering::Relaxed));
    }

    fn task_changed(self) {
        self.changes.with_value(|changes| changes.of_task.fetch_add(1, Ordering::Relaxed));
    }
}

/// Has the control say in `failure` why a name was refused or a move failed, or nothing more there; logs
/// it where the control is gone from the page.
fn say_or_log(failure: RwSignal<Option<String>>, why: Option<String>) {
    if let Some(unsaid) = failure.try_set(why).flatten() {
        tracing::warn!("a name was refused or a move failed once its control was gone from the page: {unsaid}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(n: u8) -> EntityId {
        EntityId::from_bytes([n; 32])
    }

    /// Whom the page acts as when the box is taken, and the record the name typed in it names.
    const ME: u8 = 1;
    const NAMED: u8 = 9;

    /// The move that `docs`, taken from a box by principal `by`, comes to.
    fn docs_moved_by(by: u8) -> Option<NamedMove> {
        Some(NamedMove { by: id(by), record: id(NAMED), name: "docs".into() })
    }

    /// An open box that holds `docs`, taken by [`ME`].
    fn taken() -> (NameBox, Taken) {
        taken_in(NameBox::new())
    }

    fn taken_in(name_box: NameBox) -> (NameBox, Taken) {
        name_box.open();
        name_box.type_in("docs".into());
        let taken = name_box.take(id(ME));
        assert_eq!(taken.text(), "docs");
        (name_box, taken)
    }

    /// What the box shows: whether it is open, what it holds, and why its name was refused or the last
    /// move failed.
    fn shown(name_box: NameBox) -> (bool, String, Vec<String>) {
        (name_box.is_open(), name_box.typed(), name_box.failures())
    }

    /// What the control shows of the names whose move failed.
    fn unsent_names(name_box: NameBox) -> String {
        view! { <div>{name_box.unsent_names()}</div> }.to_html()
    }

    #[test]
    fn an_answer_for_a_box_left_as_it_was_moves_the_task_as_whoever_took_it() {
        let owner = Owner::new();
        owner.set();
        let (name_box, taken) = taken();
        assert_eq!(name_box.answered(taken, Ok(Some(id(NAMED)))), docs_moved_by(ME));
        assert_eq!(shown(name_box), (false, String::new(), vec![]), "and closes the box");
    }

    /// The buttons beside the lozenges, which unassign the task and take a scope off, move it with no
    /// name typed: the control says why such a move failed until a later one is made.
    #[test]
    fn why_a_move_by_the_button_beside_a_lozenge_failed_is_said_until_a_later_move_is_made() {
        let owner = Owner::new();
        owner.set();
        let name_box = NameBox::new();
        let none = unsent_names(name_box);
        name_box.moved(None, Err("the daemon is away".into()));
        assert_eq!(shown(name_box), (false, String::new(), vec!["the daemon is away".into()]));
        assert_eq!(unsent_names(name_box), none, "no name was typed for it");
        name_box.moved(None, Ok(()));
        assert!(name_box.failures().is_empty());
    }

    /// The box closes as a move begins, whose write then fails. The name stands apart with why, whatever
    /// becomes of the box and of other moves, and a second one that fails stands beside it.
    #[test]
    fn a_name_whose_move_failed_stands_apart_with_why_and_is_neither_dropped_nor_put_in_the_box() {
        let owner = Owner::new();
        owner.set();
        let (name_box, taken) = taken();
        let named_move = name_box.answered(taken, Ok(Some(id(NAMED)))).expect("the move");
        name_box.open();
        name_box.moved(Some(named_move.name), Err("the daemon is away".into()));
        assert_eq!(shown(name_box), (true, String::new(), vec![]), "the box opened since is for another name");
        let docs = unsent_names(name_box);
        assert!(docs.contains(">docs<") && docs.contains(">the daemon is away<"), "{docs}");
        name_box.type_in("web".into());
        name_box.dismiss();
        name_box.close();
        name_box.moved(None, Ok(()));
        name_box.moved(Some("api".into()), Ok(()));
        assert_eq!(unsent_names(name_box), docs);
        name_box.moved(Some("web".into()), Err("the daemon is away".into()));
        let both = unsent_names(name_box);
        assert!(both.contains(">docs<") && both.contains(">web<"), "{both}");
    }

    #[test]
    fn a_blank_box_closes_and_a_refused_name_stays_to_be_mended_beside_why() {
        let owner = Owner::new();
        owner.set();
        let (name_box, refused) = taken();
        assert_eq!(name_box.answered(refused, Err("no scope has that name".into())), None);
        assert_eq!(shown(name_box), (true, "docs".into(), vec!["no scope has that name".into()]));
        assert!(!name_box.is_blank());
        name_box.type_in("  ".into());
        assert_eq!(shown(name_box), (true, "  ".into(), vec![]), "typing on, the person has read why");
        assert!(name_box.is_blank());
        let blank = name_box.take(id(ME));
        assert_eq!(name_box.answered(blank, Ok(None)), None);
        assert_eq!(shown(name_box), (false, String::new(), vec![]));
    }

    /// The control makes moves the box has no part in, as taking the task out of one scope while a
    /// refused name for another waits to be mended: how such a move ends is said beside why the
    /// name was refused, and never in its place.
    #[test]
    fn why_the_name_in_the_box_was_refused_stands_however_another_move_of_the_controls_ends() {
        let owner = Owner::new();
        owner.set();
        let (name_box, refused) = taken();
        let why = || "no scope has that name".to_string();
        assert_eq!(name_box.answered(refused, Err(why())), None);
        name_box.moved(None, Ok(()));
        assert_eq!(shown(name_box), (true, "docs".into(), vec![why()]), "the task taken out of a scope");
        name_box.moved(None, Err("the daemon is away".into()));
        assert_eq!(shown(name_box), (true, "docs".into(), vec![why(), "the daemon is away".into()]));
        // A new assignee closes the box: why its name was refused goes with the name, and why the
        // last move failed stays. Closed by the person, it says neither.
        name_box.close();
        assert_eq!(shown(name_box), (false, String::new(), vec!["the daemon is away".into()]));
        name_box.dismiss();
        assert_eq!(shown(name_box), (false, String::new(), vec![]));
    }

    /// What a person does while the daemon is asked leaves its answer behind, whatever it is: no
    /// move is made, and the box is as the person left it.
    #[test]
    fn an_answer_is_left_behind_where_the_box_was_typed_in_or_closed_meanwhile() {
        let owner = Owner::new();
        owner.set();
        type Does = fn(NameBox);
        let meanwhile: [(&str, Does); 5] = [
            ("types on", |b| b.type_in("docs for the web".into())),
            ("types the same name again", |b| {
                b.type_in("doc".into());
                b.type_in("docs".into());
            }),
            ("sees a new assignee close the box", NameBox::close),
            ("closes the box", NameBox::dismiss),
            ("closes it, opens it and types the same name", |b| {
                b.dismiss();
                b.open();
                b.type_in("docs".into());
            }),
        ];
        for (what, does) in meanwhile {
            for answer in [Ok(Some(id(NAMED))), Ok(None), Err("no scope has that name".to_string())] {
                let (name_box, taken) = taken();
                does(name_box);
                let left = shown(name_box);
                assert_eq!(name_box.answered(taken, answer.clone()), None, "the person {what}: {answer:?}");
                assert_eq!(shown(name_box), left, "the person {what}: {answer:?}");
            }
        }
    }

    /// Enter pressed twice, the header's `as` changed between: the move is made once, by whoever
    /// the page acted as at the second, whichever answer arrives first.
    #[test]
    fn a_box_taken_twice_is_moved_once_by_whoever_took_it_last() {
        let owner = Owner::new();
        owner.set();
        let by_the_second = docs_moved_by(2);
        for first_arrives_first in [true, false] {
            let (name_box, first) = taken();
            let second = name_box.take(id(2));
            let named = || Ok(Some(id(NAMED)));
            if first_arrives_first {
                assert_eq!(name_box.answered(first, named()), None);
                assert_eq!(shown(name_box), (true, "docs".into(), vec![]), "the box waits for the second");
                assert_eq!(name_box.answered(second, named()), by_the_second);
            } else {
                assert_eq!(name_box.answered(second, named()), by_the_second);
                assert_eq!(name_box.answered(first, named()), None);
            }
        }
    }

    /// A person types the start of an id and clicks another task, which takes the box and removes its
    /// panel before the daemon has answered: they took nothing back, so the move is made.
    #[test]
    fn a_name_whose_panel_is_left_while_the_daemon_is_asked_still_moves_the_task() {
        let owner = Owner::new();
        owner.set();
        let (name_box, taken) = taken();
        owner.cleanup();
        let answered = name_box.answered(taken, Ok(Some(id(NAMED))));
        assert_eq!(answered, docs_moved_by(ME), "the panel was left with its box as it was taken");
    }

    /// The control's earlier move shows while the daemon is asked about a later name, and the box, which
    /// holds that name, closes. The browser may then tell the box, as it goes, that it was changed and
    /// left; it holds nothing by then, and the later name still moves the task, or is said to be refused.
    #[test]
    fn a_name_is_answered_as_ever_though_the_controls_own_earlier_move_closed_its_box() {
        let owner = Owner::new();
        owner.set();
        let named_move = docs_moved_by(ME);
        let why = || "no principal has that name".to_string();
        for (answer, moves, says) in [(Ok(Some(id(NAMED))), named_move, vec![]), (Err(why()), None, vec![why()])] {
            let (name_box, taken) = taken();
            name_box.close_for_own_move();
            assert_eq!(shown(name_box), (false, String::new(), vec![]));
            let blank = name_box.take(id(ME));
            name_box.dismiss();
            assert_eq!(name_box.answered(blank, Ok(None)), None);
            assert_eq!(name_box.answered(taken, answer), moves);
            assert_eq!(shown(name_box), (false, String::new(), says));
        }
    }

    /// What the person did to the box before leaving its panel counts once the panel is gone as it did
    /// before: a name taken back moves nothing, and one taken twice moves the task once.
    #[test]
    fn a_name_closed_or_taken_again_before_its_panel_is_left_moves_nothing() {
        let named = || Ok(Some(id(NAMED)));
        let owner = Owner::new();
        owner.set();
        let (name_box, closed) = taken();
        name_box.dismiss();
        let (twice, first) = taken();
        let second = twice.take(id(2));
        owner.cleanup();
        assert_eq!(name_box.answered(closed, named()), None, "closed by the person");
        assert_eq!(twice.answered(first, named()), None, "taken again since");
        assert_eq!(twice.answered(second, named()), docs_moved_by(2));
    }

    /// A person types the start of an id, leaves the task's panel before the daemon has answered, comes
    /// back and takes the box there for another name. Whichever answer arrives first, and though the
    /// new panel is left too, the later name alone moves the task; a box of another task has no part in
    /// it.
    #[test]
    fn a_name_taken_in_a_panel_that_is_gone_moves_nothing_once_a_later_panels_box_is_taken() {
        let changes = TaskChanges::new();
        let named = || Ok(Some(id(NAMED)));
        for first_arrives_first in [true, false] {
            let gone = Owner::new();
            let (left, first) = gone.with(|| taken_in(NameBox::of_task(id(5), &changes)));
            let (other, others) = gone.with(|| taken_in(NameBox::of_task(id(6), &changes)));
            gone.cleanup();
            let back = Owner::new();
            let (again, _) = back.with(|| taken_in(NameBox::of_task(id(5), &changes)));
            let second = again.take(id(2));
            back.cleanup();
            let by_the_second = docs_moved_by(2);
            if first_arrives_first {
                assert_eq!(left.answered(first, named()), None, "an earlier name over a later one");
                assert_eq!(again.answered(second, named()), by_the_second);
            } else {
                assert_eq!(again.answered(second, named()), by_the_second);
                assert_eq!(left.answered(first, named()), None, "an earlier name over a later one");
            }
            assert!(other.answered(others, named()).is_some(), "another task's box");
        }
        changes.of(id(7));
        assert_eq!(changes.0.lock().unwrap().len(), 1, "a count goes with the last that holds it");
    }

    /// Coming back to the task is no change of its box: a name taken before still moves the task where
    /// no name was taken there since.
    #[test]
    fn a_name_taken_in_a_panel_that_is_gone_still_moves_the_task_its_panel_is_opened_on_again() {
        let changes = TaskChanges::new();
        let gone = Owner::new();
        let (left, taken) = gone.with(|| taken_in(NameBox::of_task(id(5), &changes)));
        gone.cleanup();
        let back = Owner::new();
        let again = back.with(|| NameBox::of_task(id(5), &changes));
        again.open();
        assert_eq!(left.answered(taken, Ok(Some(id(NAMED)))), docs_moved_by(ME));
        assert_eq!(shown(again), (true, String::new(), vec![]), "the box there is as the person left it");
    }

    /// What a person does in the box there and takes back assigns nobody, so the name taken before still
    /// moves the task: a box opened and closed, one typed in and closed, and one taken blank.
    #[test]
    fn a_name_taken_in_a_panel_that_is_gone_still_moves_the_task_where_a_later_box_took_no_name() {
        type Does = fn(NameBox);
        let there: [(&str, Does); 4] = [
            ("opens it and clicks away", NameBox::dismiss),
            ("types in it", |b| b.type_in("web".into())),
            ("types in it and presses Escape", |b| {
                b.type_in("web".into());
                b.dismiss();
            }),
            ("presses Enter in it blank", |b| {
                let blank = b.take(id(ME));
                assert_eq!(b.answered(blank, Ok(None)), None);
            }),
        ];
        for (what, does) in there {
            let changes = TaskChanges::new();
            let gone = Owner::new();
            let (left, taken) = gone.with(|| taken_in(NameBox::of_task(id(5), &changes)));
            gone.cleanup();
            let back = Owner::new();
            let again = back.with(|| NameBox::of_task(id(5), &changes));
            again.open();
            does(again);
            assert_eq!(left.answered(taken, Ok(Some(id(NAMED)))), docs_moved_by(ME), "the person {what}");
        }
    }

    /// The box there closes for a new assignee, whom an earlier name is not set over, though nobody is
    /// assigned any more once its answer comes.
    #[test]
    fn a_name_taken_in_a_panel_that_is_gone_moves_nothing_once_a_later_panel_sees_a_new_assignee() {
        let changes = TaskChanges::new();
        let gone = Owner::new();
        let (left, taken) = gone.with(|| taken_in(NameBox::of_task(id(5), &changes)));
        gone.cleanup();
        let back = Owner::new();
        let again = back.with(|| NameBox::of_task(id(5), &changes));
        again.close();
        assert_eq!(left.answered(taken, Ok(Some(id(NAMED)))), None);
    }

    /// Keeps the messages of the warnings logged on the thread it is the subscriber of.
    #[derive(Clone, Default)]
    struct Warnings(Arc<Mutex<Vec<String>>>);

    impl Warnings {
        /// The messages of the warnings that `does` logs.
        fn of(does: impl FnOnce()) -> Vec<String> {
            let warnings = Warnings::default();
            tracing::subscriber::with_default(warnings.clone(), does);
            let logged = warnings.0.lock().unwrap();
            logged.clone()
        }
    }

    impl tracing::field::Visit for Warnings {
        fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
            if field.name() == "message" {
                self.0.lock().unwrap().push(format!("{value:?}"));
            }
        }
    }

    impl tracing::Subscriber for Warnings {
        fn enabled(&self, metadata: &tracing::Metadata<'_>) -> bool {
            *metadata.level() == tracing::Level::WARN
        }
        fn event(&self, event: &tracing::Event<'_>) {
            event.record(&mut self.clone());
        }
        fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
            tracing::span::Id::from_u64(1)
        }
        fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}
        fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
        fn enter(&self, _: &tracing::span::Id) {}
        fn exit(&self, _: &tracing::span::Id) {}
    }

    /// Once the panel is gone nothing on the page says why a name was refused or a move failed, so each
    /// is logged, once, with the name whose move failed, which stands nowhere else by then. A name taken
    /// back or a move that was made leaves nothing to log, and neither does what the control says.
    #[test]
    fn a_failure_is_logged_only_once_the_panel_that_would_say_it_is_gone() {
        let no_scope = || Err("no scope has that name".to_string());
        let away = || Err("the daemon is away".to_string());
        let owner = Owner::new();
        owner.set();
        let (name_box, refused) = taken();
        let said = Warnings::of(|| {
            assert_eq!(name_box.answered(refused, no_scope()), None);
            name_box.moved(Some("docs".into()), away());
            name_box.moved(None, away());
        });
        assert_eq!(said, [""; 0], "the control says each");
        assert_eq!(name_box.failures(), ["no scope has that name", "the daemon is away"]);

        let ((_, refused), (_, named), (dismissed, taken_back)) = (taken(), taken(), taken());
        dismissed.dismiss();
        owner.cleanup();
        let logged =
            |why: &str| [format!("a name was refused or a move failed once its control was gone from the page: {why}")];
        let refused = Warnings::of(|| assert_eq!(name_box.answered(refused, no_scope()), None));
        assert_eq!(refused, logged("no scope has that name"));
        assert_eq!(Warnings::of(|| name_box.moved(None, away())), logged("the daemon is away"));
        let lost = Warnings::of(|| name_box.moved(Some("docs".into()), away()));
        assert_eq!(lost, logged("`docs`: the daemon is away"), "a name whose move failed");
        let unrefused = Warnings::of(|| {
            assert!(name_box.answered(named, Ok(Some(id(NAMED)))).is_some());
            name_box.moved(Some("docs".into()), Ok(()));
            assert_eq!(dismissed.answered(taken_back, no_scope()), None);
        });
        assert_eq!(unrefused, [""; 0], "a move made, and a name taken back");
    }
}
