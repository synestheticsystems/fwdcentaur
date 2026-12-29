//! What the judge finds: which check does not hold, and where. A finding never says a value.

use std::collections::BTreeMap;
use std::path::Path;

use crate::store::Id;

macro_rules! checks {
    ($($check:ident => $says:literal,)+) => {
        /// Everything the judge checks. Each holds for a store that may be used.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub enum Check { $($check,)+ }

        impl Check {
            pub const ALL: &'static [Check] = &[$(Check::$check,)+];

            /// What is wrong where the check does not hold.
            pub fn says(self) -> &'static str {
                match self { $(Check::$check => $says,)+ }
            }
        }
    };
}

checks! {
    // A store by itself.
    Undecodable => "a stored blob does not decode, or does not encode back to its bytes",
    EventIdNotItsHash => "an event's id is not the hash of the event",
    CreationNamesAnotherRecord => "a creation event's id is not its record's",
    NotOneCreationEvent => "a record has no creation event, or more than one",
    CreationWithParents => "a creation event names a parent",
    UpdateWithoutParents => "an update names no parent",
    ParentNotOfTheRecord => "a parent is no event of the same record",
    ParentAtAnotherGeneration => "a parent stands at another generation than the event says",
    HeadNotTheLastEvents => "a head is not the events of the record that no other event names",
    RecordWithoutState => "a record has events and no state",
    StateWithoutEvents => "a state has no events",
    KeyNotInCatalog => "a value or a text stands under a key that the catalog does not define",
    KindNotAsDeclared => "a value is of another kind than its property's definition declares",
    BackendNotAsDeclared => "a value or a text is kept another way than its property's definition declares",
    PresentValueNotOfEvents => "a present value is not what the record's events give",
    TextNotOfEvents => "a present text is not what the record's events give",
    Attested => "an event or a state is attested",
    AuthorNamed => "an event names an author",
    TableOfNoComponent => "a table is none of the engine's and is no component's",
    ComponentNotInCatalog => "a record is in a component that the catalog does not define",
    LabelOfTwoComponents => "two components have one label",
    FileDamaged => "SQLite's integrity check does not say ok",
    OrderedMapHoldsEntries => "the engine's ordered maps hold entries, which nothing of fwd's writes",
    SettingBesideTheVersion => "the engine's settings hold more than the version of its protocol",
    TriggerOrView => "the store has a trigger or a view, and the engine makes neither",
    RecordedTwice => "a record has two states, or a membership, a component's table or a property's column is listed twice",
    MembershipRowsNotOfEvents => "the engine's list of memberships is not what the events add",
    TableRowsNotTheMembers => "a component's table does not have one row for each member",
    ColumnNotThePresentValue => "a column of a component's table does not hold the present value",
    PresentValueWithoutColumn => "a present value has no column in a component's table",
    ColumnOfNoProperty => "a column of a component's table is no property's and not the id's",
    IdInAnotherColumn => "the engine's map gives the id of a component's records another column than `id`",
    NamedAfterAnId => "a table or a column is named after an id",

    // The folder around the store.
    SignpostMissing => "the file that tells a build of fwd where the store is now does not begin as it must",
    FileMissing => "a file of the old folder is not in the new one",
    FileDiffers => "a file of the new folder is not the old one byte for byte",
    FileAdded => "the new folder holds a file that the old one does not account for",
    FolderMissing => "a folder in the old folder is not in the new one",
    FolderAdded => "a folder in the new folder is not in the old one",
    PermissionsDiffer => "something in the new folder does not have the permissions of what it comes of",
    CheckoutsNotJson => "a list of checkouts is no JSON, or gives a key twice",
    NeitherFileNorFolder => "something in a folder is neither a file nor a folder, and nothing says what becomes of it",

    // The definitions, in the old catalog and in the new.
    OldDefinitionNotAsListed => "a minted definition of the old catalog is not what the table says of it",
    NewDefinitionNotAsListed => "a minted definition of the new catalog is not what the table says of it",
    NewDefinitionNotAsMinted => "a definition of the new catalog is not what its mint file says",
    DefinitionMissing => "the new catalog lacks a definition that it must hold",
    DroppedPropertyHeld => "the old store holds something under a property that the new Commons does not have",
    NameOfTwoProperties => "two properties of one of fwd's own components in the old catalog have one name",
    PlacementNotDefined => "the old store holds messages and does not define what places a record in a project",
    EdgeKindInNewStore => "the new store holds a kind of edge",

    // The pairs.
    OldNonceShared => "two old events share a nonce",
    NewNonceShared => "two new events share a nonce",
    PartnersOfDifferentKinds => "a creation event and an update are partners",
    TimestampsDiffer => "partners bear different timestamps",
    RecordsNotPartners => "partners are events of records that are not partners",
    ParentsNotPartners => "the parents of partners are not partners at the same generations",
    NumberOfEventsDiffers => "a carried record has not as many events as the old one, or one more to put it on hold",
    OldRecordWithoutPartner => "an old record that must be carried has no partner",
    OldEventWithoutPartner => "an event of a carried record has no partner",
    RecordNotCarriedHasPartner => "an old record that must not be carried has a partner",
    RecordNotCarriedHoldsMore => "an old record that is not carried holds more than its reason accounts for",
    NewRecordWithoutPartner => "a new record has no partner and is none that may be added",
    NewEventWithoutPartner => "an event of a carried record has no partner and is none that may be added",

    // What was added.
    AddedRecordWithSecondEvent => "an added record has more than its creation event",
    AddedRecordNotOfItsShape => "an added record's event is not one change, one edit and the memberships of its kind",
    AddedValueDiffers => "a value or a text of an added record is not what the old store gives for it",
    AddedAtAnotherTime => "an added event bears another time than the old store gives for it",
    MarkNotDefined => "the mark of what fwd's own programs added is not defined as fwd defines it",
    NotOfOneProject => "an old record names no project, or two, so no former id could lead to what it became",
    FormerIdMissing => "nothing in the new store leads from the id of an old record",
    FormerIdTwice => "two added former ids hold the id of one old record",
    FormerIdOfNothing => "an added former id holds no id of an old record that needs one",
    FormerIdNotItsOwn => "a former id is the id of a record too, or leads to two",
    FormerIdBeginsAsAnother => "the first characters of a former id lead to two records of its project",
    NotOneCommentOfAHold => "a held task does not have one comment that says why",
    HoldOfNobody => "an old task on hold names no principal who is carried, so its comment has nobody to be by",
    CommentOfNoHold => "a comment that says why a task was held is on one that was not",
    StatusEventDiffers => "the event that puts a task on hold does something else, or does not follow all others",

    // What an event does.
    MembershipsDiffer => "the new event does not add the memberships that the old one's become",
    OperationsDiffer => "the new event does not have the old one's operations in their order",
    EventLeftWithNothing => "nothing is left of what an old event did",
    EntryMissing => "an entry of the old event is not in the new one",
    EntryAdded => "the new event has an entry that the old one does not account for",
    TextEditDiffers => "the new event does not make the old one's edit of the texts",
    DescriptionSetTwice => "an old event sets a description twice, or beside an edit of a text",
    DescriptionSetOnTwoBranches => "two old events set a description and neither follows the other",
    DescriptionDiffers => "a description after an event is not what the old event set",

    // A message's edit and its resolving.
    MessageInAnotherComponent => "an old message is in a component besides its own",
    NameWithoutTime => "an old event says who edited or resolved a message, and neither it nor one before it says when",
    EditCleared => "an old event takes back that a message was edited",
    FirstTimeTwice => "two old events each edit or resolve a message first",
    ResolvedInAnotherStatus => "an old message was resolved at a time and has another status",

    // What fwd reads of the new store.
    NotInEveryComponentOfItsKind => "a record is not in every component that fwd reads its kind by",
    ProjectWithoutUuid => "a project has no UUID of its own, so its records are not counted",
    TooManyOfAKind => "there are more records of a kind than fwd reads at once",
    EditedOrResolvedDiffer => "the messages that say they were edited, or resolved, are not those that were",
    SelectedByNothing => "no message has a value that fwd selects messages by, in a store too large to load whole",

    // What a value says.
    ValueDiffers => "a value is not the old one",
    ReferenceDiffers => "a reference does not name the partner of the record the old one named",
    JsonIdDiffers => "an id in a JSON value is not the partner's",
    JsonKeyIsAnId => "a key of a JSON value is the id of an old record",
    NamesARecordNotCarried => "a value holds the id of an old record that has no partner",
    AnchorKeyNotOfItsAnchor => "an anchor's key is not made of the anchor's own values",
    FormerIdLeadsElsewhere => "a former id does not lead to the partner of the record it led to",

    // What stands at present.
    ComponentsDiffer => "a new record is not in the components that the old one's become",
    HeadsDiffer => "a new head is not the partners of the old one",
    PresentValueMissing => "a present value of the old record is not in the new one",
    PresentValueAdded => "the new record has a present value that the old one does not account for",
    PresentValueByAnotherEvent => "a present value was not written by the partner of the event that wrote it",
    PresentTextDiffers => "a present text of the new record is not the old one's",
}

