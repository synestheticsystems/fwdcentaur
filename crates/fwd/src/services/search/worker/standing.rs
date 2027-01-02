//! How search stands, as the daemon's `/health` tells it, worked out from what the worker told last and from what is
//! heard meanwhile.

use crate::search_modules::{EMBEDDER, VECTOR_INDEX};
use crate::services::search::heard::Heard;
use fwd_core::search_contract::health::search_health::{SearchHealth, TableLevel, TableState, WhyTableClosed};
use fwd_core::search_contract::health::words_state::{WhyNotLevel, WordsLevel, WordsState};
use fwd_search::likeness::vector_table::{Opening, VectorTableError};
use std::sync::{Mutex, PoisonError};

/// What is known of the words. How they stand is worked out from all of it at once ([`Self::words`]).
#[derive(Debug, Clone, Copy, Default)]
pub(in crate::services::search) struct Facts {
    /// Nothing is tried any more until the daemon is started again.
    pub(in crate::services::search) has_stopped_trying: bool,
    /// This daemon has named itself in the file of words.
    pub(in crate::services::search) is_taken_over: bool,
    /// Another process held the folder when it was last tried.
    pub(in crate::services::search) folder_is_held: bool,
    /// The last try to open the folder or the words failed.
    pub(in crate::services::search) opening_failed: bool,
    /// There was too little room on the disk when it was last looked at, and something waits to be written.
    pub(in crate::services::search) has_no_room: bool,
    /// One of the queries that are there for search alone does not hold every record.
    pub(in crate::services::search) a_query_is_not_open: bool,
    /// A query lost rows, or this daemon did not hold the folder from before its queries opened, as where another
    /// process held it or its lock could not be tried. So nothing may be taken for gone.
    pub(in crate::services::search) view_is_in_doubt: bool,
    /// Reading or writing the words failed, or the worker panicked, and no sweep has gone over everything since.
    pub(in crate::services::search) failed_since_a_sweep: bool,
    /// Something had waited for room, and no sweep has ended since.
    pub(in crate::services::search) had_no_room_since_a_sweep: bool,
    /// A query was not open and is by now, and no sweep has ended since.
    pub(in crate::services::search) a_query_was_not_open_since_a_sweep: bool,
    /// More changes came than are kept one by one, and no sweep that began since has ended.
    pub(in crate::services::search) lacks_what_was_dropped: bool,
    /// A sweep of this daemon's has ended.
    pub(in crate::services::search) has_swept: bool,
}

impl Facts {
    /// How the words stand, and why. What holds them back now comes before what did and is made good by a sweep, or a
    /// person would mend what is mended already while something else keeps the words behind.
    pub(in crate::services::search) fn words(&self) -> (WordsLevel, Option<WhyNotLevel>) {
        use WordsLevel::*;
        if self.has_stopped_trying {
            return (Failed, Some(WhyNotLevel::Failed));
        }
        if !self.is_taken_over {
            let why = match (self.folder_is_held, self.opening_failed) {
                (true, _) => Some(WhyNotLevel::FolderHeld),
                (false, true) => Some(WhyNotLevel::Failed),
                (false, false) => None,
            };
            return (NotOpenYet, why);
        }
        let holds_them_back = [
            (self.has_no_room, WhyNotLevel::NoRoom),
            (self.a_query_is_not_open, WhyNotLevel::LiveQueryNotOpen),
            (self.view_is_in_doubt, WhyNotLevel::ViewInDoubt),
            (self.failed_since_a_sweep, WhyNotLevel::Failed),
            (self.had_no_room_since_a_sweep, WhyNotLevel::NoRoom),
            (self.a_query_was_not_open_since_a_sweep, WhyNotLevel::LiveQueryNotOpen),
        ];
        match holds_them_back.into_iter().find(|(is_so, _)| *is_so) {
            Some((_, why)) => (Behind, Some(why)),
            None if self.lacks_what_was_dropped => (Behind, None),
            None if self.has_swept => (Current, None),
            None => (CatchingUp, None),
        }
    }

    /// These, with what `heard` knows now and the worker may not have told yet: it tells after each step, and one step
    /// can be a sweep.
    fn beside(self, heard: &Heard) -> Facts {
        Facts {
            view_is_in_doubt: self.view_is_in_doubt || !heard.lost_rows().is_empty(),
            lacks_what_was_dropped: heard.lacks_what_was_dropped(),
            ..self
        }
    }
}

