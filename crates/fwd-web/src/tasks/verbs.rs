//! The moves of a task's status that its panel offers as plain buttons, each with what its button says
//! and what its note is called where it asks for one. They are a list of the page's own: `Start` has a
//! button apart, which shows only where the start would be let through and names the scope the task
//! starts in (`claim.rs`), and a hold and a release are made with the command.

use fwd_core::model::TaskStatus;
use fwd_core::rules::{self, Verb};

/// A move the panel has a plain button for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Button {
    pub verb: Verb,
    pub label: &'static str,
    /// What the move's note is called when it asks for one; none runs the move at once.
    pub note: Option<&'static str>,
}

const VERBS: [Button; 9] = [
    Button { verb: Verb::Approve, label: "Approve", note: None },
    Button { verb: Verb::Reject, label: "Reject", note: Some("why") },
    Button { verb: Verb::Submit, label: "Submit for review", note: Some("evidence (commits, test runs)") },
    Button { verb: Verb::Accept, label: "Accept", note: None },
    Button { verb: Verb::Return, label: "Return", note: Some("what should change") },
    Button { verb: Verb::Done, label: "Mark done", note: None },
    Button { verb: Verb::Cancel, label: "Cancel", note: Some("why") },
    Button { verb: Verb::Reopen, label: "Reopen", note: Some("why") },
    Button { verb: Verb::Rejustify, label: "Rejustify", note: Some("the new reason") },
];

impl Button {
    /// Whether it is drawn as a main action: a move that takes the work forward.
    pub fn is_primary(self) -> bool {
        matches!(self.verb, Verb::Approve | Verb::Accept | Verb::Submit | Verb::Done)
    }
}

/// The buttons the panel of a task of `status` offers: the moves the transition table lets through
/// (`rules::transition`).
pub fn offered(status: TaskStatus, needs_review: bool) -> impl Iterator<Item = Button> {
    VERBS.into_iter().filter(move |button| rules::transition(status, button.verb, needs_review).is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::claim;
    use ankurah::EntityId;

    fn labels(status: TaskStatus, needs_review: bool) -> Vec<&'static str> {
        offered(status, needs_review).map(|button| button.label).collect()
    }

    /// The panel of a task on hold offers the moves out of it but the release, which is the command's:
    /// submit, mark done where no review is needed, cancel and rejustify, and Start by its own button.
    #[test]
    fn a_task_on_hold_offers_the_moves_that_go_on_with_it_or_end_it_and_no_release() {
        assert_eq!(labels(TaskStatus::OnHold, true), ["Submit for review", "Cancel", "Rejustify"]);
        assert_eq!(labels(TaskStatus::OnHold, false), ["Submit for review", "Mark done", "Cancel", "Rejustify"]);
        let me = Some(EntityId::from_bytes([1; 32]));
        assert!(claim::shows(TaskStatus::OnHold, None, me) && claim::shows(TaskStatus::OnHold, me, me));
    }

    /// No task's panel has a button for a hold: the page makes none.
    #[test]
    fn no_panel_offers_a_hold_a_release_or_a_plain_start() {
        for status in TaskStatus::all() {
            for needs_review in [false, true] {
                let apart = |button: Button| matches!(button.verb, Verb::Hold | Verb::Release | Verb::Start);
                assert!(!offered(status, needs_review).any(apart), "{status}, needing review: {needs_review}");
            }
        }
    }
}