/// One place where a check does not hold.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Finding {
    pub check: Check,
    /// The record or the event of the old store that it is about, where there is one.
    pub old: Option<Id>,
    pub new: Option<Id>,
    /// The property, the component, the table or the column it is about, by name.
    pub name: Option<String>,
}

/// A record or an event of the old store beside its partner, for the findings about the two.
#[derive(Clone, Copy, Debug)]
pub struct Pair {
    pub old: Id,
    pub new: Id,
}

/// Which of the two stores a record or an event is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Old,
    New,
}

/// What was found and what was counted.
#[derive(Default)]
pub struct Findings {
    found: Vec<Finding>,
    counts: BTreeMap<String, u64>,
}

impl Findings {
    /// What is wrong with one store by itself; `id` is of a record or an event of it.
    pub fn in_store(&mut self, check: Check, side: Side, id: Option<Id>, name: Option<String>) {
        let (old, new) = match side {
            Side::Old => (id, None),
            Side::New => (None, id),
        };
        self.found.push(Finding { check, old, new, name });
    }

    /// What is wrong with something in a data folder, by its path from there.
    pub fn in_folder(&mut self, check: Check, side: Side, path: &Path) {
        self.in_store(check, side, None, Some(path.to_string_lossy().into_owned()));
    }

    pub fn between(&mut self, check: Check, pair: Pair) {
        self.found.push(Finding { check, old: Some(pair.old), new: Some(pair.new), name: None });
    }

    pub fn between_named(&mut self, check: Check, pair: Pair, name: String) {
        self.found.push(Finding { check, old: Some(pair.old), new: Some(pair.new), name: Some(name) });
    }

    pub fn count(&mut self, what: impl Into<String>, number: u64) {
        *self.counts.entry(what.into()).or_default() += number;
    }

    pub fn are_none(&self) -> bool {
        self.found.is_empty()
    }

    /// What was found, in the order of the checks and then of the ids, and what was counted, by name.
    pub fn into_parts(mut self) -> (Vec<Finding>, BTreeMap<String, u64>) {
        self.found.sort();
        self.found.dedup();
        (self.found, self.counts)
    }
}
