//! fwd's own components, and the reads that name them beside the Commons'. A record is one entity
//! of one component or of several: a task carries fwd's [`Task`] and the Commons' components that
//! [`TaskParts`] reads, and a scope and a decision each carry fwd's own and the Commons' `Title`.
//! Shapes and reasons are in docs/design/data-model.md; the message, notification and task shapes
//! follow the simplikeys models Daniel pointed at (durable, visible messages and tasks with one status
//! field; thin per-recipient notifications with Json `target` and `originator` refs; Json `context`
//! maps).
//!
//! A daemon keeps every project it hosts in one node and one store (docs/DECISIONS.md, D135), so
//! every record of a project's work names its [`Project`] in a `project` field, set when the record is
//! made: that of fwd's own component of the kind, or of the [`Placement`] beside components that have
//! none, as a message's have not. Only a task's move to another project (`crate::task_move`) changes
//! it, for the task and what belongs to it. The field groups a project's records: the project's graph
//! (`crate::project_graph`) adds it to every list, every live query and every creation, while the ids
//! one record holds of another are followed whichever project that other is in (D176).
//!
//! Enumerations (`string_enum_property!`) are stored as their snake_case names (`"in_progress"`), so predicates read
//! `status = 'in_progress'` and unknown values survive as strings. Identity is the Ankurah
//! `EntityId`; there are no short ids in v1 (docs/DECISIONS.md, "Identifiers"), with one
//! exception: a decision also carries its project's number, which people cite as `D<number>`.

use ankurah::{
    property::{Json, Ref},
    Component, EntityId,
};
use ankurah_commons::records::{
    AcceptanceCriteriaView, DescriptionView, LabelsView, PriorityView, ReasonView, TitleView,
};
use serde::{Deserialize, Serialize};

mod stored_json;
mod stored_relation_kind;

pub(crate) use stored_json::{stored_json, stored_json_text};
pub use stored_relation_kind::{ChangeRefused, RelationsOfUnknownKinds, StoredRelationKind};

/// Implements `ankurah::Property` for a unit enum by storing its strum `Display` string and
/// parsing it back with `FromStr`. Used instead of `#[derive(Property)]`, which stores the
/// serde JSON encoding (`"\"open\""`) and makes predicates awkward.
macro_rules! string_enum_property {
    ($t:ty) => {
        impl ::ankurah::Property for $t {
            // Stored as its strum string, so the catalog records the property as a string.
            const VALUE_TYPE: &'static str = "string";

            fn into_value(&self) -> Result<Option<::ankurah::value::Value>, ::ankurah::property::PropertyError> {
                Ok(Some(::ankurah::value::Value::String(self.to_string())))
            }
            fn from_value(value: Option<::ankurah::value::Value>) -> Result<Self, ::ankurah::property::PropertyError> {
                match value {
                    Some(v) => v.parse_as_string().map_err(|_| ::ankurah::property::PropertyError::InvalidValue {
                        value: v.to_string(),
                        ty: stringify!($t).to_owned(),
                    }),
                    None => Err(::ankurah::property::PropertyError::Missing),
                }
            }
        }
    };
}

// ---------------------------------------------------------------------------------------------
// Project

/// One project of the daemon's node: one entity per project, which every record of the components
/// below names. Made by the daemon as it first hosts the project, from this machine's index
/// (`projects.toml`). fwd's own plain component: who belongs to a project is said by its
/// principals, each of which is someone's part in one project.
#[derive(Component, Debug, Clone, Serialize, Deserialize)]
pub struct Project {
    /// The project's public name, which never changes: the UUID that the index, every repository's
    /// `.fwd/project.toml` and the page's addresses carry, as hyphenated lowercase text.
    pub uuid: String,
    /// What people call the project, as the index names it (`fwd project rename`).
    #[active_type(LWW)]
    pub name: String,
}

// ---------------------------------------------------------------------------------------------
// Principal

#[cfg_attr(feature = "wasm", ::wasm_bindgen::prelude::wasm_bindgen)]
#[cfg_attr(feature = "uniffi", derive(::uniffi::Enum))]
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, strum::Display, strum::EnumString,
)]
#[strum(serialize_all = "snake_case")]
pub enum PrincipalKind {
    Human,
    Agent,
}
string_enum_property!(PrincipalKind);

/// The role an agent selects for its own principal, from this fixed set, as it names itself (`fwd
/// principal add --role`) or later (`fwd principal role`); a person holds none, and no role is ever
/// read from a handle (Daniel, 2026-09-29: "probably best to have the set of selectable roles be
/// fixed: lead, triage, implementer, reviewer - and require each agent to select one, allowing only
/// one lead", which docs/DECISIONS.md, D119, reads as one lead per session or worktree, not per
/// project; docs/design/agents-and-inbox.md, "Roles"). Of the principals that are not retired, a
/// scope has at most one triage agent and a project one that serves it whole (docs/DECISIONS.md,
/// D122; [`Principal::serves`]), and a project has as many leads as sessions coordinate its work,
/// one per session where fwd can tell the sessions apart (`ops::add_principal`, `ops::set_role`). A
/// principal whose stored role is a word outside the set reads as having none.
#[cfg_attr(feature = "wasm", ::wasm_bindgen::prelude::wasm_bindgen)]
#[cfg_attr(feature = "uniffi", derive(::uniffi::Enum))]
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, strum::Display, strum::EnumString,
)]
#[strum(serialize_all = "snake_case")]
pub enum AgentRole {
    /// Coordinates the project's work with its person. No rule routes to it for its role: it hears
    /// what is addressed to it and what mentions it, and fwd tells it how to spawn a triage agent
    /// while no triage agent answers first for the scope it works in (`guidance`).
    Lead,
    /// Answers first for the scopes it serves, or, endorsed, for the whole project
    /// ([`Principal::serves`]): the questions asked of no one in particular about their work reach
    /// it, and so does everything that reached the supervisors until 2026-09-29, comments on tasks
    /// and on code, proposals, reviews and unblocked tasks nobody holds (`routing`, `Why::Triage`).
    /// Until 2026-09-30 a project had at most one, which answered first for all of it.
    Triage,
    /// Owns a scope and works tasks.
    Implementer,
    /// Reviews what it is asked to review. No rule routes to it for its role: it hears what is
    /// addressed to it and what mentions it.
    Reviewer,
}
string_enum_property!(AgentRole);

