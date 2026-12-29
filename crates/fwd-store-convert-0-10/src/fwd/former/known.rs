//! What a store of fwd's may hold: every component that the conversion has a translation for, and the words
//! that a build of fwd on Ankurah 0.10.2 reads. A store that holds more is one of a build that came later,
//! and what that build wrote would be carried unread.

use std::collections::BTreeSet;

use crate::carry::c8df01cc::shapes::SystemModel;
use crate::carry::c8df01cc::survey::{ComponentName, FixedWords, Known, PlacedKinds};
use crate::fwd::commons::table::Sort;
use crate::fwd::commons::Minted;
use crate::fwd::former::kinds::{self, Kind, PLACEMENT, PROJECT};

/// The component that marks what `fwd admin migrate` and this conversion wrote and no one said.
pub const MIGRATED: &str = "migrated";

/// The components of builds before the Commons' definitions of an intention and of a repository. Their
/// records have those too by now, and keep these.
const FORMER_SHAPES: [&str; 6] = [
    "repo",
    "intention-graph.intention",
    "records.creation",
    "records.last_edit",
    "records.closure",
    "records.attribution",
];

const PRIORITIES: &[&str] = &["now", "next", "later"];

/// The properties of fwd's own components that hold one of a fixed set of words, with the words that a build on
/// Ankurah 0.10.2 has. No build that wrote the former format stored `on_hold`, `attached_to` or `touched_by`.
const WORDS: [(&str, &str, &[&str]); 13] = [
    ("principal", "kind", &["human", "agent"]),
    ("principal", "agent_role", &["lead", "triage", "implementer", "reviewer"]),
    ("task", "status", &["proposed", "open", "in_progress", "on_hold", "in_review", "done", "cancelled", "rejected"]),
    (
        "relation",
        "kind",
        &[
            "depends_on",
            "subtask_of",
            "motivated_by",
            "discovered_from",
            "relates_to",
            "supersedes",
            "duplicates",
            "anchored_at",
            "assigned_to",
            "attached_to",
            "touched_by",
            "concerns",
            "cites",
            "worked_in",
            "step_of",
            "mention",
        ],
    ),
    ("relation", "status", &["proposed", "accepted", "retracted", "rejected", "resolved"]),
    ("codeanchor", "side", &["base", "modified", "worktree"]),
    ("message", "priority", PRIORITIES),
    ("message", "status", &["active", "resolved", "deleted"]),
    (
        "notification",
        "notification_type",
        &[
            "task_assigned",
            "task_commented",
            "code_commented",
            "mentioned",
            "question_asked",
            "replied",
            "task_proposed",
            "task_created",
            "task_unblocked",
            "review_requested",
            "digest",
            "decision_proposed",
            "decision_commented",
            "decision_repealed",
            "decision_superseded",
            "step_added",
            "intention_commented",
        ],
    ),
    ("notification", "status", &["unread", "read", "dismissed"]),
    ("notification", "priority", PRIORITIES),
    ("scope", "status", &["planned", "active", "paused", "blocked", "done", "abandoned"]),
    ("decision", "status", &["proposed", "accepted", "rejected", "superseded", "repealed"]),
];

/// How an intention can have ended, under the Commons' `outcome` of `records.closed`.
const OUTCOMES: &[&str] = &["fulfilled", "withdrawn"];

/// What a store may hold: the components of `minted` by their old ids, fwd's own by their labels, and the built-in
/// ones; the words that fwd reads, where a property holds one of a fixed set; and the kinds of record that a
/// placement places.
///
/// # Panics
/// Where `minted` has no line for one of the components `cognition.intention`, `text.quotation`, `git.repository`
/// and `records.closed`.
pub fn known(minted: &Minted) -> Known {
    use SystemModel::*;
    let own = |label: &str| ComponentName::NodeMade(label.to_owned());
    let mut components = BTreeSet::from([System, Model, Property, ModelProperty].map(ComponentName::BuiltIn));
    let of_the_table = minted.lines.iter().filter(|line| line.of == Sort::Component);
    components.extend(of_the_table.map(|line| ComponentName::Minted(line.old)));
    components.extend(Kind::ALL.map(|kind| kinds::name(kind, minted)));
    components.extend([PROJECT, PLACEMENT, MIGRATED].into_iter().chain(FORMER_SHAPES).map(own));

    let fixed = |component, property: &str, words: &[&str]| FixedWords {
        component,
        property: property.to_owned(),
        words: words.iter().map(|word| word.to_string()).collect(),
    };
    let mut words: Vec<FixedWords> =
        WORDS.iter().map(|(label, property, words)| fixed(own(label), property, words)).collect();
    words.push(fixed(ComponentName::Minted(minted.component("records.closed").old), "outcome", OUTCOMES));

    let placed = Kind::ALL.into_iter().filter(|kind| kind.is_placed());
    let placed = PlacedKinds { by: own(PLACEMENT), marks: placed.map(|kind| kinds::name(kind, minted)).collect() };
    Known { components, words, placed }
}

#[cfg(test)]
mod tests;