/// When words that are current were last level with the store, as looked at `now_ms`: now, or as the first of what
/// waits came, and not when the worker woke for it.
pub(in crate::services::search) fn last_level_ms(waiting_since_ms: Option<i64>, now_ms: i64) -> i64 {
    waiting_since_ms.unwrap_or(now_ms)
}

/// How a table of vectors stands after `opening`.
pub(in crate::services::search) fn of_table(opening: Result<&Opening, &VectorTableError>) -> TableState {
    let why = match opening {
        Ok(_) => return TableState { level: TableLevel::Open, reason: None },
        Err(why) => why,
    };
    let reason = match why {
        VectorTableError::AnotherModels { .. } => WhyTableClosed::AnotherModelsVectors,
        VectorTableError::NewerLayout { .. } => WhyTableClosed::NewerLayout,
        VectorTableError::NotATableOfVectors { .. } => WhyTableClosed::NotATable,
        VectorTableError::Damaged { .. } => WhyTableClosed::Damaged,
        VectorTableError::BeingFilled { .. } => WhyTableClosed::Held,
        VectorTableError::Folder { .. }
        | VectorTableError::Open { .. }
        | VectorTableError::Lock { .. }
        | VectorTableError::NotCarriedOver { .. }
        | VectorTableError::Sqlite { .. }
        | VectorTableError::FailedWhileOpen { .. }
        | VectorTableError::NoLongerKept { .. } => WhyTableClosed::Failed,
    };
    TableState { level: TableLevel::Closed, reason: Some(reason) }
}

/// A table that was not come to yet.
pub(in crate::services::search) const TABLE_NOT_OPEN_YET: TableState =
    TableState { level: TableLevel::NotOpenYet, reason: None };

/// What the worker tells of search after each step.
#[derive(Debug, Clone, Copy)]
pub(in crate::services::search) struct AsOfAStep {
    pub(in crate::services::search) facts: Facts,
    /// When the words were last level with the store, and none when they have not been since the start.
    pub(in crate::services::search) last_level_ms: Option<i64>,
    /// How many records and relations could not be taken in.
    pub(in crate::services::search) unreadable: usize,
    pub(in crate::services::search) table: TableState,
}

impl AsOfAStep {
    /// For a worker that has done nothing, of which `facts` are so.
    fn with_nothing_done(facts: Facts) -> AsOfAStep {
        AsOfAStep { facts, last_level_ms: None, unreadable: 0, table: TABLE_NOT_OPEN_YET }
    }
}

/// What the worker told last. The lock is held for the copy alone, so whoever asks never waits for the worker.
pub(in crate::services::search) struct Told(Mutex<AsOfAStep>);

impl Told {
    /// Before the worker has told anything.
    pub(in crate::services::search) fn nothing_yet() -> Told {
        Told(Mutex::new(AsOfAStep::with_nothing_done(Facts::default())))
    }