/// A person or an agent identity. Agents are principals in their own right so attribution and
/// inboxes work the same way for both. A principal is someone's part in one project, with its role
/// and its inbox there, so a person or an agent in two projects is two principals with one handle.
#[derive(Component, Debug, Clone, Serialize, Deserialize)]
pub struct Principal {
    /// The project the record belongs to, set when it is made; only a move to another project
    /// changes it.
    pub project: Ref<Project>,
    #[active_type(LWW)]
    pub kind: PrincipalKind,
    /// A name, not a key, which several principals may share: the GitHub login for people
    /// ("dnorman"), the name an agent gave itself ("impl-alice", "triage-bot").
    #[active_type(LWW)]
    pub handle: String,
    #[active_type(LWW)]
    pub display_name: String,
    /// The person's account elsewhere (docs/DECISIONS.md, D59): on a server that people sign in to, the
    /// id of their person record there (`crate::signed_in`). None on every other principal.
    #[active_type(LWW)]
    pub auth_subject: Option<String>,
    /// The role an agent selected; none for a person, and for an agent made before the roles were
    /// a fixed set that has not selected one, whose writes are refused until it does.
    #[active_type(LWW)]
    pub agent_role: Option<AgentRole>,
    /// False once retired (`fwd principal retire`): the principal stays, so that what it did is
    /// still attributed to it, and no picker offers it and no rule reaches it for its role.
    pub active: bool,
    /// Whether the principal belongs to the project it names, which is what the page's
    /// pickers offer (docs/design/agents-and-inbox.md, "Who belongs to a project"): true for a
    /// person from `fwd init`, for an agent from `fwd principal add`, by which it names itself, and
    /// for any principal from its first command that writes work into the project; false for the
    /// person a command that only reads brought into a project they never joined, and for an agent
    /// recorded as having only read, or only written messages, there. None on a principal recorded
    /// before the field existed (2026-09-29), which belongs while it is active (`ops::belongs`).
    #[active_type(LWW)]
    pub member: Option<bool>,
    /// The agent whose commands act as this principal, by its subject, `<issuer>:<key>/<agent>`:
    /// its session's id, then its own id there (`fwd_core::subject`), so that what an agent writes
    /// is attributed to that agent (docs/design/agents-and-inbox.md, "An agent's identity"): set as
    /// an agent names itself (`fwd principal add`), or takes over a principal no agent is bound to,
    /// once (`fwd principal bind`), or as the person binds a lead to one (`fwd admin bind`). None
    /// for a person, for an agent principal no agent is bound to, and on a principal recorded
    /// before the field existed (2026-09-29).
    #[active_type(LWW)]
    pub subject: Option<String>,
    /// The principal that took over this one's job when an agent was relaunched to carry it on
    /// (`fwd principal succeed`; docs/DECISIONS.md, D114): this one was retired as it was set, and
    /// routing delivers to the successor whatever would reach it (`routing::Successors`). None for
    /// a principal no one succeeded, and on one recorded before the field existed (2026-09-29).
    pub succeeded_by: Option<Ref<Principal>>,
    /// What a triage agent answers first for (docs/DECISIONS.md, D122: "it should be effectively
    /// per scope"; `ops::Serving`), as JSON text: `{"scopes": ["<scope id>", ...]}`, the scopes it
    /// serves, and `"project_wide": true` where it is endorsed to serve the whole project, which
    /// takes what no scope's own triage agent does. Text rather than a `Json` field because
    /// Ankurah's Component derive gives every field a getter for the page's wasm build, and an
    /// optional `Json` has none (as of Ankurah 0.10.2), while a field added after principals were
    /// written must be optional, so that those read it as none. Kept on the principal, as a task's
    /// assignee is on the task (docs/DECISIONS.md, D45), so that the one write that gives an agent
    /// triage says what it serves, succession moves it with the role in one transaction, and the
    /// page reads it from the principals it holds. None for every other principal, for a triage
    /// agent that serves nothing, which receives nothing for its role, and on a principal recorded
    /// before the field existed (2026-09-30), the triage agents of then among them, until their
    /// leads bind or endorse them (`fwd principal scope`).
    #[active_type(LWW)]
    pub serves: Option<String>,
    /// When the principal last wrote to the graph, in milliseconds since the epoch by the writer's
    /// clock, so that the pickers and `fwd principal list` show an agent quiet for twelve hours as
    /// dormant, below the others (docs/DECISIONS.md, D123; `dormancy`). `dormancy::wrote` stamps
    /// it after each write: the CLI after every command that writes work or changes a principal,
    /// and the page and the extension after each of their writes; an agent that names itself, anew
    /// or as a successor, has it from the moment its principal is made (`ops::add_principal`,
    /// `ops::add_successor`). Stored rather than read from what the principal wrote, because a
    /// task's changes after its creation and a principal's changes record no author and no time
    /// that a reader could find. None on a principal recorded before the field existed
    /// (2026-09-30), which reads as dormant until its next write, and on a person no write has
    /// stamped yet.
    #[active_type(LWW)]
    pub last_active: Option<i64>,
}

// ---------------------------------------------------------------------------------------------
// Task

/// Where a task stands, its statuses in the order of a task's life. It moves by the rules' table alone
/// (`rules::transition`).
#[cfg_attr(feature = "wasm", ::wasm_bindgen::prelude::wasm_bindgen)]
#[cfg_attr(feature = "uniffi", derive(::uniffi::Enum))]
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Serialize,
    Deserialize,
    strum::Display,
    strum::EnumString,
    strum::EnumIter,
)]
#[strum(serialize_all = "snake_case")]
pub enum TaskStatus {
    /// "I think this should exist; tell me if not": drawn as a ghost, never ready.
    Proposed,
    /// Sanctioned, not started.
    Open,
    /// Started; starting sets the assignee to whoever started it.
    InProgress,
    /// Parked for a reason, which a comment on the task gives (`crate::hold`): nobody works on it until
    /// it is started, released or otherwise moved (D281, "A task on hold has the status on hold: it is
    /// in progress nowhere"; D293, "Hold is a status of a task and means stop working on it. Task has
    /// no hold field, and why a task is held is said in a comment").
    OnHold,
    /// Submitted with evidence; awaiting acceptance.
    InReview,
    Done,
    /// Was sanctioned, then abandoned, with reason.
    Cancelled,
    /// A proposal that was declined, with reason.
    Rejected,
}
string_enum_property!(TaskStatus);

