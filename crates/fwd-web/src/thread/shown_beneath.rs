//! Which of the rows beneath a row show, by whether it is open.

use super::{Link, Model, ThreadState};
use crate::navigation;
use crate::referents::{Appearance, Level, Row};
use ankurah::EntityId;
use leptos::prelude::*;
use std::collections::HashSet;

impl ThreadState {
    /// The rows of `level` that show beneath their row: all of them while it `is_open`; closed, only those
    /// that hold what someone wrote, or stand above one that does ([`navigation::pinned`]).
    pub(super) fn shown_beneath(
        self,
        is_open: bool,
        level: &Level<EntityId, Model, Link>,
    ) -> Vec<Row<EntityId, Model, Link>> {
        if is_open {
            return level.rows.clone();
        }
        let written_in = self.written_in();
        self.appearances.with_value(|ap| {
            level.rows.iter().filter(|r| navigation::pinned(r.appearance, &written_in, ap)).cloned().collect()
        })
    }

    /// The rows that hold what someone wrote and has not sent, or a box to write it in: a reply box, the box
    /// that edits the row's own text, or a text whose write failed.
    fn written_in(self) -> HashSet<Appearance> {
        let mut rows = self.editors.get();
        self.edits.with(|edits| rows.extend(edits.keys()));
        self.unsent
            .with(|unsent| rows.extend(unsent.iter().filter(|(_, texts)| !texts.is_empty()).map(|(row, _)| row)));
        rows
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::referents::{Child, Models};

    fn id(n: u8) -> EntityId {
        EntityId::from_bytes([n; 32])
    }

    /// Message 1 has the answers 2 and 3, and message 2 the answer 4. The edit of message 4 was not written
    /// once its box had closed, so its text stands apart in the row; then the row of message 1 is closed.
    /// The row of message 2 stays, so that the text does, and goes with it once it is dismissed.
    #[test]
    fn a_closed_row_still_shows_the_one_above_a_text_that_was_not_written() {
        let owner = Owner::new();
        owner.set();
        let state = ThreadState::new(id(100));
        let beneath =
            |parent, n| state.appearances.try_update_value(|ap| ap.child(parent, Link::Replies, id(n))).unwrap();
        let first = state.appearances.try_update_value(|ap| ap.root(id(1), id(1))).unwrap();
        let row = |n| {
            let child = Child {
                id: id(n),
                models: Models::one(Model::Message),
                link: Link::Replies,
                label: String::new(),
                created: 0,
            };
            Row { appearance: beneath(first, n), child, cycle: None }
        };
        let level = Level { rows: vec![row(2), row(3)], ..Level::empty() };
        let edited = beneath(level.rows[0].appearance, 4);
        let shown = |is_open| state.shown_beneath(is_open, &level).iter().map(|r| r.child.id).collect::<Vec<_>>();

        assert_eq!(shown(false), []);
        state.put_back(edited, None, "ship it".into(), "the daemon is away".into());
        assert_eq!(shown(false), [id(2)]);
        assert_eq!(shown(true), [id(2), id(3)]);
        state.unsent.update(|unsent| unsent.values_mut().for_each(Vec::clear));
        assert_eq!(shown(false), [], "it was dismissed");
    }
}
