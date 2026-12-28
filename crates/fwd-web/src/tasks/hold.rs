//! What a task's panel says of its hold: the pill of its status with the reason on hover, and the
//! section that gives the reason whole. The reason is found among the page's messages
//! (`fwd_core::hold::reason_on`), by the rule the command finds it by (`fwd_core::hold::reason`), and
//! drawn as a message's text is. Where the page cannot read it, or has not yet, it says that: a task
//! shown on hold with no word of why is one put on hold for no reason that is known. It says so too
//! where the comment of a hold does not say of which task, since that hold may be this task's latest;
//! the command reads the comments on the task alone, so it does not meet that one and gives an earlier
//! hold's reason.

use crate::empty::LOADING;
use crate::followed::Answer;
use crate::{fmt, references, store};
use ankurah::property::PropertyAccessError;
use ankurah::EntityId;
use fwd_core::model::TaskStatus;
use leptos::prelude::*;

/// What the page says where the reason of a hold could not be read.
const UNREAD: &str = "why it is on hold could not be read";

/// Why a task is on hold, as far as the page can say.
#[derive(Clone, Debug, PartialEq)]
pub enum Reason {
    /// The reason, as its comment stores it.
    Given(String),
    /// The hold has none: no comment records it, or the latest that does is blank.
    NoneGiven,
    /// The daemon has not answered the page's query of messages yet, so what it holds of them may lack
    /// the latest.
    Loading,
    /// A comment of a hold did not read, of this task or of one it does not say, or the query of messages
    /// did not load.
    Unread,
}

impl Reason {
    /// Of `read`, the reason found among the messages the page holds on the task, and `messages`, what
    /// the page can say of a message it does not hold.
    fn of(read: Result<Option<String>, PropertyAccessError>, messages: Answer) -> Reason {
        match (messages, read) {
            (Answer::Failed(_), _) | (_, Err(_)) => Reason::Unread,
            (Answer::Waiting, Ok(_)) => Reason::Loading,
            (Answer::NotHeld, Ok(Some(reason))) => Reason::Given(reason),
            (Answer::NotHeld, Ok(None)) => Reason::NoneGiven,
        }
    }
}

/// Why the task `id` is on hold; none while it is not. A memo holds it, so what draws it redraws when
/// the reason changes, not whenever any message of the project does.
pub fn reason(id: EntityId) -> Memo<Option<Reason>> {
    Memo::new(move |_| {
        let (task, _) = store::task(id)?;
        if task.status().ok() != Some(TaskStatus::OnHold) {
            return None;
        }
        let read = fwd_core::hold::reason_on(id, &store::messages());
        Some(Reason::of(read, store::messages_answer()))
    })
}

/// The pill of a task's `status`, which gives on hover the `reason` it is on hold for, each thing the
/// reason names in words.
pub fn status_pill(status: TaskStatus, reason: Memo<Option<Reason>>) -> impl IntoView {
    let title = move || match reason.get()? {
        Reason::Given(reason) => Some(references::plain(&reason)),
        Reason::NoneGiven => None,
        Reason::Loading => Some(LOADING.to_string()),
        Reason::Unread => Some(UNREAD.to_string()),
    };
    view! { <span class=format!("pill status-{status}") title=title>{fmt::status_label(status)}</span> }
}

/// The panel's section "On hold": the `reason`, each thing it names drawn as its lozenge; nothing for
/// a task that is not on hold, or is for no reason.
pub fn section(reason: Memo<Option<Reason>>) -> impl IntoView {
    move || {
        let said = match reason.get()? {
            Reason::Given(reason) => references::content(&reason),
            Reason::NoneGiven => return None,
            Reason::Loading => view! { <span class="muted">{LOADING}</span> }.into_any(),
            Reason::Unread => view! { <span class="muted">{UNREAD}</span> }.into_any(),
        };
        Some(view! { <section class="prose"><h4>"On hold"</h4><p>{said}</p></section> })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ankurah::property::PropertyError;

    /// A reason is given, and a hold said to have none, only by messages the daemon has answered for
    /// and that read: a comment that does not read, and a query of messages that did not load, whatever
    /// it holds of them, say that the reason could not be read, and one still loading that it is.
    #[test]
    fn a_reason_that_could_not_be_read_is_told_from_a_hold_that_has_none() {
        let given = || Ok(Some("waits for the merge of pull request 12".to_string()));
        let unread = || Err(PropertyAccessError::Property(PropertyError::Missing));
        let failed = || Answer::Failed("too many SQL variables".into());
        assert_eq!(
            Reason::of(given(), Answer::NotHeld),
            Reason::Given("waits for the merge of pull request 12".into())
        );
        assert_eq!(Reason::of(Ok(None), Answer::NotHeld), Reason::NoneGiven, "no such comment");
        assert_eq!(Reason::of(unread(), Answer::NotHeld), Reason::Unread, "a comment that does not read");
        assert_eq!(Reason::of(Ok(None), failed()), Reason::Unread, "the query did not load");
        assert_eq!(Reason::of(given(), failed()), Reason::Unread, "a later one may be missing");
        assert_eq!(Reason::of(Ok(None), Answer::Waiting), Reason::Loading);
        assert_eq!(Reason::of(given(), Answer::Waiting), Reason::Loading, "a later one may be on its way");
    }
}