impl TaskStatus {
    /// Every status a task may have, in the order of a task's life.
    pub fn all() -> impl Iterator<Item = TaskStatus> {
        <TaskStatus as strum::IntoEnumIterator>::iter()
    }
}

/// The unit of work: what fwd itself says of a task, beside what the Commons' components on the
/// same entity say, all of which every task carries ([`TaskParts`]). Its title is a `Title`. Three
/// texts answer three questions: what, in its `Description`; why, in its `Reason`; and how we will
/// know it is done, in its `AcceptanceCriteria`. How urgent it is, is its `Priority`, and what kind
/// of work it is, its `Labels`. Here are its one status field; one optional assignee, the person or
/// agent doing it; and what only fwd keeps. Where the work happens is a `worked_in` relation to a
/// scope; readiness is derived, never stored.
#[derive(Component, Debug, Clone, Serialize, Deserialize)]
pub struct Task {
    /// The project the record belongs to, set when it is made; only a move to another project
    /// changes it.
    pub project: Ref<Project>,
    #[active_type(LWW)]
    pub status: TaskStatus,
    /// Who is doing the work: a field, never an edge, and optional, since a task may wait for
    /// someone to take it (docs/DECISIONS.md, "Assignment is an optional field on the task, never
    /// an edge", 2026-09-28). Starting a task sets it to whoever started it. A task written before
    /// the field existed reads as unassigned.
    pub assignee: Option<Ref<Principal>>,
    /// If true, Done requires `accept` by someone other than the submitter.
    pub needs_review: bool,
    /// Keeps a task filed early out of the views it would crowd until it is actionable
    /// (`rules::not_yet_due`): the instant it comes due, in milliseconds since the epoch, so that
    /// every machine reads one moment. None on a task with no such date, and on one written before
    /// the field existed.
    // TODO: split this into a component of its own (docs/DECISIONS.md, D151, "A task’s not-before date
    // lives on the Task model for now, with a TODO to split it into its own component").
    #[active_type(LWW)]
    pub not_before: Option<i64>,
    /// Who moved the task, kept so that later moves and routing can act on it, and read in Rust,
    /// never queried (docs/design/data-model.md, "Json fields"): who last set its assignee
    /// (`assigned_by`, or `"migration"` for one carried over from an `assigned_to`
    /// relation), whom routing leaves out of the notification the assignment causes;
    /// who submitted it (`submitted_by`), whom accepting refuses, and the evidence
    /// they gave (`evidence`), which the page shows; who approved it (`approved_by`),
    /// whom a review goes to when no triage agent can take it; and who accepted it
    /// (`accepted_by`). It also records the parent it was made under (`parent_id`),
    /// which its `subtask_of` relation says too. Nothing in it places the task in a scope: its
    /// accepted `worked_in` relations alone say where it is worked (docs/DECISIONS.md, D45,
    /// "Assignment is an optional field on the task, never an edge; the scope edge means where the
    /// work happens").
    pub context: Json,
    pub created_by: Ref<Principal>,
    pub created: i64,
    pub updated: i64,
    #[active_type(LWW)]
    pub closed: Option<i64>,
    #[active_type(LWW)]
    pub closed_reason: Option<String>,
}

/// The components every task carries beside its [`Task`], which a read of the whole task takes it by,
/// `(TaskView, TaskParts)`: its title, its what, its why, its done-when, its priority and its
/// labels (`ops::create_task`). A read that names one of them does not find a task that lacks it, so
/// a task carries each also where it has nothing to say: an empty text, no priority, an empty list.
/// A reader that names a task by its title alone reads `(TaskView, TitleView)`.
pub type TaskParts = (TitleView, DescriptionView, ReasonView, AcceptanceCriteriaView, PriorityView, LabelsView);

// ---------------------------------------------------------------------------------------------
// Relation

/// What a relation says of its two ends. A store may hold relations of kinds another build added, so a
/// read that must answer for every relation it meets reads the kind as a [`StoredRelationKind`]
/// ([`RelationView::stored_kind`]); a read that goes by the kinds it names, as the page's do, may read
/// `kind()` and skip a relation whose kind does not read.
#[cfg_attr(feature = "wasm", ::wasm_bindgen::prelude::wasm_bindgen)]
#[cfg_attr(feature = "uniffi", derive(::uniffi::Enum))]
#[cfg_attr(test, derive(strum::EnumIter))]
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, strum::Display, strum::EnumString,
)]
#[strum(serialize_all = "snake_case")]
pub enum RelationKind {
    /// Task -> Task: `from` is not ready until `to` is Done. Acyclic over accepted relations.
    DependsOn,
    /// Task -> Task: `from` is part of `to`. Acyclic.
    SubtaskOf,
    /// Task -> Task or Message: why this task exists, in graph form.
    MotivatedBy,
    /// Task -> Task or Message: the work that surfaced this task.
    DiscoveredFrom,
    /// any -> any: free association.
    RelatesTo,
    /// Task -> Task: lineage. Decision -> Decision: the new ruling replaces the old one, which is
    /// Superseded (`ops::supersede_decision` makes both changes at once).
    Supersedes,
    /// Task -> Task: lineage.
    Duplicates,
    /// Task -> CodeAnchor: the code this task concerns.
    AnchoredAt,
    /// Intention -> Principal: the intention is assigned to the principal, one of the principals it
    /// is assigned to, each by a relation of its own (`crate::intentions::assign`).
    AssignedTo,
    /// Memory -> Principal: the memory is attached to the principal, and so to the session its agent
    /// is of, each principal by a relation of its own (`crate::memories::attach`). Detaching
    /// retracts it with who, when and why on the relation itself, which stays.
    AttachedTo,
    /// Memory -> Principal: the memory bore on the principal's work when the relation was made, on
    /// what its `note` says (`crate::memories::touch`). `via` holds the scope the principal worked in
    /// and the work the note names. Never retracted.
    TouchedBy,
    /// Message -> Task, Relation, Scope or Intention: a comment linked to what it concerns. A comment
    /// on an intention is joined to it by one as it is written (`ops::Post::concerning`), which
    /// routing reads to tell whoever holds the intention (docs/DECISIONS.md, D274).
    Concerns,
    /// Task, Message or Decision -> Decision: `from` rests on the ruling, so it needs
    /// re-justifying when the ruling is repealed or superseded. Decision -> Task or Message: the
    /// ruling was made in that task's or that question's context.
    Cites,
    /// Task -> Scope: where the work on the task happens. At most one accepted per task. Who
    /// does the work is the task's `assignee`, not this edge.
    WorkedIn,
    /// Any entity -> Task: `from` is a step of the task, such as a highlight to look at, a
    /// message or another task. Checking the step moves the edge to Resolved; its `position`
    /// orders the task's checklist. Acyclic between tasks, like `subtask_of`. A highlight's steps
    /// and the first thread on the highlight move together (`rules::move_step_and_thread`).
    StepOf,
    /// Message -> any entity: the message's text names `to` inline (`@handle`, `[[id]]`,
    /// `[[D12]]`), one edge per reference, written with the text; `via` records that it was
    /// inline and its place among the message's references. From a `touched_by` relation, the words
    /// the memory was touched for name the task, the question or the intention `to`, with one edge
    /// for each, however often they name it.
    Mention,
}
string_enum_property!(RelationKind);

