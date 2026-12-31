//! Which things stay mounted in the panel over a companion view, as plain data. The page's address holds
//! the things that are open, oldest first, and each has a level of its own; the last shows, and those
//! beneath it are hidden as they stand, so that going back finds each as it was left. What leaves the
//! address leaves the panel, whichever way it went: by "← Back", by the browser's own Back or Forward, or
//! by a ninth opening. Three things hold a level back:
//!
//! - closing the panel hides what was open and takes none of it down, so that the browser's Back finds it
//!   as it stood; it goes once the next thing is opened;
//! - a level that holds words the person typed and has not sent stays until they are sent or removed, so
//!   that they are there when the same thing is opened again;
//! - no level goes while a write is under way on the page, since the text of one that fails goes back to
//!   the level it was sent from.
//!
//! A level held back goes at the first later change of the address that finds it with nothing to hold it.

use ankurah::EntityId;

/// One thing mounted in the panel. The same thing mounted again is another level, drawn afresh.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct PanelLevel {
    pub thing: EntityId,
    /// Which mounting of the panel's this is.
    number: usize,
}

impl PanelLevel {
    /// The id of its element on the page.
    pub fn element_id(self) -> String {
        format!("overlay-level-{}", self.number)
    }
}

/// The levels the panel has mounted.
#[derive(Default, Debug)]
pub struct PanelLevels {
    mounted: Vec<PanelLevel>,
    /// How many have been mounted, which numbers the next.
    count: usize,
}

impl PanelLevels {
    pub fn mounted(&self) -> &[PanelLevel] {
        &self.mounted
    }

    /// The level of `thing`, while it has one.
    pub fn of(&self, thing: EntityId) -> Option<PanelLevel> {
        self.mounted.iter().copied().find(|level| level.thing == thing)
    }

    /// Follows the address to `open`, the things open now, oldest first: each that has no level gets one,
    /// and each level that nothing holds back goes. `writing` says whether a write is under way on the
    /// page, and `holds_words` whether a level holds words typed and not sent.
    pub fn follow(&mut self, open: &[EntityId], writing: bool, holds_words: impl Fn(PanelLevel) -> bool) {
        let closed = open.is_empty();
        if !closed && !writing {
            self.mounted.retain(|level| open.contains(&level.thing) || holds_words(*level));
        }
        for thing in open {
            if self.of(*thing).is_none() {
                let level = self.next(*thing);
                self.mounted.push(level);
            }
        }
    }

    /// Mounts the thing of `level` afresh in its place, which takes the level down: not one that is held
    /// back, `writing` and `holds_words` saying as in [`follow`](Self::follow) what holds one.
    pub fn mount_anew(&mut self, level: PanelLevel, writing: bool, holds_words: impl Fn(PanelLevel) -> bool) {
        let Some(at) = self.mounted.iter().position(|mounted| *mounted == level) else { return };
        if !writing && !holds_words(level) {
            self.mounted[at] = self.next(level.thing);
        }
    }

