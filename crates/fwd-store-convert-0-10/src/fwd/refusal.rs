//! Why a store of fwd's is not converted.

use std::fmt;
use std::mem::discriminant;

use super::expected::bound::MOST;
use super::former::kinds::Kind;
use super::plan::not_carried::WhyLeft;
use crate::carry::by_sort::write_by_sort;
use crate::carry::c8df01cc::shapes::Id32;
use crate::carry::c8df01cc::survey::{StateTextError, Unknown};
use crate::carry::change::WriteError;
use crate::carry::translation::{Refused, TranslationError};

#[derive(Debug, thiserror::Error)]
pub enum Refusal {
    // Of what the store holds as a whole.
    #[error(transparent)]
    Unknown(Unknown),
    #[error("component {component} has the label {label:?}, which another has once the store is carried")]
    LabelTwice { label: String, component: Id32 },
    #[error("declaration {declaration} is the second of a property called {property}")]
    NameTwice { property: String, declaration: Id32 },
    #[error("the store's component {component} has no property {property}, which every build that made the one defined with it")]
    NotDefined { component: &'static str, property: &'static str },
    #[error(
        "the store holds messages and no component `placement` with a `project`, which a message's project goes to"
    )]
    MessagesAndNoPlacement,

    // Of a record that is not carried.
    #[error("the store does not hold {id}, which every store that fwd wrote on its former pin holds")]
    MintedNotInStore { id: Id32 },
    #[error("record {record} is not carried ({reason}), and holds more than what makes it one")]
    MoreThanLeft { record: Id32, reason: WhyLeft },
    #[error("record {record} is in the system component and is not the one plain root of a store")]
    NoPlainRoot { record: Id32 },
    #[error("record {record} names {root} as the system root, which is not this store's")]
    OfAnotherRoot { record: Id32, root: Id32 },
    #[error("record {record} was made outside a node, and is not one that the Commons minted")]
    MadeOutside { record: Id32 },

    // Of what a record is.
    #[error("record {record} is of no kind that fwd writes")]
    OfNoKind { record: Id32 },
    #[error("record {record} is of two kinds or more")]
    OfSeveralKinds { record: Id32 },
    #[error("project {record} has no UUID")]
    ProjectWithoutUuid { record: Id32 },
    #[error("project {record}: {error}")]
    ProjectNotRead { record: Id32, error: StateTextError },
    #[error("{kind} {record} names no project that is carried")]
    OfNoProject { record: Id32, kind: Kind },
    #[error("record {record} names two projects, {first} and {second}")]
    OfTwoProjects { record: Id32, first: Id32, second: Id32 },
    #[error("message {record} is in another component than fwd's own, and no rule says what it becomes")]
    MessageInAnotherComponent { record: Id32 },

    // Of a hold.
    #[error("task {task} is on hold and its reason is blank")]
    HoldWithoutReason { task: Id32 },
    #[error("task {task} is on hold and has no status")]
    HoldOnNoStatus { task: Id32 },
    #[error(
        "task {task} is on hold and its assignee, or who made it where it has none, is no principal that is carried, so its reason would be the words of nobody"
    )]
    HoldByNobody { task: Id32 },
    #[error("task {task} was put on hold at {time}, which is more milliseconds than fwd can store")]
    HoldAtNoTime { task: Id32, time: u64 },
    #[error(
        "message {message} says already that it is the reason of a hold, which no build before the conversion wrote"
    )]
    HeldAlready { message: Id32 },

    // Of the carrying itself.
    #[error("{0}")]
    Carrying(Refused),
    #[error(transparent)]
    NotTwiceAlike(TranslationError),

    // Of what the conversion adds.
    #[error("the store defines no {component}.{property} that is a {value_type} of the backend {backend}, and the conversion writes under it")]
    NoPlaceFor { component: &'static str, property: &'static str, backend: &'static str, value_type: &'static str },
    #[error("component {component} has the label `migrated` and is not the mark that fwd knows, whose one property is the string `migration`")]
    AnotherMark { component: Id32 },
    #[error("what the conversion adds is not written: {0}")]
    NotAdded(WriteError),

    // Of what fwd reads in the new store.
    #[error("{kind} {record} would not be in the component {component}, and so in no list")]
    LacksComponent { kind: Kind, record: Id32, component: &'static str },
    #[error("{kind} {record} would have no {property}, which fwd reads of each")]
    LacksValue { kind: Kind, record: Id32, property: &'static str },
    #[error("task {record} has labels that are no array of strings")]
    LabelsAreNoStrings { record: Id32 },
    #[error(
        "{count} records of the kind {kind} in project {project}, where no more than {} can be read at once",
        MOST
    )]
    TooManyInAProject { kind: Kind, project: String, count: usize },
    #[error(
        "{count} records of the kind {kind} in all projects, which fwd reads at once, where no more than {} can be",
        MOST
    )]
    TooManyInAll { kind: Kind, count: usize },
    #[error("no message would hold a value for {property}, by which fwd selects messages, and the store of {records} records is too large for such a selection")]
    NoHolder { property: &'static str, records: usize },
}

impl Refusal {
    /// Whether two are for one sort of thing, so that a person can be told of the first and how many follow.
    fn is_of_the_sort_of(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Carrying(a), Self::Carrying(b)) => discriminant(&a.refusal) == discriminant(&b.refusal),
            // Each is for all the records it is of, and says how many they are.
            (Self::Unknown(_), Self::Unknown(_)) => false,
            (a, b) => discriminant(a) == discriminant(b),
        }
    }
}

/// Everything that refuses a store, each with what was met.
#[derive(Debug)]
pub struct Refusals(pub Vec<Refusal>);

impl fmt::Display for Refusals {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write_by_sort(f, &self.0, Refusal::is_of_the_sort_of)
    }
}

impl std::error::Error for Refusals {}