#[cfg_attr(feature = "wasm", ::wasm_bindgen::prelude::wasm_bindgen)]
#[cfg_attr(feature = "uniffi", derive(::uniffi::Enum))]
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, strum::Display, strum::EnumString,
)]
#[strum(serialize_all = "snake_case")]
pub enum RelationStatus {
    Proposed,
    Accepted,
    Retracted,
    Rejected,
    /// A `step_of` edge whose step is checked, with `closed_by` and `closed` saying who checked
    /// it and when; unchecking returns it to Accepted. No other kind takes it.
    Resolved,
}
string_enum_property!(RelationStatus);

/// An edge is an entity with two named endpoints and full provenance. Binary only in v1.
#[derive(Component, Debug, Clone, Serialize, Deserialize)]
pub struct Relation {
    /// The project the record belongs to, set when it is made; only a move to another project
    /// changes it.
    pub project: Ref<Project>,
    #[active_type(LWW)]
    pub kind: RelationKind,
    /// Named `from_id`/`to_id` because `from` is a reserved word in ankql predicates. Plain ids
    /// rather than `Ref<T>`: an endpoint may be a task, a message, a scope or an anchor, and a
    /// `Ref` needs one component. Stored identically (`Value::Ref`).
    pub from_id: EntityId,
    pub to_id: EntityId,
    #[active_type(LWW)]
    pub status: RelationStatus,
    pub created_by: Ref<Principal>,
    pub created: i64,
    /// What caused this assertion: `{"message_id": "..."}` or `{"actor_id": "..."}`.
    pub via: Json,
    #[active_type(LWW)]
    pub note: Option<String>,
    /// A `step_of` edge's place in its task's checklist: a fractional key compared as text, so a
    /// step can go between two others without renumbering them (`position.rs`). Steps sort by it,
    /// then by `created`, then by id; a step a client made without one sorts after those with one.
    /// None on every other kind.
    #[active_type(LWW)]
    pub position: Option<String>,
    pub closed_by: Option<Ref<Principal>>,
    #[active_type(LWW)]
    pub closed: Option<i64>,
    #[active_type(LWW)]
    pub closed_reason: Option<String>,
    /// When the memory an `attached_to` is of was last touched by an agent of the session it is
    /// attached to, in milliseconds since the epoch, set by the touch (`crate::memories::touch`), so
    /// that a reader of what a session has attached reads no touch. None before the first, and on every
    /// other kind. No read selects by it: until the first touch dates an attachment no relation of the
    /// store has it, and the store's engine answers a selection that names a property no record has by
    /// loading every record it holds (`crate::project_graph`, `conversations`).
    #[active_type(LWW)]
    pub last_used: Option<i64>,
}

// ---------------------------------------------------------------------------------------------
// CodeAnchor

/// Where an anchor's lines were chosen, so that the editor opens the anchor there again
/// (extensions/vscode/src/reveal.ts): on the file on disk, or on a side of a diff that shows a
/// revision of it. An anchor made on a revision (`fwd comment --against`: the index, HEAD or a
/// commit) has that revision's content for its basis.
#[cfg_attr(feature = "wasm", ::wasm_bindgen::prelude::wasm_bindgen)]
#[cfg_attr(feature = "uniffi", derive(::uniffi::Enum))]
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, strum::Display, strum::EnumString,
)]
#[strum(serialize_all = "snake_case")]
pub enum DiffSide {
    /// The left side of a diff, the older version: the index in the working tree's changes, HEAD
    /// in the staged changes, a commit's parent in that commit's changes.
    Base,
    /// The right side of a diff that shows a revision rather than the file on disk: the index in
    /// the staged changes, a commit in its own changes.
    Modified,
    /// The file on disk, in an editor of its own or on the working tree's side of its changes: the
    /// side of every anchor made before anchors on a revision existed (2026-09-29).
    Worktree,
}
string_enum_property!(DiffSide);

/// A run of an anchor's lines that stood the same way against HEAD and the index when the anchor
/// was made, so a span crossing staged and unstaged hunks can later be answered piece by piece
/// (`partial`) rather than all or nothing. Ranges are 0-based with the end exclusive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Piece {
    /// The run's lines in the basis.
    pub basis_lines: [i64; 2],
    /// The same lines in the HEAD blob of that moment, when they were committed there.
    pub head_lines: Option<[i64; 2]>,
    /// The same lines in the index blob of that moment, when they were staged there.
    pub index_lines: Option<[i64; 2]>,
}

impl Piece {
    /// Where the run's text stood, on an anchor made on `side`: `head` (committed), `index`
    /// (staged only), or in neither of them, `worktree` when the anchor was made on the file on
    /// disk, and `revision` when it was made on a revision whose lines neither HEAD nor the index
    /// held (a commit whose lines were changed since, or one on another branch).
    pub fn stage(&self, side: DiffSide) -> &'static str {
        if self.head_lines.is_some() {
            "head"
        } else if self.index_lines.is_some() {
            "index"
        } else if side == DiffSide::Worktree {
            "worktree"
        } else {
            "revision"
        }
    }
}