    fn next(&mut self, thing: EntityId) -> PanelLevel {
        self.count += 1;
        PanelLevel { thing, number: self.count }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::name_box::NameBox;
    use crate::thread::unsent::UNSENT;
    use fwd_core::route::SessionPage;
    use leptos::prelude::*;

    fn thing(n: u8) -> EntityId {
        EntityId::from_bytes([n; 32])
    }

    /// A page whose panel follows its address, as the person moves about.
    struct Moves {
        page: SessionPage,
        levels: PanelLevels,
        writing: bool,
        /// The things whose levels hold words.
        words: Vec<u8>,
    }

    impl Moves {
        fn new() -> Moves {
            Moves { page: SessionPage::new("s"), levels: PanelLevels::default(), writing: false, words: Vec::new() }
        }

        fn to(&mut self, page: SessionPage) {
            let words: Vec<EntityId> = self.words.iter().map(|n| thing(*n)).collect();
            self.levels.follow(page.open(), self.writing, |level| words.contains(&level.thing));
            self.page = page;
        }

        fn open(&mut self, n: u8) {
            self.to(self.page.opening(thing(n)));
        }

        fn back(&mut self) {
            self.to(self.page.back());
        }

        fn close(&mut self) {
            self.to(self.page.closed());
        }

        fn mounted(&self) -> Vec<u8> {
            self.levels.mounted().iter().map(|level| level.thing.to_bytes()[0]).collect()
        }
    }

    /// Two things opened one over the other, then "← Back": the one beneath is the level it was, and the
    /// one that showed goes.
    #[test]
    fn what_is_beneath_stays_as_it_stands_and_what_was_gone_back_from_goes() {
        let mut moves = Moves::new();
        moves.open(1);
        let beneath = moves.levels.of(thing(1));
        moves.open(2);
        assert_eq!(moves.mounted(), [1, 2]);
        moves.back();
        assert_eq!(moves.mounted(), [1]);
        assert_eq!(moves.levels.of(thing(1)), beneath, "it was not mounted afresh");
    }

    /// Two things open, then "Close": both stay, for the browser's Back to find them, until something else
    /// is opened from the list.
    #[test]
    fn closing_takes_nothing_down_and_the_next_opening_does() {
        let mut moves = Moves::new();
        moves.open(1);
        moves.open(2);
        let was = moves.levels.mounted().to_vec();
        moves.close();
        assert_eq!(moves.levels.mounted(), was);
        moves.to(SessionPage::new("s").opening(thing(1)).opening(thing(2)));
        assert_eq!(moves.levels.mounted(), was, "the browser's Back");
        moves.close();
        moves.open(3);
        assert_eq!(moves.mounted(), [3]);
    }

    /// Whichever way a level leaves the address, it stays while it holds words, is there with them when
    /// its thing is opened again, and goes at the next move once they are sent.
    #[test]
    fn a_level_that_holds_words_stays_whichever_way_it_left_the_address() {
        type Leaves = fn(&mut Moves);
        let ways: [(&str, Leaves); 3] = [
            ("← Back", Moves::back),
            ("Close and another opening", |moves| {
                moves.close();
                moves.open(20);
            }),
            ("eight more openings", |moves| (10..18).for_each(|n| moves.open(n))),
        ];
        for (way, leave) in ways {
            let mut moves = Moves::new();
            moves.open(9);
            moves.open(1);
            moves.words = vec![1];
            let written_in = moves.levels.of(thing(1));
            leave(&mut moves);
            assert!(!moves.page.open().contains(&thing(1)), "{way}");
            assert_eq!(moves.levels.of(thing(1)), written_in, "{way}");
            moves.open(1);
            assert_eq!(moves.levels.of(thing(1)), written_in, "{way}, and opened again");
            moves.words.clear();
            leave(&mut moves);
            assert_eq!(moves.levels.of(thing(1)), None, "{way}, the words sent");
        }
    }

    /// Back is pressed while a reply is being sent: the level it was sent from stays, and what else was
    /// mounted with it, and goes at the first move after the write has ended.
    #[test]
    fn no_level_goes_while_a_write_is_under_way() {
        let mut moves = Moves::new();
        moves.open(1);
        moves.open(2);
        moves.writing = true;
        moves.back();
        assert_eq!(moves.mounted(), [1, 2]);
        moves.open(3);
        assert_eq!(moves.mounted(), [1, 2, 3]);
        moves.writing = false;
        moves.back();
        assert_eq!(moves.mounted(), [1]);
    }

    /// A read of the thing beneath failed, and it is mounted again: a level of its own, in the same place,
    /// but not while it holds words or a write is under way.
    #[test]
    fn a_thing_mounted_anew_is_another_level_in_its_place() {
        let mut moves = Moves::new();
        moves.open(1);
        moves.open(2);
        let failed = moves.levels.of(thing(1)).unwrap();
        moves.levels.mount_anew(failed, false, |_| true);
        moves.levels.mount_anew(failed, true, |_| false);
        assert_eq!(moves.levels.of(thing(1)), Some(failed), "it is held back");
        moves.levels.mount_anew(failed, false, |_| false);
        assert_eq!(moves.mounted(), [1, 2]);
        assert_ne!(moves.levels.of(thing(1)), Some(failed));
        moves.levels.mount_anew(failed, false, |_| false);
        assert_eq!(moves.levels.count, 3, "a level that has gone is not mounted again");
    }

    /// A name typed for an assignee could not be written, and stands apart with the reason: its level is
    /// not taken down with it. The same level without one is.
    #[test]
    fn a_name_that_could_not_be_written_holds_its_level() {
        let owner = Owner::new();
        owner.set();
        for (written, stays) in [(Err("the daemon is away".into()), true), (Ok(()), false)] {
            let assignee = NameBox::new();
            assignee.moved(Some("docs".into()), written);
            let drawn = view! { <div>{assignee.unsent_names()}</div> }.to_html();
            let mut levels = PanelLevels::default();
            levels.follow(&[thing(1)], false, |_| false);
            levels.follow(&[thing(2)], false, |_| drawn.contains(UNSENT));
            assert_eq!(levels.of(thing(1)).is_some(), stays);
        }
    }
}
