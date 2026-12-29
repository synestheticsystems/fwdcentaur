//! The small mark before a row's title: what kind of thing the row is, so that a list of questions
//! and tasks tells them apart without a word in front of each, or, of a question that waits on the
//! person, how soon it wants its answer (D331, "Every priority of a question has an icon on the
//! Current Session page, not the blocker alone"). Under Waiting On You every row is a question, so
//! a question mark there would say no more than the heading does. The stylesheet draws each mark by
//! its class. What a priority is called and which mark it has are said here alone.

use fwd_core::model::MessagePriority;
use fwd_core::session_view::RowKind;
use leptos::prelude::*;

/// A mark, by the class the stylesheet draws it by, and its name, which says what it stands for on
/// hover and to a screen reader.
#[derive(Debug, PartialEq, Eq)]
struct Mark {
    class: &'static str,
    name: &'static str,
}

impl Mark {
    /// The mark of a row of `kind`: its `priority`'s where the document says one, as it does of a
    /// question that waits on the person and of no other row.
    fn of_row(kind: RowKind, priority: Option<MessagePriority>) -> Mark {
        priority.map_or_else(|| Mark::of_kind(kind), Mark::of_priority)
    }

    fn of_kind(kind: RowKind) -> Mark {
        match kind {
            RowKind::Ask => Mark { class: "kind-mark ask", name: "question" },
            RowKind::Task => Mark { class: "kind-mark task", name: "task" },
            RowKind::Intention => Mark { class: "kind-mark intention", name: "intention" },
            RowKind::Memory => Mark { class: "kind-mark memory", name: "memory" },
        }
    }

    fn of_priority(priority: MessagePriority) -> Mark {
        match priority {
            MessagePriority::Now => Mark { class: "priority-mark blocker", name: "Blocker" },
            MessagePriority::Next => Mark { class: "priority-mark soon", name: "Wanted soon" },
            MessagePriority::Later => Mark { class: "priority-mark someday", name: "Fine to answer someday" },
        }
    }
}

/// The word for `priority` among the tags of an opened row, where who reads the page by touch, with
/// nothing to hover, learns what its mark means.
pub(super) fn priority_said(priority: MessagePriority) -> &'static str {
    match priority {
        MessagePriority::Now => "Blocker",
        MessagePriority::Next => "Soon",
        MessagePriority::Later => "Someday",
    }
}

/// The mark before the title of a row of `kind`, of which the document says `priority`.
pub(super) fn row_mark(kind: RowKind, priority: Option<MessagePriority>) -> impl IntoView {
    let Mark { class, name } = Mark::of_row(kind, priority);
    view! { <span class=class role="img" aria-label=name title=name></span> }
}

/// A blocker's mark before words that say what it is, as the count of blockers beside a heading
/// does: decoration to a screen reader.
pub(super) fn decorative_blocker_mark() -> impl IntoView {
    view! { <span class=Mark::of_priority(MessagePriority::Now).class aria-hidden="true"></span> }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each priority has a mark of its own, a name that says what the mark means, and one word.
    #[test]
    fn each_priority_has_its_own_mark_its_name_and_its_word() {
        let told = [MessagePriority::Now, MessagePriority::Next, MessagePriority::Later]
            .map(|priority| (Mark::of_priority(priority), priority_said(priority)));
        let expected = [
            ("priority-mark blocker", "Blocker", "Blocker"),
            ("priority-mark soon", "Wanted soon", "Soon"),
            ("priority-mark someday", "Fine to answer someday", "Someday"),
        ];
        assert_eq!(told, expected.map(|(class, name, word)| (Mark { class, name }, word)));
    }

    /// A question that waits on the person has its priority's mark in the place of the question
    /// mark; one under another heading, of which the document says no priority, keeps the question
    /// mark, and a task, an intention and a memory have the marks of their kinds.
    #[test]
    fn a_question_has_its_prioritys_mark_where_it_waits_on_the_person_and_the_question_mark_elsewhere() {
        assert_eq!(Mark::of_row(RowKind::Ask, Some(MessagePriority::Next)).class, "priority-mark soon");
        let marks = [RowKind::Ask, RowKind::Task, RowKind::Intention, RowKind::Memory]
            .map(|kind| Mark::of_row(kind, None).class);
        assert_eq!(marks, ["kind-mark ask", "kind-mark task", "kind-mark intention", "kind-mark memory"]);
    }
}