/// An interior sub-entity of a file: a line range of one version of the file (its basis) with an
/// identity of its own, or with no line range, the whole file at that version (Daniel,
/// 2026-09-28, "A whole-file reference is an anchor with no line range"). The version is named by
/// git's object id of the content the person was looking at, whether or not it was ever
/// committed, so the same span of the same content is the same anchor on every machine under one
/// record of the repository (`crate::anchoring::anchor_key`). Nothing here changes after creation,
/// except that an anchor made before these fields existed gains its key and basis once a checkout
/// can supply them. Where the span is now in another version is computed on demand and cached
/// outside the graph (`sidecar`). See docs/design/anchoring.md.
#[derive(Component, Debug, Clone, Serialize, Deserialize)]
pub struct CodeAnchor {
    /// The project the record belongs to, set when it is made; only a move to another project
    /// changes it.
    pub project: Ref<Project>,
    /// The repository the file is in, a record placed with the Commons' `git.Repository`: a plain
    /// id, stored as a `Ref` is, since that component generates no bindings for the page, which a
    /// `Ref` to it would need.
    pub repo: EntityId,
    /// Repo-relative, at the anchored version.
    #[active_type(LWW)]
    pub path: String,
    /// `fwd-anchor:1:` and the SHA-256 of the repository, the path, the basis and the line range
    /// (empty for a whole-file anchor): what makes creating the same anchor twice return the first.
    /// Absent on an anchor made before keys existed until a checkout supplies its basis.
    #[active_type(LWW)]
    pub anchor_key: Option<String>,
    /// `fwd-span:1:` and the SHA-256 of the anchored text with whitespace runs collapsed, for
    /// recognising two anchors on the same text. Absent on a whole-file anchor.
    #[active_type(LWW)]
    pub span_key: Option<String>,
    /// git's object id of the file content the anchor was made on (`git hash-object --path`, or
    /// the index blob when the file matched it; on a revision, that revision's blob of the file),
    /// written to the repository and pinned under `refs/fwd/basis/`. Its lines are the lines
    /// `start_line` and `end_line` count.
    #[active_type(LWW)]
    pub basis_blob: Option<String>,
    /// The file's HEAD blob when the anchor was made; absent when the file was untracked or the
    /// branch unborn.
    #[active_type(LWW)]
    pub head_blob: Option<String>,
    /// The file's index blob when the anchor was made; absent when it was not in the index.
    #[active_type(LWW)]
    pub index_blob: Option<String>,
    /// Whichever of `head_blob` and `index_blob` differs least from the basis, which
    /// `basis_patch` starts from; absent when neither existed.
    #[active_type(LWW)]
    pub nearest_blob: Option<String>,
    /// A unified diff taking `nearest_blob` (or an empty file, when there is none) to the basis,
    /// so a machine without the basis rebuilds it and checks its id; empty when the basis is the
    /// nearest blob, absent when it would exceed 256 KB or the file is not text.
    #[active_type(LWW)]
    pub basis_patch: Option<String>,
    /// The first cut's basis, on anchors made before `basis_blob` existed: the HEAD blob a
    /// selection unchanged since HEAD was mapped onto. Read to resolve and backfill those
    /// anchors; never written now.
    #[active_type(LWW)]
    pub blob_sha: Option<String>,
    /// The commit checked out when the anchor was made, if any.
    #[active_type(LWW)]
    pub commit_sha: Option<String>,
    /// Where the lines were chosen: the file on disk, or a side of a diff showing a revision.
    #[active_type(LWW)]
    pub side: DiffSide,
    /// 0-based, inclusive; 0 for a whole-file anchor.
    pub start_line: i64,
    /// 0-based, exclusive; 0 for a whole-file anchor, whose range is empty.
    pub end_line: i64,
    /// True for an anchor on the whole file, which has no line range. Absent on anchors made
    /// before whole-file anchors existed, all of which name lines.
    pub whole_file: Option<bool>,
    /// The exact selected lines; empty for a whole-file anchor.
    #[active_type(LWW)]
    pub anchored_text: String,
    /// Up to 3 lines each.
    #[active_type(LWW)]
    pub context_before: String,
    #[active_type(LWW)]
    pub context_after: String,
    /// The anchored lines as `[Piece]`: maximal runs that were committed, staged only, or in
    /// neither (only in the working tree, or on an anchor made on a revision, only in that
    /// revision) when the anchor was made. Empty for a whole-file anchor; absent on anchors made
    /// before pieces existed.
    pub pieces: Json,
    /// Optional tree-sitter path, later.
    #[active_type(LWW)]
    pub symbol_path: Option<String>,
    pub created_by: Ref<Principal>,
    pub created: i64,
}

// ---------------------------------------------------------------------------------------------
// Message

#[cfg_attr(feature = "wasm", ::wasm_bindgen::prelude::wasm_bindgen)]
#[cfg_attr(feature = "uniffi", derive(::uniffi::Enum))]
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, strum::Display, strum::EnumString,
)]
#[strum(serialize_all = "snake_case")]
pub enum MessagePriority {
    Now,
    Next,
    Later,
}
string_enum_property!(MessagePriority);

impl MessagePriority {
    /// The number a task stores for this word, so that a task's priority is given in the words a
    /// message's is (task YtkOevUc, "Give fwd task create and fwd ask one priority vocabulary"):
    /// now 1, next 2 and later 3, which the page shows as P1, P2 and P3. 0 and 4, which the page's
    /// form offers too, have no word.
    pub fn task_number(self) -> i64 {
        match self {
            MessagePriority::Now => 1,
            MessagePriority::Next => 2,
            MessagePriority::Later => 3,
        }
    }
}

#[cfg_attr(feature = "wasm", ::wasm_bindgen::prelude::wasm_bindgen)]
#[cfg_attr(feature = "uniffi", derive(::uniffi::Enum))]
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, strum::Display, strum::EnumString,
)]
#[strum(serialize_all = "snake_case")]
pub enum MessageStatus {
    Active,
    Resolved,
    Deleted,
}
string_enum_property!(MessageStatus);

