//! A card that opens its thread at one message, however deep beneath the card's own row it is, as a page
//! that shows a message in full does: which rows open for it, which show more rows, and what its own row
//! does once it is there.

use super::{document, Link, Model, ThreadState};
use crate::navigation;
use crate::referents::{Appearance, Level};
use ankurah::EntityId;
use leptos::prelude::*;

/// The message a card opens its thread at, wherever beneath the card's own row it is. The rows it hangs
/// under open, however deep, and show as many rows as it takes to reach it; its own row opens and scrolls
/// into sight; the keyboard's focus stays where it was. A row is opened so once, as it first arrives: what
/// the person closes stays closed. The message's reply box stands open for good, as a highlight's page has
/// its box, since the message is shown in full to be answered.
#[derive(Clone, Copy)]
pub struct OpensAt {
    pub message: EntityId,
    /// The messages it hangs under, as far as the page has read them ([`navigation::way_up`]).
    pub under: Memo<Vec<EntityId>>,
}

impl OpensAt {
    /// Whether the row of `id` is the message's or one it hangs under.
    fn is_on_the_way(self, id: EntityId) -> bool {
        id == self.message || self.under.with(|under| under.contains(&id))
    }
}

impl ThreadState {
    /// Does for `row`, the row of `id` with the rows of `level` beneath it, what a card that opens at a
    /// message asks of it ([`OpensAt`]); `arrives` says that the row is on the page for the first time.
    pub(super) fn open_at(
        self,
        opens_at: OpensAt,
        row: Appearance,
        id: EntityId,
        level: Memo<Level<EntityId, Model, Link>>,
        arrives: bool,
    ) {
        if id == opens_at.message {
            if arrives {
                self.set_open(row, true, true);
                self.editors.update(|editors| {
                    editors.insert(row);
                });
                self.scroll_into_sight(row);
            }
            return;
        }
        let on_the_way = Memo::new(move |_| opens_at.is_on_the_way(id));
        Effect::new(move |_| {
            if arrives && on_the_way.get() {
                self.set_open(row, true, false);
            }
        });
        Effect::new(move |_| {
            let hidden = |level: &Level<EntityId, Model, Link>| {
                navigation::way_is_hidden(level.rows.iter().map(|r| opens_at.is_on_the_way(r.child.id)), level.hidden)
            };
            if on_the_way.get() && level.with(hidden) {
                self.show_more(row);
            }
        });
    }

