//! What the panel over a companion view says of a thing it could not read. A read that failed because the
//! connection to the daemon was lost is made again by itself, and its cause is the library's word for what
//! the page says in its own (`companion.rs`, beside `CONNECTION_LOST`). Any other gives its cause, which is
//! what the person would report.

use crate::companion::{UNREAD_DISCONNECTED, UNREAD_WHILE_DISCONNECTED};
use crate::empty;
use crate::followed::Answer;

/// A read of a thing that failed, for as long as the failure stands.
#[derive(Clone, PartialEq, Debug)]
pub struct FailedRead {
    why: String,
    /// Whether the connection was down when the read failed, or has gone down since. Kept, since the
    /// failure can stand on once the connection is back.
    disconnected: bool,
}

impl FailedRead {
    /// The failure that stands for the reason `why`, now that the connection is up or down as `connected`
    /// says; `before` is the same failure as it stood until now.
    pub fn standing(why: String, connected: bool, before: Option<&FailedRead>) -> FailedRead {
        FailedRead { why, disconnected: !connected || before.is_some_and(|before| before.disconnected) }
    }

    /// What stands in the thing's place.
    pub fn note(&self, connected: bool) -> String {
        self.of_the_connection(connected).unwrap_or_else(|| format!("This could not be read: {}", self.why))
    }

    /// The panel's name while the thing shows, which has none.
    pub fn label(&self, connected: bool) -> String {
        self.of_the_connection(connected).unwrap_or_else(|| empty::says_absent(None, &Answer::Failed(self.why.clone())))
    }

    /// What is said where the connection was lost; none for a read that failed for another reason.
    fn of_the_connection(&self, connected: bool) -> Option<String> {
        self.disconnected.then(|| if connected { UNREAD_WHILE_DISCONNECTED } else { UNREAD_DISCONNECTED }.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::companion::CONNECTION_LOST;
    use fwd_core::session_view::OUT_OF_REACH;

    /// A read fails, and stands failed while the connection is up or down as each step says, the first
    /// being when it failed.
    #[test]
    fn a_failed_read_gives_its_cause_only_where_the_connection_was_up_all_the_while() {
        let cause = ("This could not be read: no peers", "could not be read: no peers");
        let (away, back) = (UNREAD_DISCONNECTED, UNREAD_WHILE_DISCONNECTED);
        for (what, steps, (note, label)) in [
            ("it failed while the connection was down", &[false][..], (away, away)),
            ("and the connection is back", &[false, true], (back, back)),
            ("the connection went down while it stood", &[true, false], (away, away)),
            ("and is back", &[true, false, true], (back, back)),
            ("the connection was up throughout", &[true, true], cause),
        ] {
            let failed = steps.iter().fold(None, |before: Option<FailedRead>, connected| {
                Some(FailedRead::standing("no peers".into(), *connected, before.as_ref()))
            });
            let (failed, connected) = (failed.unwrap(), *steps.last().unwrap());
            assert_eq!((failed.note(connected).as_str(), failed.label(connected).as_str()), (note, label), "{what}");
        }
    }

    /// The note under the page's title line and the panel's stand on the page together: the page's says that
    /// the daemon is out of reach, and the panel's only what follows for the thing, in the same words.
    #[test]
    fn the_panel_says_when_a_thing_will_show_in_the_words_of_the_note_above_it() {
        assert_eq!(UNREAD_DISCONNECTED, "This will show when the daemon answers.");
        assert!(OUT_OF_REACH.ends_with(" when the daemon answers."), "{OUT_OF_REACH}");
        for says in [CONNECTION_LOST, UNREAD_WHILE_DISCONNECTED] {
            assert!(says.contains(" lost its connection to fwd's daemon"), "{says}");
        }
    }
}