/// What routing and the lists read of a message: how soon it wants an answer, whether it is still
/// open, what it is about and whom it asks. It is fwd's own component on a message, beside the
/// Commons' that hold the rest (`crate::messages`): what it says and what it answers, who wrote it and
/// when, and, once they have, who edited it and who resolved it. The `Placement` on the message names
/// its project.
///
/// What it is about lives in typed reference fields (`task`, `anchor`, `scope`, `decision`), so that
/// reverse queries work over the wire; `context` keeps whom it asks, among the rest: on a message that
/// asks something, either `to`, the id of the one principal it asks, or `asks` set to `"project"`
/// (`ops::ASKS_KEY`), a question asked of no one in particular, which the triage agent of the scope
/// `asks_scope` names answers (`ops::ASKS_SCOPE_KEY`), else the one that serves the whole project; the
/// scope its author wrote it in, `written_in` (`ops::WRITTEN_IN_KEY`); and `move` (`ops::MOVE_KEY`) on
/// the comment that records why a decision moved, or a task (a return, a reject, a cancel, a reopen or
/// a rejustify: `ops::transition`; a hold, whose reason is read from it: `crate::hold`), which every
/// such move writes and routing reads so that no one hears of a repeal or a supersession twice
/// (docs/design/agents-and-inbox.md, rules 11 and 12; docs/DECISIONS.md, D34, "Decision records live
/// in the graph, with statuses, an area, links to what they govern, and a page listing them all"); and
/// on the comment that records an intention taken off principals, those principals
/// (`ops::TAKEN_OFF_KEY`), which routing alone reads. A comment on an intention is joined to it by a
/// `concerns` relation, not by a field (docs/DECISIONS.md, D274).
///
/// A store knows the component by its label, `message`, which every message in it carries: by another
/// label it would be another component, and those messages would be in no read of it.
#[derive(Component, Debug, Clone, Serialize, Deserialize)]
#[component(label = "message")]
pub struct MessageRouting {
    /// How soon it wants an answer or a look, set by its author. A question's may be set again once
    /// it is asked, by whoever answers for it (`answering`) or the person it asks
    /// (`question_priority::set`).
    #[active_type(LWW)]
    pub priority: MessagePriority,
    /// Whether it is still open. The reads of open messages select by it, and no reader goes by when
    /// it was resolved in its place.
    #[active_type(LWW)]
    pub status: MessageStatus,
    pub task: Option<Ref<Task>>,
    pub anchor: Option<Ref<CodeAnchor>>,
    pub scope: Option<Ref<Scope>>,
    /// A comment on a decision, such as the reason recorded when the decision moved.
    pub decision: Option<Ref<Decision>>,
    pub context: Json,
}

// ---------------------------------------------------------------------------------------------
// Notification

#[cfg_attr(feature = "wasm", ::wasm_bindgen::prelude::wasm_bindgen)]
#[cfg_attr(feature = "uniffi", derive(::uniffi::Enum))]
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, strum::Display, strum::EnumString,
)]
#[strum(serialize_all = "snake_case")]
pub enum NotificationType {
    /// A task's assignee became you.
    TaskAssigned,
    /// Someone commented on a task assigned to you.
    TaskCommented,
    /// Someone commented on code near a task assigned to you (until 2026-09-29, near a task worked
    /// in a scope you owned: D108), or on a highlight that is a step of a task you created or are
    /// assigned.
    CodeCommented,
    /// A message names you inline (`@you`).
    Mentioned,
    /// A message addressed to you, or a question asked of no one in particular while you triage
    /// the scope it asks, or serve the whole project where no agent serves that scope (until
    /// 2026-09-29, also one addressed to the supervisor role that you held).
    QuestionAsked,
    /// A reply in a thread you are in, addressed to no one (one addressed to someone reaches them
    /// as `QuestionAsked`, and no one else in the thread).
    Replied,
    /// A task or relation appeared in Proposed status that you may approve or reject.
    TaskProposed,
    /// A task was created in response to your message.
    TaskCreated,
    /// A task assigned to you became ready.
    TaskUnblocked,
    /// A task with `needs_review` was submitted; you triage one of its scopes, or serve the whole
    /// project where no agent serves one of them, or, with no triage agent to take it, you are the
    /// task's approver or creator.
    ReviewRequested,
    /// What one author did on one task, collected in one notification while it stays unread:
    /// steps added to the task, and comments on it or on its steps' highlights (D95, "A burst of
    /// comments and additions from one author on one task reaches a person as one notification";
    /// docs/design/agents-and-inbox.md, rule 10). A notification becomes one when a second item
    /// joins it, and its `originator.batch` lists the items (`routing::Batch`). Until 2026-09-28
    /// it was to collect status changes within 30 seconds, which was never built.
    Digest,
    /// A decision was proposed that you may accept or reject.
    DecisionProposed,
    /// Someone commented on a decision you filed or ruled on.
    DecisionCommented,
    /// A decision that something of yours cites was repealed: what cites it needs re-justifying.
    DecisionRepealed,
    /// A decision that something of yours cites was superseded by another.
    DecisionSuperseded,
    /// Someone added a step to a task you created or are assigned. Their next steps and comments
    /// on the task join it while it stays unread, and it becomes a `Digest`.
    StepAdded,
    /// Someone commented on an intention assigned to you, so that you do not go on working by an
    /// intention its person has since answered. A build from before 2026-12-03 cannot read a
    /// notification of this type.
    IntentionCommented,
}
string_enum_property!(NotificationType);

#[cfg_attr(feature = "wasm", ::wasm_bindgen::prelude::wasm_bindgen)]
#[cfg_attr(feature = "uniffi", derive(::uniffi::Enum))]
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, strum::Display, strum::EnumString,
)]
#[strum(serialize_all = "snake_case")]
pub enum NotificationStatus {
    Unread,
    /// Injected into an agent's context, or opened or marked by a person.
    Read,
    Dismissed,
}
string_enum_property!(NotificationStatus);

/// Created only when a specific principal needs to know about a thing. Thin: it points at the
/// target and at what triggered it; the content stays on the message or task. One per recipient.
/// A notification about what one author does on one task grows while it stays unread, so a burst
/// of steps and comments reaches its recipient once (docs/design/agents-and-inbox.md, rule 10).
#[derive(Component, Debug, Clone, Serialize, Deserialize)]
pub struct Notification {
    /// The project the record belongs to, set when it is made; only a move to another project
    /// changes it.
    pub project: Ref<Project>,
    pub recipient: Ref<Principal>,
    #[active_type(LWW)]
    pub notification_type: NotificationType,
    #[active_type(LWW)]
    pub status: NotificationStatus,
    /// Denormalized from the originating message for inbox ordering.
    #[active_type(LWW)]
    pub priority: MessagePriority,
    pub created: i64,
    /// When the last item joined the notification's batch, so a batch that grew lists as new.
    /// Absent on a notification that never grew, whose time is `created`
    /// (`ops::notification_time`).
    #[active_type(LWW)]
    pub updated: Option<i64>,
    /// The primary entity this is about: `{"type": "Task", "id": "..."}`.
    pub target: Json,
    /// What triggered it: `{"message_id": "...", "actor_id": "...", "scope_id": "..."}`, why
    /// routing chose the recipient (`why`), and for a batch the items it holds (`batch`,
    /// `routing::Batch`).
    pub originator: Json,
}