    /// Scrolls `row` into sight, once it is drawn. A card's own row stays where the page shows the card.
    fn scroll_into_sight(self, row: Appearance) {
        if self.appearances.with_value(|ap| ap.parent(row)).is_none() {
            return;
        }
        let id = self.element_id(row);
        request_animation_frame(move || {
            if let Some(element) = document().and_then(|d| d.get_element_by_id(&id)) {
                let options = web_sys::ScrollIntoViewOptions::new();
                options.set_block(web_sys::ScrollLogicalPosition::Nearest);
                element.scroll_into_view_with_scroll_into_view_options(&options);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Head, Hooks, Tree, PAGE};
    use super::*;
    use crate::referents::{Child, Models, Row};
    use any_spawner::Executor;

    fn id(n: u8) -> EntityId {
        EntityId::from_bytes([n; 32])
    }

    /// Whether `row` is open, once the page's effects have run.
    fn is_open(state: ThreadState, row: Appearance) -> bool {
        Executor::poll_local();
        state.open.with_untracked(|open| open.get(&row).copied().unwrap_or(false))
    }

    /// The rows of a thread's first message, 1, and of message 3, which answers it.
    fn first_and_beside(state: ThreadState) -> [Appearance; 2] {
        let rows = state.appearances.try_update_value(|ap| {
            let first = ap.root(id(1), id(1));
            [first, ap.child(first, Link::Replies, id(3))]
        });
        rows.unwrap()
    }

    /// What shows beneath `row`: the rows of the messages `shown`, and "N more" for `hidden` others.
    fn level_beneath(state: ThreadState, row: Appearance, shown: &[u8], hidden: usize) -> Level<EntityId, Model, Link> {
        let rows = shown.iter().map(|n| {
            let (id, link) = (id(*n), Link::Replies);
            let appearance = state.appearances.try_update_value(|ap| ap.child(row, link, id)).unwrap();
            let child = Child { id, models: Models::one(Model::Message), link, label: String::new(), created: 0 };
            Row { appearance, child, cycle: None }
        });
        Level { rows: rows.collect(), hidden, ..Level::empty() }
    }

    /// The thread is drawn from its first message, 1, before the page has read what message 9 hangs
    /// under. Once it has, the row of message 1 opens for it, and a row beside the way does not. Closed by
    /// the person, it stays closed as it comes back to the page.
    #[test]
    fn a_row_opens_once_for_the_message_the_card_opens_at_and_only_where_the_message_hangs_under_it() {
        // One executor serves all the tests of the process, so another may have set it already.
        let _ = Executor::init_futures_executor();
        let owner = Owner::new();
        owner.set();
        let state = ThreadState::new(id(100));
        let [first, beside] = first_and_beside(state);
        let read = RwSignal::new(Vec::new());
        let opens_at = OpensAt { message: id(9), under: Memo::new(move |_| read.get()) };
        let nothing_beneath = Memo::new(|_| Level::empty());
        state.open_at(opens_at, first, id(1), nothing_beneath, true);
        state.open_at(opens_at, beside, id(3), nothing_beneath, true);
        assert!(!is_open(state, first), "nothing says yet that the message hangs under it");
        read.set(vec![id(2), id(1)]);
        assert!(is_open(state, first));
        assert!(!is_open(state, beside));
        state.set_open(first, false, false);
        state.open_at(opens_at, first, id(1), nothing_beneath, false);
        assert!(!is_open(state, first), "the person closed it");
    }

    /// Message 9 hangs under message 2, which is among the answers to message 1 that "N more" stands for.
    /// The row of message 1 shows more of them, and more again, until that of message 2 is there, and then
    /// no more. The row of message 3, beside the way, has more beneath it too, and shows as many as it did.
    #[test]
    fn a_row_on_the_way_shows_more_until_the_way_is_among_its_rows_and_one_beside_it_does_not() {
        let _ = Executor::init_futures_executor();
        let owner = Owner::new();
        owner.set();
        let state = ThreadState::new(id(100));
        let [first, beside] = first_and_beside(state);
        let opens_at = OpensAt { message: id(9), under: Memo::new(|_| vec![id(2), id(1)]) };
        let answers = RwSignal::new(level_beneath(state, first, &[3], 120));
        let beside_the_way = level_beneath(state, beside, &[4], 120);
        state.open_at(opens_at, first, id(1), Memo::new(move |_| answers.get()), true);
        state.open_at(opens_at, beside, id(3), Memo::new(move |_| beside_the_way.clone()), true);
        let limits = move || {
            Executor::poll_local();
            state.limits.get_untracked()
        };
        assert_eq!(limits(), [(first, 2 * PAGE)].into());
        answers.set(level_beneath(state, first, &[3, 5], 70));
        assert_eq!(limits(), [(first, 3 * PAGE)].into(), "it is not among those either");
        answers.set(level_beneath(state, first, &[3, 5, 2], 20));
        assert_eq!(limits(), [(first, 3 * PAGE)].into(), "it is there");
    }

    /// A message shown in full that is its thread's first: its own row arrives open, its reply box open and
    /// the focus where it was. The box is there for the next reply once one is sent from it, while one the
    /// person opened on the row beneath closes.
    #[test]
    fn the_reply_box_of_the_message_a_card_opens_at_stays_open_once_a_reply_is_sent() {
        let owner = Owner::new();
        owner.set();
        let state = ThreadState::new(id(100));
        let [message, beneath] = state
            .appearances
            .try_update_value(|ap| {
                let message = ap.root(id(1), id(1));
                [message, ap.child(message, Link::Replies, id(2))]
            })
            .unwrap();
        let opens_at = OpensAt { message: id(1), under: Memo::new(|_| Vec::new()) };
        let hooks = Hooks { opens_at: Some(opens_at), ..Hooks::default() };
        let tabbable = Memo::new(move |_| message);
        let tree = Tree { root: message, head: Head::OwnRow, tabbable, hooks, first: RwSignal::new(None) };
        let boxes = move || state.editors.get_untracked();

        state.open_at(opens_at, message, id(1), Memo::new(|_| Level::empty()), true);
        assert!(state.open.with_untracked(|open| open.get(&message) == Some(&true)));
        assert_eq!(boxes(), [message].into());
        assert_eq!(state.focused.get_untracked(), None, "the focus stays where it was");

        assert_eq!(state.take_written(tree, message), None, "nothing is written in it");
        state.editors.update(|editors| {
            editors.insert(beneath);
        });
        for row in [beneath, message] {
            state.drafts.update(|drafts| {
                drafts.insert(row, " yes, do that ".into());
            });
            assert_eq!(state.take_written(tree, row).as_deref(), Some("yes, do that"));
        }
        assert_eq!(boxes(), [message].into());
        assert!(state.drafts.with_untracked(|drafts| drafts.is_empty()), "the box is empty for the next reply");
    }
}
