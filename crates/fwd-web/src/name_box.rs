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
//! The pickers of the new-task form go by another rule (`new_task.rs`): an answer there is for the
//! name the box holds, whoever typed it when, since it writes nothing and only fills in the form.

use ankurah::EntityId;
use leptos::prelude::*;

/// The box of one control: `Copy` handles, which the control's elements and callbacks share.
#[derive(Clone, Copy)]
pub struct NameBox {
    /// Whether the box is open, in place of the button that opens it.
    open: RwSignal<bool>,
    /// What is typed in it.
    typed: RwSignal<String>,
    /// Why the name the box holds was refused, for as long as it holds that name.
    refused_name: RwSignal<Option<String>>,
    /// Why the control's last move was refused, which may be one the box had no part in, such as
    /// taking the task out of a scope: how it ended says nothing of the name in the box.
    refused_move: RwSignal<Option<String>>,
    /// How many times the box was typed in, closed or taken: by it an answer knows whether the box
    /// is as it was when it was taken.
    changes: StoredValue<u64>,
}

/// The box as it stood when it was taken: what was typed in it, and who takes it. Whose move it is
/// comes back out with the answer alone ([`NameBox::answered`]).
pub struct Taken {
    text: String,
    by: Option<EntityId>,
    changes: u64,
}

impl Taken {
    pub fn text(&self) -> &str {
        &self.text
    }
}

/// The move a taking of the box comes to: principal `by` moves the task to `record`, the one the
/// name in the box names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NamedMove {
    pub by: EntityId,
    pub record: EntityId,
}

impl NameBox {
    /// Closed, with nothing typed.
    pub fn new() -> NameBox {
        NameBox {
            open: RwSignal::new(false),
            typed: RwSignal::new(String::new()),
            refused_name: RwSignal::new(None),
            refused_move: RwSignal::new(None),
            changes: StoredValue::new(0),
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

    /// Why the name in the box was refused, then why the control's last move was, of which the
    /// control says each after itself; the closure asking runs again when either changes.
    pub fn refusals(self) -> Vec<String> {
        [self.refused_name.get(), self.refused_move.get()].into_iter().flatten().collect()
    }

    pub fn open(self) {
        self.open.set(true);
    }

    /// The person types: the box holds `text` now.
    pub fn type_in(self, text: String) {
        self.typed.set(text);
        self.changed();
        self.refused_name.set(None);
        self.refused_move.set(None);
    }

    /// Closes the box, empty, with why its name was refused, and leaves standing why the last move
    /// was.
    pub fn close(self) {
        self.open.set(false);
        self.typed.set(String::new());
        self.changed();
        self.refused_name.set(None);
    }

    /// Closes the box, empty, and says no more of any refusal: the person is done with it all.
    pub fn dismiss(self) {
        self.close();
        self.refused_move.set(None);
    }

    /// Takes the box as it stands, for `by`, the principal the page acts as now. An earlier taking
    /// whose answer is still to come no longer stands.
    pub fn take(self, by: Option<EntityId>) -> Taken {
        self.changed();
        Taken { text: self.typed.get_untracked(), by, changes: self.changes.get_value() }
    }

    /// The daemon has answered for the name `taken` from the box, which names `named`: a record,
    /// none where the box was blank, or no record, and why. Nothing comes of it where the box was
    /// typed in, closed or taken again since, or is gone from the page. Else a refusal is said and
    /// leaves the name to mend, and anything else closes the box. Gives the move to make, if any.
    #[must_use = "the move is the caller's to make"]
    pub fn answered(self, taken: Taken, named: Result<Option<EntityId>, String>) -> Option<NamedMove> {
        if self.changes.try_get_value() != Some(taken.changes) {
            return None;
        }
        match named {
            Ok(named) => {
                self.dismiss();
                Some(NamedMove { by: taken.by?, record: named? })
            }
            Err(why) => {
                self.refused_name.set(Some(why));
                None
            }
        }
    }

    /// A move of the control's ended: why it was refused, or nothing more of the last move's
    /// refusal. Why a name still in the box was refused stands. The page may be gone by then.
    pub fn moved(self, moved: Result<(), String>) {
        self.refused_move.try_set(moved.err());
    }

    fn changed(self) {
        self.changes.update_value(|changes| *changes += 1);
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

    /// An open box that holds `docs`, taken by [`ME`].
    fn taken() -> (NameBox, Taken) {
        let name_box = NameBox::new();
        name_box.open();
        name_box.type_in("docs".into());
        let taken = name_box.take(Some(id(ME)));
        assert_eq!(taken.text(), "docs");
        (name_box, taken)
    }

    /// What the box shows: whether it is open, what it holds, and why its name or the last move was
    /// refused.
    fn shown(name_box: NameBox) -> (bool, String, Vec<String>) {
        (name_box.is_open(), name_box.typed(), name_box.refusals())
    }

    #[test]
    fn an_answer_for_a_box_left_as_it_was_moves_the_task_as_whoever_took_it() {
        let owner = Owner::new();
        owner.set();
        let (name_box, taken) = taken();
        assert_eq!(name_box.answered(taken, Ok(Some(id(NAMED)))), Some(NamedMove { by: id(ME), record: id(NAMED) }));
        assert_eq!(shown(name_box), (false, String::new(), vec![]), "and closes the box");
        // The write that makes the move may be refused itself, and a later one is not.
        name_box.moved(Err("the daemon is away".into()));
        assert_eq!(shown(name_box), (false, String::new(), vec!["the daemon is away".into()]));
        name_box.moved(Ok(()));
        assert!(name_box.refusals().is_empty());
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
        let blank = name_box.take(Some(id(ME)));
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
        name_box.moved(Ok(()));
        assert_eq!(shown(name_box), (true, "docs".into(), vec![why()]), "the task taken out of a scope");
        name_box.moved(Err("the daemon is away".into()));
        assert_eq!(shown(name_box), (true, "docs".into(), vec![why(), "the daemon is away".into()]));
        // A new assignee closes the box: why its name was refused goes with the name, and why the
        // last move was refused stays. Closed by the person, it says neither.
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
        let by_the_second = Some(NamedMove { by: id(2), record: id(NAMED) });
        for first_arrives_first in [true, false] {
            let (name_box, first) = taken();
            let second = name_box.take(Some(id(2)));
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

    #[test]
    fn an_answer_that_arrives_once_the_page_is_gone_does_nothing() {
        let owner = Owner::new();
        owner.set();
        let (name_box, taken) = taken();
        owner.cleanup();
        assert_eq!(name_box.answered(taken, Ok(Some(id(NAMED)))), None);
        name_box.moved(Err("the daemon is away".into()));
    }
}