// ---------------------------------------------------------------------------------------------
// Scope

#[cfg_attr(feature = "wasm", ::wasm_bindgen::prelude::wasm_bindgen)]
#[cfg_attr(feature = "uniffi", derive(::uniffi::Enum))]
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, strum::Display, strum::EnumString,
)]
#[strum(serialize_all = "snake_case")]
pub enum ScopeStatus {
    Planned,
    Active,
    Paused,
    Blocked,
    Done,
    Abandoned,
}
string_enum_property!(ScopeStatus);

/// An area of work, which anyone may work in and several people and agents share
/// (docs/DECISIONS.md, D108, "A scope has no owner: scopes are not assigned to principals"). Tasks
/// attach through `worked_in` relations; who does a task is its `assignee`. Local-only fields
/// (working directory, worktree, attached sessions) live in the daemon, not here. A scope's title is
/// the Commons' `Title`, which every scope carries beside this, so a read of a scope that shows its
/// title names both: `(ScopeView, TitleView)`.
#[derive(Component, Debug, Clone, Serialize, Deserialize)]
pub struct Scope {
    /// The project the record belongs to, set when it is made; only a move to another project
    /// changes it.
    pub project: Ref<Project>,
    #[active_type(LWW)]
    pub status: ScopeStatus,
    /// What the work in it is trying to achieve.
    #[active_type(YrsString)]
    pub intention: String,
    /// Where the scope's work happens, so that a session finds its scope from the checkout it runs
    /// in: `{"repo": "<upstream key>", "branches": ["feat/inbox"]}`, the repository named by its
    /// upstream's key (`ops::repo_key`), never by a directory (docs/DECISIONS.md, D17,
    /// "Repositories are identified by their upstream remote, never by a worktree or a
    /// directory"). A scope from before 2026-09-25 carries a single `"branch"` and the directory
    /// it was made in (`"root"`) instead; its branch joins the list the next time its repository
    /// or its branches change. No base the branches fork from is recorded.
    pub context: Json,
    #[active_type(LWW)]
    pub started: Option<i64>,
    #[active_type(LWW)]
    pub ended: Option<i64>,
    /// Who made it: a record, which decides nothing about who works in it.
    pub created_by: Ref<Principal>,
    pub created: i64,
}

// ---------------------------------------------------------------------------------------------
// Decision

#[cfg_attr(feature = "wasm", ::wasm_bindgen::prelude::wasm_bindgen)]
#[cfg_attr(feature = "uniffi", derive(::uniffi::Enum))]
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, strum::Display, strum::EnumString,
)]
#[strum(serialize_all = "snake_case")]
pub enum DecisionStatus {
    /// Filed for a ruling that has not been given: accepted or rejected later, with a reason.
    Proposed,
    /// In force: what cites it may rest on it.
    Accepted,
    /// A proposal that was declined, with reason.
    Rejected,
    /// Replaced by a later ruling, which has a `supersedes` relation to it.
    Superseded,
    /// Withdrawn with a reason and nothing in its place: what cites it needs re-justifying.
    Repealed,
}
string_enum_property!(DecisionStatus);

/// A ruling recorded so that tasks, messages and other rulings can cite it by a stable name
/// (`D<number>`), and so that when it is repealed or superseded everything resting on it can be
/// found and re-justified. Architecture is one area among several: product, process, UX, naming
/// and dependency rulings are cited and repealed the same way. A ruling governs the scope it is
/// attached to, or the whole project when it is attached to none. Moves are verbs (accept,
/// reject, supersede, repeal), each recording its reason as a comment on the decision. A decision's
/// title is the Commons' `Title`, which every decision carries beside this, so a read of a decision
/// that shows its title names both: `(DecisionView, TitleView)`.
#[derive(Component, Debug, Clone, Serialize, Deserialize)]
pub struct Decision {
    /// The project the record belongs to, set when it is made; only a move to another project
    /// changes it.
    pub project: Ref<Project>,
    /// The project's counter, shown as `D<number>`: the next after the highest in its project,
    /// assigned at creation. Two clients creating at once can draw the same number; v1 is single-user.
    pub number: i64,
    #[active_type(LWW)]
    pub status: DecisionStatus,
    /// What kind of ruling it is, free text: by convention architecture, product, process, ux,
    /// naming or dependency.
    #[active_type(LWW)]
    pub area: Option<String>,
    /// The scope whose work the ruling governs, so that in the context of one scope the rulings
    /// that apply are that scope's and the project's, and neither list is too long to read; none
    /// for a ruling that governs the whole project, as every decision recorded before the field
    /// existed does (docs/DECISIONS.md, D93, "A decision may be attached to the scope it governs;
    /// one attached to none governs the whole project, and its area is its type", 2026-09-28).
    /// The area says what kind of ruling it is; this says how far it reaches.
    pub scope: Option<Ref<Scope>>,
    /// Why it came up.
    #[active_type(YrsString)]
    pub context: String,
    /// The ruling, in the decider's own words when they are quoted.
    #[active_type(YrsString)]
    pub decision: String,
    #[active_type(YrsString)]
    pub consequences: String,
    /// Who filed it.
    pub author: Ref<Principal>,
    /// Who ruled: set when it is accepted or rejected, or at creation for a ruling recorded as
    /// given.
    pub decided_by: Option<Ref<Principal>>,
    pub created: i64,
    /// When it was ruled on.
    #[active_type(LWW)]
    pub decided: Option<i64>,
    /// Who repealed or superseded it, so routing leaves them out of the notifications it causes.
    pub closed_by: Option<Ref<Principal>>,
    #[active_type(LWW)]
    pub closed: Option<i64>,
    /// Why it was rejected, repealed or superseded: the note as it was typed, which a decision's
    /// JSON carries. The page and the exported log give the note from the comment the move wrote
    /// instead (`ops::closing_note`), whose references name what the note named, and this one only
    /// for a decision closed before moves wrote comments.
    #[active_type(LWW)]
    pub closed_reason: Option<String>,
    /// The comment that gave the reason for its repeal or supersession, written in the same
    /// transaction, so the notifications the move causes carry that comment and no later one.
    /// Absent on a decision closed before this field existed.
    pub closed_reason_message: Option<Ref<MessageRouting>>,
}

