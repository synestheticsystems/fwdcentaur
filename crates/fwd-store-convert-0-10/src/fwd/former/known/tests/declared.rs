//! What a store may hold, held to what fwd declares: a kind of record or a word that it gains and that is not
//! known here would refuse a store that it reads, and one that it loses would be carried for nobody.

use std::collections::BTreeMap;

use ankurah::BaseComponent;
use ankurah_commons::records::Closed;
use fwd_core::intentions::Outcome;
use fwd_core::model::*;
use fwd_core::project_graph::components_in_project;

use super::*;
use crate::fwd::commons::NAMESPACE;

/// fwd holds memories and the active hours of a session only since the format changed, so no store of the
/// former one has their components.
#[test]
fn every_component_of_fwds_own_but_a_memorys_and_an_active_hours_is_known_and_beyond_them_only_those_of_the_builds_before_the_commons(
) {
    let mut declared: BTreeSet<&str> = components_in_project().iter().map(|component| component.label).collect();
    let [project, mark, message, memory] =
        [Project::descriptor(), Migrated::descriptor(), MessageRouting::descriptor(), Memory::descriptor()]
            .map(|component| component.label);
    // The one of a message names no project, and keeps the label that the whole of a message had.
    assert_eq!(message, "message");
    for label in [project, mark, message, memory] {
        assert!(declared.insert(label), "{label} names its project");
    }
    let active_hour = ActiveHour::descriptor().label;
    let known = known(&Minted::of_the_table().unwrap()).components;
    let node_made = known.iter().filter_map(|component| match component {
        ComponentName::NodeMade(label) => Some(label.as_str()),
        _ => None,
    });
    let node_made: BTreeSet<&str> = node_made.collect();
    assert_eq!(declared.difference(&node_made).copied().collect::<Vec<_>>(), [active_hour, memory]);
    let former = [
        "intention-graph.intention",
        "records.attribution",
        "records.closure",
        "records.creation",
        "records.last_edit",
        "repo",
    ];
    assert_eq!(node_made.difference(&declared).copied().collect::<Vec<_>>(), former);
}

/// Every word of `$words`, as fwd writes and reads it. One that is not named here does not compile.
macro_rules! every_word {
    ($words:ident { $($word:ident),* $(,)? }) => {{
        let _is_named = |word: $words| match word {
            $($words::$word => {})*
        };
        BTreeSet::from([$($words::$word),*].map(|word| word.to_string()))
    }};
}

/// Every word of the property `$property`, as `$component` declares it, under the label of the component and the
/// name of the property.
macro_rules! declared {
    ($component:ident.$property:ident: $words:ident $every:tt) => {{
        let _is_of_those_words = |record: &$component| -> Option<$words> { record.$property.into() };
        (($component::descriptor().label, stringify!($property)), every_word!($words $every))
    }};
}

fn declared_words() -> BTreeMap<(&'static str, &'static str), BTreeSet<String>> {
    BTreeMap::from([
        declared!(Principal.kind: PrincipalKind { Human, Agent }),
        declared!(Principal.agent_role: AgentRole { Lead, Triage, Implementer, Reviewer }),
        declared!(Task.status: TaskStatus {
            Proposed, Open, InProgress, OnHold, InReview, Done, Cancelled, Rejected,
        }),
        declared!(Relation.kind: RelationKind {
            DependsOn, SubtaskOf, MotivatedBy, DiscoveredFrom, RelatesTo, Supersedes, Duplicates, AnchoredAt,
            AssignedTo, AttachedTo, TouchedBy, Concerns, Cites, WorkedIn, StepOf, Mention,
        }),
        declared!(Relation.status: RelationStatus { Proposed, Accepted, Retracted, Rejected, Resolved }),
        declared!(CodeAnchor.side: DiffSide { Base, Modified, Worktree }),
        declared!(MessageRouting.priority: MessagePriority { Now, Next, Later }),
        declared!(MessageRouting.status: MessageStatus { Active, Resolved, Deleted }),
        declared!(Notification.notification_type: NotificationType {
            TaskAssigned, TaskCommented, CodeCommented, Mentioned, QuestionAsked, Replied, TaskProposed, TaskCreated,
            TaskUnblocked, ReviewRequested, Digest, DecisionProposed, DecisionCommented, DecisionRepealed,
            DecisionSuperseded, StepAdded, IntentionCommented,
        }),
        declared!(Notification.status: NotificationStatus { Unread, Read, Dismissed }),
        declared!(Notification.priority: MessagePriority { Now, Next, Later }),
        declared!(Scope.status: ScopeStatus { Planned, Active, Paused, Blocked, Done, Abandoned }),
        declared!(Decision.status: DecisionStatus { Proposed, Accepted, Rejected, Superseded, Repealed }),
    ])
}

#[test]
fn the_words_of_each_property_are_those_that_fwd_reads() {
    let minted = Minted::of_the_table().unwrap();
    let mut declared: BTreeMap<_, _> = declared_words()
        .into_iter()
        .map(|((label, name), words)| ((label.to_owned(), name.to_owned()), words))
        .collect();
    // The Commons keep the outcome of what was closed as a text, which fwd reads as the word of an intention's end.
    let closed = Closed::descriptor().label.strip_prefix(NAMESPACE).unwrap().to_owned();
    declared.insert((closed, "outcome".into()), every_word!(Outcome { Fulfilled, Withdrawn }));

    let known = known(&minted).words.into_iter().map(|FixedWords { component, property, words }| {
        let label = match component {
            ComponentName::NodeMade(label) => label,
            ComponentName::Minted(id) => minted.lines.iter().find(|line| line.old == id).unwrap().label.clone(),
            other => panic!("{other} has no property of fixed words"),
        };
        ((label, property), words)
    });
    assert_eq!(known.collect::<BTreeMap<_, _>>(), declared);
}
