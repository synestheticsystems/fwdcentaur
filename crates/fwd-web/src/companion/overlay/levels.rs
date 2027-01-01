//! Which things stay mounted in the panel over a companion view, as plain data. The page's address holds
//! the things that are open, oldest first, and each has a level of its own; the last shows, and those
//! beneath it are hidden as they stand, so that going back finds each as it was left. What leaves the
//! address leaves the panel, whichever way it went: by "← Back", by the browser's own Back or Forward, or
//! by a ninth opening. Three things hold a level back:
//!
//! - closing the panel hides what was open and takes none of it down, so that the browser's Back finds it
//!   as it stood; it goes once the next thing is opened;
//! - a level that holds words the person typed and has not sent stays until they are sent or removed, so
//!   that they are there when the same thing is opened again, and while it is not open the page says that
//!   it holds them ([`PanelLevels::closed_over_words`]);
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

/// The words in the text boxes of a level, and beside them, that the person wrote there.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Words {
    None,
    /// Only those of replies sent from it that were not confirmed, which the page keeps itself and shows
    /// with what became of them once the level is not open.
    Unconfirmed,
    /// Some that were not sent.
    Unsent,
}

/// The levels the panel has mounted.
#[derive(Default, Debug)]
pub struct PanelLevels {
    mounted: Vec<PanelLevel>,
    /// Those of them that are not open and hold words that were not sent.
    closed_over_words: Vec<PanelLevel>,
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

    /// The levels that are not open and hold words the person typed there and has not sent, in the order they
    /// were mounted.
    pub fn closed_over_words(&self) -> &[PanelLevel] {
        &self.closed_over_words
    }

    /// Follows the address to `open`, the things open now, oldest first: each that has no level gets one,
    /// and each level that nothing holds back goes. `writing` says whether a write is under way on the
    /// page, and `words` what a level holds.
    pub fn follow(&mut self, open: &[EntityId], writing: bool, words: impl Fn(PanelLevel) -> Words) {
        let closed = open.is_empty();
        if !closed && !writing {
            self.mounted.retain(|level| open.contains(&level.thing) || words(*level) != Words::None);
        }
        for thing in open {
            if self.of(*thing).is_none() {
                let level = self.next(*thing);
                self.mounted.push(level);
            }
        }
        self.look_at_closed(open, writing, words);
    }

    /// Finds anew which levels not among `open` hold words that were not sent, and answers whether they are
    /// others than before: for the address, and for a write or a reply that ended, which may have put words
    /// back in a level that is not open or taken them from it. While a write is under way a level's words may
    /// be those being sent, so none is added until it has ended.
    pub fn look_at_closed(&mut self, open: &[EntityId], writing: bool, words: impl Fn(PanelLevel) -> Words) -> bool {
        let holds = |level: PanelLevel| match writing {
            true => self.closed_over_words.contains(&level),
            false => words(level) == Words::Unsent,
        };
        let closed = self.mounted.iter().copied().filter(|level| !open.contains(&level.thing));
        let found: Vec<_> = closed.filter(|level| holds(*level)).collect();
        let changed = found != self.closed_over_words;
        self.closed_over_words = found;
        changed
    }