// ---------------------------------------------------------------------------------------------
// Placement

/// The project a record is placed in, as a component on the record's own entity, where no other of its
/// components names one: an intention, a memory, a quotation, a repository and a message. The Commons'
/// components name no project, and a project's lists are read by this one as they are by the `project`
/// field of fwd's own (`crate::project_graph`).
#[derive(Component, Debug, Clone, Serialize, Deserialize)]
pub struct Placement {
    pub project: Ref<Project>,
}

// ---------------------------------------------------------------------------------------------
// Memory

/// That the record is something an agent learned that a later reader should know or act on
/// (`crate::memories`), as a component on the record's own entity. What it says is in the Commons'
/// `Title`, `Reason` and `Description` beside it, which other kinds of record carry too, so a read of
/// memories names this one beside the [`Placement`], and has nothing in it to select one by: a memory is
/// selected by its project or by its id.
#[derive(Component, Debug, Clone, Serialize, Deserialize)]
pub struct Memory {}

// ---------------------------------------------------------------------------------------------
// Migrated

/// That a migration made the record, and which, named by `migration`, as a component on the record's
/// own entity. What a migration makes from what another record held, a quotation of the words an
/// intention once held itself or a comment of the reason a task once held for its hold, states what it
/// read there, and the mark tells it from a record someone made: a comment that carries it is shown as
/// carried over beside its author (`crate::messages::migrated`). A migration is no record of its own,
/// so it is named by text. One command of fwd makes records that carry one: `fwd admin record-past-hours`,
/// which writes the active hours of the past from what the records show (`crate::active_hours::past`).
#[derive(Component, Debug, Clone, Serialize, Deserialize)]
#[component(no_ffi)]
pub struct Migrated {
    /// The migration's name, such as `intention_words` or `ankurah-0.10/hold-reason`.
    #[active_type(LWW)]
    pub migration: String,
}

// ---------------------------------------------------------------------------------------------
// FormerId

/// An id a record had before it was renumbered, which people may have cited for months in messages,
/// commits and notes, kept so that what they wrote still finds the record. Moving the projects'
/// separate stores into the daemon's one store gave every record a new id, and the move to the
/// format that began with Ankurah 0.10 gave it another, so a record can have several former ids, one
/// entity each. Every place that takes an id (`ops::resolve_id`, the page's router, the reference
/// parser) accepts a former id, whole or as a prefix, beside current ids. Only a move that
/// renumbers records writes these.
#[derive(Component, Debug, Clone, Serialize, Deserialize)]
pub struct FormerId {
    /// The project the record belongs to, set when it is made; only a move to another project
    /// changes it.
    pub project: Ref<Project>,
    /// The earlier id as people wrote it: its base64 text, which a cited prefix is matched against.
    pub former: String,
    /// The record the earlier id names now, of any component above but `Project`: a plain id, as a
    /// relation's ends are, since a `Ref` names one component. A move that renumbers the record again
    /// re-points it.
    pub record: EntityId,
}

// ---------------------------------------------------------------------------------------------
// SessionConversation

/// A Claude Code conversation of a principal session, recorded so that the session outlives it
/// (docs/DECISIONS.md, D276, D277 and D278). A principal session is the session an agent's identity
/// stays with across its conversations (D280), in the Claude desktop app a row in the app's
/// sidebar, inside which the app starts a new conversation, with an id of its own, when the person
/// goes back to an earlier message and carries on from there, and at a `/clear`, while an agent's
/// principal is found by its session's key (`crate::subject`), which is the app's own id for the
/// session wherever the app vouches for the conversation. Whatever names a conversation finds its
/// session's key through these: a hook's input, `fwd context --session`, the session view and its
/// address. The first command that carries a conversation's id and the key together, where the
/// app's record of the session lists the conversation, makes one for it and one for each other
/// conversation that record lists and no command has recorded (`crate::session_key`); two such
/// commands at once may each make one, which name the same session. fwd never infers one, so a
/// session forked from another never takes its principals. Read in every project, whichever one it
/// was made in, since a session's agents act in several.
#[derive(Component, Debug, Clone, Serialize, Deserialize)]
#[component(no_ffi)]
pub struct SessionConversation {
    /// The project the command that recorded it ran in, which groups it and decides nothing.
    pub project: Ref<Project>,
    /// The conversation's id, which Claude Code calls the session's id (`CLAUDE_CODE_SESSION_ID`).
    pub conversation: String,
    /// The key of the principal session the conversation belongs to.
    pub session: String,
    /// When the first command that carried the conversation recorded it, in milliseconds since the
    /// epoch by that command's clock, so that the graph knows which of a session's conversations is
    /// its latest, which `crate::session_key::catch_up` reads first. None for a conversation
    /// recorded because the app's record of the session listed it, until a command carries it.
    #[active_type(LWW)]
    pub first_carried: Option<i64>,
}

// ---------------------------------------------------------------------------------------------
// ActiveHour

/// That a session was at work in an hour of the clock: an agent of it, its own thread or a subagent, ran
/// an fwd command in that hour, a read among them (`crate::active_hours`). How fresh a thing is to a
/// session is measured in the session's active hours (docs/DECISIONS.md, D288, "A row on the Current
/// Session page shows how fresh it is, by a small age and a subtle colour, measured in the session's
/// active hours"). The first such command of an hour in a project makes it, for the session by the key
/// that command finds, and nothing changes it afterwards. Two first commands at once may each make one,
/// so may one after the session's key has changed, and a session whose agents act in several projects has
/// one in each, so whoever counts a session's hours counts the distinct ones. An hour that no command
/// recorded, as none was before fwd kept any, is made from what the agents wrote in it, and carries
/// [`Migrated`] (`crate::active_hours::past`); one that has a record of each kind is an hour that a command opened.
#[derive(Component, Debug, Clone, Serialize, Deserialize)]
#[component(no_ffi)]
pub struct ActiveHour {
    /// The project the command ran in, or the one it joined the daemon through where it ran in none,
    /// which groups the record and decides nothing.
    pub project: Ref<Project>,
    /// The session's full id, its issuer and its key, as `crate::subject::Session` writes it: two issuers
    /// may have a session of the same key. An id, which is written once and whole, and no text to edit.
    #[active_type(LWW)]
    pub session: String,
    /// The hour, by its first millisecond since the epoch, in UTC.
    pub hour: i64,
}