    pub(in crate::services::search) fn tell(&self, now: AsOfAStep) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = now;
    }

    /// For a worker that never ran, which would have told it itself.
    pub(in crate::services::search) fn tell_that_it_stopped(&self) {
        self.tell(AsOfAStep::with_nothing_done(Facts { has_stopped_trying: true, ..Facts::default() }));
    }

    /// How search stands, by what was told last and by what `heard` knows now.
    pub(in crate::services::search) fn beside(&self, heard: &Heard) -> SearchHealth {
        let AsOfAStep { facts, last_level_ms, unreadable, table } =
            *self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let (level, reason) = facts.beside(heard).words();
        let [embedder, vector_index] = [EMBEDDER, VECTOR_INDEX].map(|module| module.map(str::to_owned));
        let words = WordsState { level, reason, last_level_ms, unreadable };
        SearchHealth { words, vectors: table, embedder, vector_index }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// Of a daemon whose first sweep has ended, and nothing is wrong.
    const LEVEL: Facts = Facts {
        has_stopped_trying: false,
        is_taken_over: true,
        folder_is_held: false,
        opening_failed: false,
        has_no_room: false,
        a_query_is_not_open: false,
        view_is_in_doubt: false,
        failed_since_a_sweep: false,
        had_no_room_since_a_sweep: false,
        a_query_was_not_open_since_a_sweep: false,
        lacks_what_was_dropped: false,
        has_swept: true,
    };

    #[test]
    fn each_fact_gives_the_words_their_level_and_their_reason() {
        use WhyNotLevel::*;
        use WordsLevel::*;
        for (facts, level, reason) in [
            (Facts { has_stopped_trying: true, ..LEVEL }, WordsLevel::Failed, Some(WhyNotLevel::Failed)),
            (Facts { folder_is_held: true, ..Facts::default() }, NotOpenYet, Some(FolderHeld)),
            (Facts { opening_failed: true, ..Facts::default() }, NotOpenYet, Some(WhyNotLevel::Failed)),
            (Facts::default(), NotOpenYet, None),
            (Facts { has_no_room: true, ..LEVEL }, Behind, Some(NoRoom)),
            (Facts { a_query_is_not_open: true, ..LEVEL }, Behind, Some(LiveQueryNotOpen)),
            (Facts { view_is_in_doubt: true, ..LEVEL }, Behind, Some(ViewInDoubt)),
            (Facts { failed_since_a_sweep: true, ..LEVEL }, Behind, Some(WhyNotLevel::Failed)),
            (Facts { had_no_room_since_a_sweep: true, ..LEVEL }, Behind, Some(NoRoom)),
            (Facts { a_query_was_not_open_since_a_sweep: true, ..LEVEL }, Behind, Some(LiveQueryNotOpen)),
            (Facts { lacks_what_was_dropped: true, ..LEVEL }, Behind, None),
            (Facts { lacks_what_was_dropped: true, has_swept: false, ..LEVEL }, Behind, None),
            (Facts { has_swept: false, ..LEVEL }, CatchingUp, None),
            (LEVEL, Current, None),
        ] {
            assert_eq!(facts.words(), (level, reason), "{facts:?}");
        }
    }

    #[test]
    fn what_holds_the_words_back_now_is_said_before_what_a_sweep_has_still_to_make_good() {
        use WhyNotLevel::*;
        let has_failed = Facts { failed_since_a_sweep: true, had_no_room_since_a_sweep: true, ..LEVEL };
        for (facts, reason) in [
            (Facts { view_is_in_doubt: true, had_no_room_since_a_sweep: true, ..LEVEL }, ViewInDoubt),
            (Facts { a_query_is_not_open: true, ..has_failed }, LiveQueryNotOpen),
            (Facts { a_query_is_not_open: true, view_is_in_doubt: true, ..LEVEL }, LiveQueryNotOpen),
            (Facts { has_no_room: true, a_query_is_not_open: true, ..has_failed }, NoRoom),
            (Facts { has_swept: false, ..has_failed }, Failed),
            (Facts { lacks_what_was_dropped: true, had_no_room_since_a_sweep: true, ..LEVEL }, NoRoom),
            // A file that was opened before and is tried again after a panic, while another process holds it.
            (Facts { folder_is_held: true, opening_failed: true, ..has_failed }, Failed),
        ] {
            assert_eq!(facts.words(), (WordsLevel::Behind, Some(reason)), "{facts:?}");
        }
        let held = Facts { folder_is_held: true, opening_failed: true, failed_since_a_sweep: true, ..Facts::default() };
        assert_eq!(held.words(), (WordsLevel::NotOpenYet, Some(FolderHeld)));
    }

    #[test]
    fn words_were_level_until_the_first_of_what_waits_came() {
        assert_eq!(last_level_ms(None, 50), 50);
        assert_eq!(last_level_ms(Some(20), 50), 20);
    }

    #[test]
    fn a_table_that_did_not_open_is_told_as_closed_with_the_kind_of_its_cause() {
        let path = PathBuf::from("/a/search/vectors.sqlite");
        assert_eq!(of_table(Ok(&Opening::default())), TableState { level: TableLevel::Open, reason: None });
        for (why, reason) in [
            (VectorTableError::NotATableOfVectors { path: path.clone() }, WhyTableClosed::NotATable),
            (VectorTableError::NewerLayout { path: path.clone(), found: 2, built: 1 }, WhyTableClosed::NewerLayout),
            (VectorTableError::Damaged { path: path.clone(), what: "a page".into() }, WhyTableClosed::Damaged),
            (VectorTableError::BeingFilled { path: path.clone() }, WhyTableClosed::Held),
            (VectorTableError::NoLongerKept { path: path.clone() }, WhyTableClosed::Failed),
        ] {
            assert_eq!(of_table(Err(&why)), TableState { level: TableLevel::Closed, reason: Some(reason) }, "{why}");
        }
    }
}
