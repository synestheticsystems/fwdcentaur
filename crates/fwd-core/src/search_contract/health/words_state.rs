//! How the words of the search index stand: the file that says which records hold which words and what each is
//! tied to, as the daemon that keeps it tells of it.
//!
//! The daemon tells it, and the file does not: a file could go on saying that its words are current when nobody
//! can write it any more. It is of the words and the ties alone, and says nothing of the vectors, which are kept
//! apart from them. It names no record and quotes no error, since whoever asks a daemon how it is may be anyone.

use crate::calendar;
use serde::{Deserialize, Serialize};

/// How the words stand, and when they were last level with the store.
///
/// A `reason` or a `last_level_ms` that is missing is read as none, and a field that is not known is passed over,
/// where the reply to the ask of a search is refused for either ([`crate::search_contract::likeness`]). A
/// daemon's health is read by every command, that of a daemon of another build too, so one field must not make
/// the whole of it unreadable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WordsState {
    pub level: WordsLevel,
    /// Why they are not level, where there is something to say.
    pub reason: Option<WhyNotLevel>,
    /// When they were last level with the store, in milliseconds since 1970, and none when they have not been
    /// since the daemon started.
    pub last_level_ms: Option<i64>,
    /// Of how many records and relations the search index does not hold what they are now, because they could not
    /// be read, or because their write was refused for them alone. Each is tried again, but for one whose reading
    /// stopped the daemon's work twice, which waits until it changes or may have, or until the daemon is started
    /// again. Words that are current with a count above none are level but for these, and so are not whole.
    pub unreadable: usize,
}

/// Whether the words are level with the store.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WordsLevel {
    /// The daemon has not opened them yet, or tries again after an opening that failed.
    NotOpenYet,
    /// It has opened them, and its first comparison of them with the whole store has not ended.
    CatchingUp,
    /// Such a comparison has ended, and nothing since has put them behind. Neither changes that wait for their round
    /// nor records that could not be read ([`WordsState::unreadable`]) make them anything else.
    Current,
    /// Something keeps them from being level with the store, or did and no comparison has ended since. The reason
    /// says what, and there is none where more changes came at once than the daemon keeps one by one, which the
    /// next comparison makes good.
    Behind,
    /// The daemon has stopped trying until it is started again, as with a file that is damaged.
    Failed,
}

/// Why the words are not level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WhyNotLevel {
    /// Another process holds the folder that they are kept in.
    FolderHeld,
    /// There is too little room on the disk to write them.
    NoRoom,
    /// One of the live queries by which search hears of changes is not open, so some may not be told.
    LiveQueryNotOpen,
    /// Reading or writing them failed.
    Failed,
    /// The daemon cannot be sure that it sees every record of the store. So it takes in what it reads and takes
    /// nothing out, and brings them level when it is started again.
    ViewInDoubt,
}

impl WordsState {
    /// When the words were last level with the store, as an instant in UTC (`2026-11-13T21:52:49Z`), and none
    /// when they have not been since the daemon started.
    pub fn last_level_utc(&self) -> Option<String> {
        self.last_level_ms.map(calendar::instant_utc)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_state_is_written_and_read_by_fixed_words_a_time_and_a_count() -> serde_json::Result<()> {
        let of = |level, reason| WordsState { level, reason, last_level_ms: Some(1_000), unreadable: 3 };
        for (state, level, reason) in [
            (of(WordsLevel::NotOpenYet, Some(WhyNotLevel::FolderHeld)), "not_open_yet", json!("folder_held")),
            (of(WordsLevel::CatchingUp, None), "catching_up", json!(null)),
            (of(WordsLevel::Current, None), "current", json!(null)),
            (of(WordsLevel::Behind, Some(WhyNotLevel::NoRoom)), "behind", json!("no_room")),
            (of(WordsLevel::Behind, Some(WhyNotLevel::LiveQueryNotOpen)), "behind", json!("live_query_not_open")),
            (of(WordsLevel::Behind, Some(WhyNotLevel::ViewInDoubt)), "behind", json!("view_in_doubt")),
            (of(WordsLevel::Failed, Some(WhyNotLevel::Failed)), "failed", json!("failed")),
        ] {
            let written = serde_json::to_value(state)?;
            assert_eq!(written, json!({"level": level, "reason": reason, "last_level_ms": 1_000, "unreadable": 3}));
            assert_eq!(serde_json::from_value::<WordsState>(written)?, state);
        }
        Ok(())
    }

    #[test]
    fn a_state_that_lacks_what_may_be_none_or_has_a_field_that_is_not_known_is_read_all_the_same() {
        let read = serde_json::from_value::<WordsState>(json!({"level": "current", "unreadable": 0, "new": true}));
        let state = WordsState { level: WordsLevel::Current, reason: None, last_level_ms: None, unreadable: 0 };
        assert_eq!(read.ok(), Some(state));
    }

    #[test]
    fn the_time_they_were_last_level_is_told_in_utc_and_none_as_none() {
        let last_level = |last_level_ms| {
            WordsState { level: WordsLevel::Behind, reason: None, last_level_ms, unreadable: 0 }.last_level_utc()
        };
        assert_eq!(last_level(Some(951_827_696_789)).as_deref(), Some("2000-02-29T12:34:56Z"));
        assert_eq!(last_level(None), None);
    }
}