    /// Mounts the thing of `level` afresh in its place, which takes the level down: not one that is held
    /// back, `writing` and `words` saying as in [`follow`](Self::follow) what holds one.
    pub fn mount_anew(&mut self, level: PanelLevel, writing: bool, words: impl Fn(PanelLevel) -> Words) {
        let Some(at) = self.mounted.iter().position(|mounted| *mounted == level) else { return };
        if !writing && words(level) == Words::None {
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
    use fwd_core::route::SessionPage;

    fn thing(n: u8) -> EntityId {
        EntityId::from_bytes([n; 32])
    }

    /// A page whose panel follows its address, as the person moves about.
    struct Moves {
        page: SessionPage,
        levels: PanelLevels,
        writing: bool,
        /// The things whose levels hold words that were not sent.
        words: Vec<u8>,
        /// The things whose levels hold only a reply that was not confirmed.
        unconfirmed: Vec<u8>,
    }

    impl Moves {
        fn new() -> Moves {
            let page = SessionPage::new("s");
            Moves { page, levels: PanelLevels::default(), writing: false, words: vec![], unconfirmed: vec![] }
        }

        /// What each level holds.
        fn held(&self) -> impl Fn(PanelLevel) -> Words {
            let things = |of: &[u8]| of.iter().map(|n| thing(*n)).collect::<Vec<_>>();
            let (words, unconfirmed) = (things(&self.words), things(&self.unconfirmed));
            move |level| match level.thing {
                thing if words.contains(&thing) => Words::Unsent,
                thing if unconfirmed.contains(&thing) => Words::Unconfirmed,
                _ => Words::None,
            }
        }

        fn to(&mut self, page: SessionPage) {
            let held = self.held();
            self.levels.follow(page.open(), self.writing, held);
            self.page = page;
        }

        /// A write or a reply ended: whether the levels found closed over words are others than before.
        fn look(&mut self) -> bool {
            let held = self.held();
            self.levels.look_at_closed(self.page.open(), self.writing, held)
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
            things_of(self.levels.mounted())
        }

        fn closed_over_words(&self) -> Vec<u8> {
            things_of(self.levels.closed_over_words())
        }
    }

    fn things_of(levels: &[PanelLevel]) -> Vec<u8> {
        levels.iter().map(|level| level.thing.to_bytes()[0]).collect()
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

    /// Words are typed in 1 and in 3, and 2 holds only a reply that was not confirmed, which the page shows by
    /// itself: with everything closed the page is told of 1 and 3, of 3 alone while 1 is open again, and of
    /// neither once the words of both are sent.
    #[test]
    fn a_level_is_closed_over_words_while_it_is_not_open_and_holds_some_that_were_not_sent() {
        let mut moves = Moves::new();
        (moves.words, moves.unconfirmed) = (vec![1, 3], vec![2]);
        (1..=4).for_each(|n| moves.open(n));
        assert!(moves.closed_over_words().is_empty(), "all are open");
        moves.close();
        assert_eq!(moves.closed_over_words(), [1, 3]);
        moves.open(1);
        assert_eq!((moves.mounted(), moves.closed_over_words()), (vec![1, 2, 3], vec![3]));
        moves.words.clear();
        moves.close();
        assert!(moves.closed_over_words().is_empty(), "both were sent");
    }

    /// The panel is closed while a reply from 1 is being sent, whose box still holds it: the page is not told
    /// of words that were not sent until the write has ended and has left them there. They are then taken from
    /// the level as it stands closed, and it is told of none.
    #[test]
    fn the_end_of_a_write_tells_whether_a_level_was_closed_over_words() {
        let mut moves = Moves::new();
        moves.open(1);
        (moves.words, moves.writing) = (vec![1], true);
        moves.close();
        assert!(!moves.look() && moves.closed_over_words().is_empty(), "they are being sent");
        moves.writing = false;
        assert!(moves.look());
        assert_eq!(moves.closed_over_words(), [1], "it was refused");
        moves.writing = true;
        assert!(!moves.look(), "another write began");
        (moves.words, moves.writing) = (vec![], false);
        assert!(moves.look());
        assert_eq!((moves.mounted(), moves.closed_over_words()), (vec![1], vec![]));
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
        moves.levels.mount_anew(failed, false, |_| Words::Unconfirmed);
        moves.levels.mount_anew(failed, true, |_| Words::None);
        assert_eq!(moves.levels.of(thing(1)), Some(failed), "it is held back");
        moves.levels.mount_anew(failed, false, |_| Words::None);
        assert_eq!(moves.mounted(), [1, 2]);
        assert_ne!(moves.levels.of(thing(1)), Some(failed));
        moves.levels.mount_anew(failed, false, |_| Words::None);
        assert_eq!(moves.levels.count, 3, "a level that has gone is not mounted again");
    }
}
