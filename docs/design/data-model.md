# Data model

Draft for discussion, 2026-09-24; revised the same day after Daniel's answers to Q1 and Q2. A record is one entity of Ankurah 0.10.2 and carries one or more components, each a struct that derives `Component`: fwd's own (`crates/fwd-core/src/model.rs`), and those of the Ankurah Commons (`ankurah-commons`), which other applications share. The message, notification and task shapes follow the simplikeys models Daniel pointed at (`~/sk/simplikeys/model/src/{message,notification,task}.rs`): durable, UI-visible messages and tasks each with one status field; thin per-recipient notifications with Json `target` and `originator` refs; Json `context` maps for relationship context. What a message is about is in typed fields and not in its map (`../DECISIONS.md`, D58, "Message subjects as typed reference fields"; "Json fields", below).

## Conventions

- **Project**: an intention graph, a UUID and a name; a set of repositories identified by their upstream remotes, never by a clone or a worktree (R, 2026-09-25). The daemon keeps every project in one durable node and one store (`../DECISIONS.md`, D135), where each project has a `Project` record and every other record names its project, set when the record is made: in the `project` field of fwd's own component of its kind, or, for a message, an intention, a memory, a quotation and a repository, whose own components name none, in the `Placement` component on its entity (Placement, below); only a task's move to another project changes it, for the task and what belongs to it (`cli.md`, "Moving tasks to another project"). That field groups a project's records, and every list and live query holds one project's alone: every read and write goes through a project's graph, which adds it to them; while a record's relations, an id a record holds and an id someone types reach a record of any project, which is named beside it (D176, D181; `daemon.md`, "Projects in one node"). A project made for a person, on a node that a server shares among people, also carries the Commons' `Ownership`, which names that person, and so does each record made in it, from its first event, that person's principal among them, which is written with the project; a daemon's projects and their records carry none (`crates/fwd-core/src/project_graph/ownership.rs`). Checkouts (clones and worktrees) are local, dynamic and never in the graph.
- **Components**: what is said of a record stands in the component that says it, so that a part several kinds of record have, a title or who made it, is one component on all of them. A read names the components it wants and finds only the records that carry every one of them, and says nothing of the others; so a record carries each component of its kind from its making (`ProjectTransaction::create`), also where it has nothing to say there: an empty text, no priority, an empty list. A component that only some records of a kind carry, such as `Edited` once a text was changed, is in no whole read of the kind and is read from the record it may be on (`ProjectGraph::component_of`; `crates/fwd-core/src/project_graph/record.rs`). A record may carry a component that no code here declares, such as the shape an earlier build gave its kind: it is listed, read and edited as if the component were not there, and keeps it, since Ankurah takes no component off an entity.
- **Identity**: every entity has an Ankurah `EntityId` (the hash of the event that made it, shown as its base64 string), and in v1 that full id is the identifier everywhere: CLI arguments, JSON output, `context` maps, notification refs (Daniel, Q3: sequential numbers are the most human-friendly and the least Ankurah-friendly; use the full id for now). The `T72`, `M15`, `S3`, `N120`, `C40` forms in these docs are placeholders for readability, not a feature. Human-friendly short ids are filed as a later task (T18: options are unique base64 prefixes like git short SHAs, which need no coordination, or project-sequential numbers, which need a single numberer). Since 2026-09-26 two narrow steps have been taken, both with the decision records: the CLI takes the first six characters or more of an id when they begin the id of exactly one entity the command could use (the first option, for the command line only), and a decision carries its project's number, cited as `D<number>` (the second option, for decisions only, numbered from the decisions themselves rather than by a numbering service).
- **Timestamps** are i64 milliseconds since epoch, wall clock, informational only; Ankurah's causal ordering decides merges.
- **Enumerations** are Rust enums stored as strings (the simplikeys `impl_wrapper_type!` plus `Property` pattern); a value a build does not know stays in the store as it is, and reading it is an error, but for a relation's kind (Relation, "A kind a build does not know") and an agent's role, which reads as none.
- **Attribution**: every entity carries who made it and when. In v1 (single-user, `PermissiveAgent`) the client asserts it; once multi-user arrives the authenticated principal is what counts.
- **Prose fields** (a task's what, why and done-when; an intention's description; a message's content; a scope's intention; a decision's context, ruling and consequences) use Ankurah's Yrs-backed text so two people or an agent and a person can edit the same field without clobbering.
- **Json fields** are used pragmatically, as in simplikeys. `context` on messages, tasks and scopes is a map for what needs no field of its own: the code loads the entity and reads the map in Rust, and selects by a path into it for one thing alone, the open questions, by whom a message asks (`to` and `asks`; `crates/fwd-core/src/project_graph/selections.rs`). A message keeps there whom it asks (`to`, or `asks` with the scope it asks, `asks_scope`), the scope its author wrote it in (`written_in`), on a step's first comment written with the step, that step (`first_of_step`), on the comment that records why a decision or a task moved, the move (`move`; `held` for a hold's), and on the comment that records an intention taken off principals, them (`taken_off`), which routing alone reads; what a message is about is in its typed fields `task`, `anchor`, `scope` and `decision`, each one reverse query away (`../DECISIONS.md`, D58, "Message subjects as typed reference fields"; Message, below). A task keeps there the ids of the parent it was made under and of whoever assigned, submitted, approved or accepted it, and the evidence it was submitted with; a scope keeps its repository's upstream key and its branches (`repo`, `branches`), which are names, not ids (Scope, below). `target` and `originator` on notifications are `{type, id}` refs resolved generically by the UI; `pieces` on anchors records how the anchored lines stood against HEAD and the index when the anchor was made. Where an anchor is now in some version of its file is per-checkout knowledge, cached in the daemon's data directory beside the project's database (`projects/<id>/anchors.sqlite`), never on the entity (`anchoring.md`, "Resolution"). JSON is stored with the keys of its objects sorted, at every depth, whatever order it was filled in: its text gives them in the order `serde_json`'s map does, which any dependency of a build can change by turning on that crate's `preserve_order`, and the stored bytes must not depend on it. So fwd-core makes the value of every `Json` field by `stored_json`, and JSON text kept in a text field, as a triage agent's `serves` is (Principal, below), by `stored_json_text` (both in `crates/fwd-core/src/model/stored_json.rs`). Relation endpoints are plain `EntityId` fields (stored exactly as a `Ref` is), so a reverse live query still binds a typed EntityId literal (`query::with_id`).
- **Local-only data** (working directory, worktree path, socket paths, pids) is not stored in Ankurah; which principal session a Claude Code conversation belongs to is, since the page reads it and a hosted fwd never sees a daemon's table (SessionConversation, below). The daemon keeps it in its own SQLite table keyed by scope id and serves it to local clients. (U: whether Ankurah should grow local-only collections.)

## Entities

### Project

One project of the daemon's node, made by the daemon as it first hosts the project, from this machine's index.

```rust
#[derive(Component)]
pub struct Project {
    pub uuid: String,                 // the project's public name, which never changes: the UUID the index, every repository's .fwd/project.toml and the page's addresses carry
    pub name: String,                 // as the index names it (fwd project rename)
}
```

Each of fwd's own components below that names its record's project does so in a first field, `pub project: Ref<Project>`, which the listings leave out but where a listing shows it. `Project` is fwd's own plain component: who belongs to a project is said by its principals, each of which is someone's part in one project, and a person in two projects is two principals.

### Principal

A person or an agent identity. Agents are principals in their own right so attribution and inboxes work the same way for both.

```rust
#[derive(Component)]
pub struct Principal {
    pub kind: PrincipalKind,          // Human | Agent
    pub handle: String,               // a name, not a key: the GitHub login for people ("dnorman"); the name an agent gave itself ("impl-alice", "triage-bot")
    pub display_name: String,
    pub auth_subject: Option<String>, // the person's account elsewhere (R: a user id from the start): the id of their person record on a server that people sign in to; none otherwise
    pub agent_role: Option<AgentRole>,// Lead | Triage | Implementer | Reviewer: the role an agent selected; none for a person
    pub active: bool,                 // false once retired: kept for attribution, offered by no picker
    pub member: Option<bool>,         // whether it belongs to the project; none on a principal recorded before 2026-09-29
    pub subject: Option<String>,      // "claude-code:<key>/<agent>": the Claude Code agent whose commands act as it, the key the agent's principal session's; none for a person, and for an agent no agent is bound to
    pub succeeded_by: Option<Ref<Principal>>, // the principal that took over its job (`fwd principal add --succeeds`, `fwd principal succeed`), to whom routing delivers what reaches it
    pub serves: Option<String>,       // a triage agent's scopes and endorsement, as JSON text: {"scopes": [...], "project_wide": true}; none for any other principal, and for a triage agent that serves nothing
    pub last_active: Option<i64>,     // when it last wrote to the graph, which shows an agent quiet for twelve hours as dormant; none until its first write since 2026-09-30
}
```

A principal is someone's part in one project, and names that project, so every project has its own: a person or an agent that works in two projects is two principals with one handle, and every lookup of a principal by handle or by session is made in one project. An agent selects its role from a fixed set as it names itself (`fwd principal add <name> --role lead|triage|implementer|reviewer`) and may change it later (`fwd principal role <name> <role>`); a person holds none, and no role is ever read from a handle (`agents-and-inbox.md`, "Roles"). A triage agent serves scopes, and a project has, among its principals that are not retired, at most one triage agent per scope and one endorsed to serve it whole (`../DECISIONS.md`, D122), and a lead per session or worktree that coordinates its work (D119): a second triage agent for a scope, or for the whole project, is refused, naming the principal that serves it, and so is a second lead bound to an agent of one Claude Code session, naming that session's lead (`ops::add_principal`, `ops::set_role`, `ops::serve`, and the succession and binding operations), a retired one brought back serving what it served, or holding lead, included. `serves` records what a triage agent serves: the scopes it took (with `--scope`, from its checkout, or with `fwd principal scope add`) and whether it is endorsed to serve the whole project (`--project-wide`, `fwd principal scope project-wide`), which suits only a small project with small scopes (`agents-and-inbox.md`, "What a triage agent serves"). It is JSON text in a string because Ankurah's Component derive gives every field a getter for the page's wasm build and an optional `Json` has none (as of Ankurah 0.10.2), while a field added after principals were written must be optional; succession moves it with the role; another role clears it. A triage agent from before 2026-09-30 records none, and serves nothing until its lead binds or endorses it. An agent principal with no role, which a build before 2026-09-29 could leave, reads as before, and its next write is refused until it selects one; a stored role that is a word outside the set reads as none. Until 2026-09-29 the roles were `Implementer` and `Supervisor`, the second taken by any handle starting with `supervisor`.

`handle` is the principal's name, a convenience label that several principals may share, within a project as across projects; a principal's identity is its id, which every reference to it stores (`../DECISIONS.md`, D107 and D110). A typed name is resolved within the project, and a name that two or more principals of the project share is refused with them listed, never guessed (`agents-and-inbox.md`, "A principal's name"). An agent changes its own with `fwd principal rename <name>`, which keeps its id and so everything that refers to it; a person's is the handle `fwd init` recorded, or, for one who signed in to a server, the one made from their email as their principal was made (`signed_in::handle`).

`member` records whether the principal belongs to the project, which decides whether a picker offers it (`agents-and-inbox.md`, "Who belongs to a project"; `../DECISIONS.md`, D106): true for a person from `fwd init`, for an agent from `fwd principal add`, by which it names itself, and for any principal from its first command that writes work into the project; false for the person a command that only reads brought into a project they never joined, and for an agent recorded as having only read, or only written messages, there. A principal belongs while it is active and its `member` is true, or is none: one recorded before the field existed belongs while it is active (`ops::belongs`). `fwd principal retire` sets `active` to false, and nothing but `fwd principal add`, run as that principal, sets it back: every other write of a retired principal is refused, naming that command, while its reads run (task Wbkkwpyq; `cli.md`, Principals). Until 2026-09-30 its writes went through and left it retired.

`subject` names the Claude Code agent whose commands act as the principal: the agent's principal session's key and the agent's id (`main` for the session's own thread), `claude-code:<key>/<agent>`, which fwd finds from the ids the fwd plugin's hook puts into each command it stamps (`agents-and-inbox.md`, "An agent's identity"; `../DECISIONS.md`, D112 and D118). The key is the Claude desktop app's id for the session, where the app's own record of the session lists the conversation, and otherwise, as in a terminal, the conversation's id, so that a rewind or a `/clear` in the desktop app keeps the agent's principal (SessionConversation, below; D276, D277 and D278). A command that carries a subject acts as the principal of its project whose `subject` it is; `fwd principal add` sets it on the principal it makes, and `fwd principal bind` on a principal from before the plugin, whose `subject` is none, once. A principal carries one subject at most, and a subject is bound to one principal; a person carries none. `auth_subject` is the person's account elsewhere (D59), which only a client of a server that people sign in to writes, as the id of their person record there (`crates/fwd-core/src/signed_in.rs`); `subject` is an agent's, which fwd reads on every command.

`succeeded_by` records the principal that took over this one's job when an agent was relaunched to carry it on (`fwd principal add <name> --succeeds <old>`, or `fwd principal succeed <old>` for a principal named already; D114): the old principal is retired as it is set, its role moves to the successor, and its unread notifications with it. Routing reads it for every recipient it plans, so whatever would reach a succeeded principal reaches its successor, and a successor's successor after that (`routing::Successors`), with the principal it was for recorded in the notification (`originator.for_id`). The same successors edit the messages the succeeded principal wrote (Message, "Editing"). `fwd principal add`, run as a succeeded principal, brings it back and clears it, and with it its successors' right to edit its messages.

`last_active` records when the principal last wrote to the graph, so that the pickers and `fwd principal list` can show an agent that has written nothing for twelve hours as dormant, below the others, where the users left behind by finished agents no longer crowd out the agents at work (`../DECISIONS.md`, D123: a subagent retires its own user when its job ends, and nothing retires a user by time, since fwd cannot tell a quiet agent from a gone one; `crates/fwd-core/src/dormancy.rs`). Every client stamps it through one function, `dormancy::wrote`, once a write of its has succeeded, but for marking notifications read or dismissed, which reads an inbox and is no agent's work on the graph (task bWI438nh counts a message, a task change, a relation, a decision and a principal change as an agent's activity). The CLI stamps the principal a command acts as after every command that writes work into the project or changes a principal, and never after marking notifications; it stamps only once the command has run without error, so that a refused command stamps no one, and within the part of the command that ends it when its daemon went away, so that a stamp the daemon never got ends the command as a lost write does. The page and the extension stamp the principal they act as after each of their other writes. `fwd principal add`, anew or with `--succeeds`, stamps the agent it makes as it makes it, since the command that names an agent acts as another principal, or as none. The field is stored rather than read from what each principal wrote because two of the kinds of write that count leave nothing a reader could find: a task's changes after its creation set its `updated` and record no author, and a principal's changes record no time at all; an entity's id is the hash of its creation event rather than a time, and Ankurah's events carry a time but no author (D123's consequences name the field; where each client stamps it, and that an agent with none reads as dormant, are the lead's rulings of 2026-09-30 on task bWI438nh). An agent that is not retired is dormant when its `last_active` is more than twelve hours old by the reader's clock, or when it has none, as every agent recorded before 2026-09-30 has none until its next write: the finished agents of before then go below the others at once, one still at work comes back at its next write, and nothing fills the field in for them. A person is never dormant. Dormant is an overlay for display, derived as a task's availability overlays are (Task, below), and never enforced: a dormant agent is still offered, below the others, still addressable, still reached by routing, and still writes, and its next write makes it active again.

### Repository

A registered repository. Anchors reference it so a project can span several repositories. It is the Commons' `Repository` (`ankurah_commons::git`), placed in its project by a `Placement` as an intention is (Placement, below):

```rust
#[derive(Component)]
pub struct Repository {
    #[active_type(LWW)] pub name: String,
    pub remote_urls: Json,     // ["git@github.com:org/x.git", ...]
    #[active_type(LWW)] pub default_branch: String,
}
```

A checkout registers its repository by its upstream (`ops::ensure_repo`), and an anchor's checkout is found by the upstreams its repository answers to (`ops::repo_upstreams`). Until 2026-11-17 a repository was a component of fwd's own, `Repo`, with the same three fields and a `project`. A scope names a repository by its upstream's key, never by its id.

### Task

The unit of work, as fine-grained as the work actually divides. A task is one entity of seven components: fwd's own `Task`, and six of the Commons' general ones, which every task carries (D295, "fwd adopts the Commons' Title, Description and the parts of Task during the migration to Ankurah 0.10.2"; `model::TaskParts`). Three texts answer three questions: what, in its `Description`; why, in its `Reason`; and how we will know it is done, in its `AcceptanceCriteria` (D297, "A task's why is Reason and its done-when is AcceptanceCriteria: the two names stay"). Its commands and its JSON call them `what`, `why` and `done_when`. One status field (Daniel, Q2); one optional assignee, the person or agent doing it, so a task may wait unassigned; readiness is derived. Assignment was a separate relation to a scope, from the answer to Q2, until Daniel made it a field on 2026-09-28 (`../DECISIONS.md`, "Assignment is an optional field on the task, never an edge"); the relation to a scope, now `worked_in`, says where the work happens. A task may be worked in any number of scopes, none of them primary (D136, "A task may be worked in several scopes", 2026-10-03: "yes, allow several scopes per task."), or in none; until then it was worked in one at a time (`audits/several-scopes-2026-10-03.md` lists what that changed).

| Component of the Commons | Its one property | What it says of a task |
|---|---|---|
| `Title` | `title`, a last-writer-wins text | its title |
| `Description` | `description`, a collaborative text | what: the spec |
| `Reason` | `reason`, a collaborative text | why: the motivation in prose; `motivated_by` relations carry the graph form |
| `AcceptanceCriteria` | `criteria`, a collaborative text | done when |
| `Priority` | `priority: Option<i64>`, last-writer-wins | 0 (urgent) .. 4; none on an unranked task, which carries the component all the same |
| `Labels` | `labels: Json`, an array of strings | what kind of work it is, in words: `["bug", "cli"]` ("Labels", below) |

```rust
#[derive(Component)]
pub struct Task {
    #[active_type(LWW)] pub status: TaskStatus,
    pub assignee: Option<Ref<Principal>>, // who does the work; none until someone is assigned or starts it (a task from before the field reads as none)
    pub needs_review: bool,    // if true, Done requires accept by someone other than the submitter
    pub not_before: Option<i64>, // the instant a task filed early comes due, in ms since the epoch; none on a task with no such date ("Availability overlays", below)
    pub context: Json,         // read in Rust, never queried ("Json fields", above): who assigned, submitted, approved and
                               // accepted it ("assigned_by", "submitted_by" with its "evidence", "approved_by", "accepted_by"), and the
                               // parent it was made under ("parent_id"), which its subtask_of relation says too; its worked_in relations
                               // say where it is worked (../DECISIONS.md, D45, "Assignment is an optional field on the task, never an edge;
                               // the scope edge means where the work happens")
    pub created_by: Ref<Principal>,
    pub created: i64,
    pub updated: i64,
    pub closed: Option<i64>,
    pub closed_reason: Option<String>,
}

pub enum TaskStatus {
    Proposed,   // "I think this should exist; tell me if not": drawn as a ghost, never ready, waiting for approval or feedback
    Open,       // sanctioned, not started
    InProgress, // started; whoever started it is its assignee
    OnHold,     // parked for a reason, which a comment on the task gives; nobody works on it ("On hold", below)
    InReview,   // submitted with evidence; awaiting acceptance
    Done,
    Cancelled,  // was sanctioned, then abandoned, with reason
    Rejected,   // a proposal that was declined, with reason
}
```

**Transitions** (verbs in the CLI; the enum is never set directly):

| Verb | From | To | Notes |
|---|---|---|---|
| create | | Open, or Proposed with `--propose` | agents default to Proposed for anything outside their own tasks; the task is `worked_in` the scope the command works in (`--scope`, else the one the checkout finds; the page's, the header's), in the transaction that makes it, and in none where none is found (task cToJvD22); more scopes are linked afterwards (`fwd link <task> worked_in <scope>`, the scopes on its panel: `web-ui.md`, the Tasks page) |
| approve | Proposed | Open | by any principal, with its reason as a comment on the task (`../DECISIONS.md`, D32) |
| reject | Proposed | Rejected | with reason |
| start | Open, OnHold | InProgress | also makes the caller the assignee and, when the caller works in a scope and the task is worked in none, the task `worked_in` that scope, atomically; refused while the task is assigned to someone else, or worked in scopes none of which is the caller's ("Starting", below) |
| assign / unassign | any | same | sets or clears `assignee`; the new assignee is told |
| submit | InProgress, OnHold | InReview, or Done when `needs_review` is false | with evidence |
| accept | InReview | Done | by a principal other than the submitter |
| return | InReview | InProgress | with reason |
| done | Open, InProgress, OnHold | Done | only when `needs_review` is false |
| cancel | Open, InProgress, OnHold, InReview | Cancelled | with reason |
| reopen | Done, Cancelled, Rejected | Open | with reason |
| rejustify | Open, InProgress, OnHold | Proposed | a premise was repealed; the assignment stays, so the panel shows "assigned, under re-justification" |
| hold | Open, InProgress, OnHold | OnHold | with its reason, which is never blank and is kept as a comment on the task; on a task already on hold it gives another reason; refused on a task of any other status ("On hold", below) |
| release | OnHold | Open | whatever the task was before the hold; it keeps its assignee. On a task that is not on hold the command writes nothing and succeeds |

A reason given to a move (a reject's, a return's, a cancel's, a reopen's or a rejustify's; a hold's too, whose comment is the reason alone, "On hold", below) is kept as a comment on the task by whoever made the move, written in the move's own transaction, opened by the move ("Returned: cover the retry too") and naming it in its `context.move`, as a decision's move keeps its reason (`ops::transition`; task jJp3bcF7); a reject's and a cancel's is `closed_reason` too, and a reopen clears that with the close. Until 2026-10-03 a return's, a reopen's and a rejustify's reason was asked for and kept nowhere. A submission's evidence stays in the task's context, not repeated as a comment, so that it does not reach the task's reviewer twice.

An agent's "I finished" is `submit`; acceptance is a separate verb by a different principal. Adding a new dependency to a Done task does not reopen it; the panel shows "completion predates dependency" until someone reopens or dismisses.

**On hold** is a status a task stores, like the seven others, with nothing underneath it: it means stop working on the task (D293, "Hold is a status of a task and means stop working on it. Task has no hold field, and why a task is held is said in a comment"; D281, "A task on hold has the status on hold: it is in progress nowhere"). A hold parks work someone could otherwise start or go on with, so `fwd task hold` takes an open task, one in progress, or one on hold already, whose hold it gives another reason, and refuses any other, saying what its status is (`rules::can_hold`): a proposed task waits for its approval, one in review for its reviewer, and a closed one for nothing. A release returns the task to open, whatever it was before the hold (D324, "On hold is a stored status of a task with nothing underneath it, and a release returns the task to open"), so whoever goes on with a task on hold starts it, which puts it in progress and makes them its assignee as any start does ("Starting", below). It is submitted, marked done, cancelled or sent back to be justified again from on hold too, as from in progress.

**A hold's reason** is a comment on the task, written with the status in one transaction by whoever put it on hold, whose `context.move` is `held` and whose text is the reason and nothing else (D325, "A hold's reason is a comment on the task, written with the status, and the latest such comment is shown"; `crates/fwd-core/src/hold.rs`, which every way into a hold and out by a release goes through). The reason is what a person reads where the tasks on hold are listed, so a blank one is refused, as a move that wants a note is refused without one; and its references are read as a post's are, so one that names nothing refuses the hold. The reason shown is the text of the latest such comment, by when it was written and then by its id (`hold::reason`). A new hold's comment is dated after the comment of every earlier hold of the task, whatever the clock says, so its reason is the one shown; where the latest is blank none is shown, and an earlier hold's is not given in its place. Being a comment, it says whose it is and when it was given, tells whom a comment on the task tells, those it names among them, and is edited where it stands, which changes the reason shown. A release writes no comment and tells no one; the comments of a task's holds stay on it, and only a task that is on hold has a reason. A comment that cannot be read is an error to whoever reads the reason, never no reason.

**Availability overlays** are derived, not statuses: "waiting on" (open `depends_on` targets), "delegated" (assigned to an agent), "not yet due" (below). Until 2026-09-28 "delegated" read the scope an `assigned_to` relation named (`../DECISIONS.md`, "Assignment is an optional field on the task, never an edge"). Until 2026-09-29 the design also had "stale", a task worked in a scope that had missed its heartbeats, which went with the heartbeat when scopes lost their owner (`../DECISIONS.md`, D108, "A scope has no owner: scopes are not assigned to principals"); it was never built. A principal has one overlay, "dormant", derived in the same way from when it last wrote (Principal, `last_active`).

A task filed early so that it is not forgotten would crowd the views until it is actionable, so it may carry a not-before date (`not_before`): an instant rather than a day, which every machine reads as one moment (`cli.md`, on `--not-before`). It lives on fwd's own `Task` for now, and its move to a component of its own is a later change (`../DECISIONS.md`, D151, "A task's not-before date lives on the Task model for now, with a TODO to split it into its own component"). A task is "not yet due" only while it is proposed, open or on hold and the present is before the date (`rules::not_yet_due`, the one rule everything that judges a date goes by): a task on hold is worked on by no one, and a release returns it to open, where the date holds it back again; a task someone has started behaves as normal whatever its date, and a date refuses no start, so an early start is allowed. A task not yet due is not ready (Rules, below), and the Graph page leaves it out unless asked (`web-ui.md`, the Graph). A task written before the field existed reads as having no date.

**Steps** are what a task asks its assignee to look at or do, in order: each is a `step_of` relation from the thing (a highlight, a message, another task) to the task, and its status is the checkbox (`../DECISIONS.md`, "A step is an edge from any entity to a task, and the highlight is the step" and "The checked state is the step edge's status", 2026-09-28). The checklist is the task's accepted and checked steps, ordered by the relation's `position`, then by when each was added, then by id; its progress is how many are checked of how many there are. A step is added at the end; a task is finished when its assignee says so, not when its last step is checked. A step that is a highlight moves with the first thread on the highlight: checking it resolves that thread, and resolving the thread checks it (Rules, below; `../DECISIONS.md`, D99, "Checking a step resolves its highlight's first thread, and resolving that thread checks the step; each control says it does both").

**Labels** say what kind of work a task is, so that people and agents find the tasks of one kind and filter a list by them: free text, with `bug` and `feature` the labels the project uses by convention, since a task's kind is a label and not a task type (`../DECISIONS.md`, D97, "A task's kind, such as bug or feature, is a label, not a task type", 2026-09-28). A label is stored in one form: trimmed, each run of whitespace inside it made one space, and in lower case, so that `Bug`, ` bug ` and `BUG` are the one label `bug` and find the same tasks; the case a label was typed in is not kept, because a label is there to filter by. A label is never blank and never holds a comma, since a comma separates labels wherever several are typed at once, and a task carries each label once. The labels are one array in the task's `Labels`, which a change reads, changes and writes whole. A label stored before these rules compares in the same form, so taking off `web` takes off a `Web` written earlier. A task's labels change after it is filed (`fwd task amend --label` and `--unlabel`, or its panel on the page), and nothing in the rules reads them (`crates/fwd-core/src/labels.rs`).

### Relation

An edge is an entity with two named endpoints and full provenance. Binary only in v1 (Ankurah has `Ref<T>` but no `RefSet`); a multi-target relation is several binary relations sharing a `via`.

A relation is a record of the project it was made in, the project of the command that made it, and either end may be a record of any project: work connects across projects, and the connections carry the meaning (`../DECISIONS.md`, D175, D176). The relations that touch a record are read by that record's id, whichever project made them, so a relation another project made that points at a record shows on it; the bulk read of a project's relations (`fwd graph`, the page's store) holds those the project made. A command that changes a relation (`fwd unlink`, `relation approve`, `relation reject`, a step checked or taken off) runs in the project that made it, from whichever project it is typed, and says so, as any command that acts on a record of another project does (`cli.md`, "Global conventions"); a project's graph changes only its own records, but for two writes (`daemon.md`, "A record changes project in one write alone"), so that what a command writes is attributed to its caller in the project it runs in. A far end is shown with its project's name (`alice in beta`), and one the node does not hold as one that cannot be followed here.

```rust
#[derive(Component)]
pub struct Relation {
    pub kind: RelationKind,
    pub from_id: EntityId,     // `from` is reserved in ankql predicates; plain ids: an endpoint may be any entity
    pub to_id: EntityId,
    pub status: RelationStatus,// Proposed | Accepted | Retracted | Rejected | Resolved (a checked step, and nothing else)
    pub created_by: Ref<Principal>,
    pub created: i64,
    pub via: Json,             // what caused this assertion: {"message_id": "..."} or {"actor_id": "..."}; a mention's {"inline": true, "ordinal": n}
    pub note: Option<String>,  // one line of rationale
    pub position: Option<String>, // a step's place in its task's checklist: base-62 digits sorting as text (crates/fwd-core/src/position.rs); none on other kinds
    pub closed_by: Option<Ref<Principal>>,
    pub closed: Option<i64>,
    pub closed_reason: Option<String>,
    pub last_used: Option<i64>, // on an attached_to, when the memory was last touched in the principal's session; none on other kinds
}
```

| kind | from -> to | Meaning | Invariants |
|---|---|---|---|
| `depends_on` | Task -> Task | `from` is not ready until `to` is Done | Acyclic over accepted relations; a create that would close a cycle is refused with the cycle shown; a cycle arriving by sync is flagged, never dropped |
| `subtask_of` | Task -> Task | `from` is part of `to` | Acyclic; a parent cannot be marked Done while accepted subtasks are open unless `--force` with reason; parent readiness is independent |
| `motivated_by` | Task -> Task or Message | why this task exists, in graph form | none |
| `discovered_from` | Task -> Task or Message | provenance: the work that surfaced this task | none |
| `relates_to` | any -> any | free association, symmetric in display; from a quotation to an intention, the words it quotes (Intention, below), until fwd's relations move to the Commons' edges as `supports` | none |
| `supersedes` | Task -> Task; Decision -> Decision | lineage; the old task is usually cancelled with reason; the old decision is Superseded by the new one | between decisions, made only by `fwd decision supersede`, which marks the old one Superseded in the same write (`fwd link` refuses it), and never undone: nothing moves a superseded decision back, so `fwd unlink` refuses it too, and a new decision supersedes the successor instead |
| `duplicates` | Task -> Task | lineage | none |
| `anchored_at` | Task -> CodeAnchor | the code this task concerns (a message names the anchor it is on in its own `anchor` field instead: `../DECISIONS.md`, D58, "Message subjects as typed reference fields") | none |
| `worked_in` | Task -> Scope | where the work on the task happens; who does it is the task's `assignee` | one accepted `worked_in` per task and scope, and any number of scopes per task, none of them primary (`../DECISIONS.md`, D136, "A task may be worked in several scopes", 2026-10-03; until then at most one per task, and a second was refused); its readers list a task's scopes in the order it came to be worked in them, by each relation's `created`, then its id (`ops::scopes_in`); taken off by retracting it (`fwd unlink`, the scopes on the task's panel through `ops::change_scopes`, which adds and takes off in one write), which tells no one; a start never moves a task out of its scopes ("Starting", below). It was `assigned_to`, meaning who works the task, until assignment became a field (`../DECISIONS.md`, "Assignment is an optional field on the task, never an edge", 2026-09-28) |
| `assigned_to` | Intention -> Principal | the intention is assigned to the principal bound to a session, one of that session's active intentions while it has not ended (Intention, below) | one accepted relation per intention and principal, which assigning again answers, and any number of principals per intention (`../DECISIONS.md`, D218, D219); made in the intention's project, whichever project the principal is in; made by `fwd intention assign` alone, which tells no one, and retracted by `fwd intention unassign`, which writes a comment on the intention naming whom it took it off, so that they, its other holders and whoever's words it is in are told (Intention, below; until 2026-12-03 it told no one). Until 2026-09-28 the name was a task's link to a scope, now `worked_in` |
| `attached_to` | Memory -> Principal | the memory is attached to the principal, and so to the session whose agent is bound to it (Memory, below) | one accepted relation per memory and agent, which attaching again answers, and any number of agents per memory; made in the memory's project, whichever project the principal is in, by the memory's making and `fwd memory attach` alone; retracted by `fwd memory detach`, with who, when and why in `closed_by`, `closed` and `closed_reason`, and it stays: attaching again makes another beside it. It tells no one |
| `touched_by` | Memory -> Principal | the memory bore on the principal's work at that time, on what `note` says (Memory, below) | made in the memory's project by `fwd memory touch` alone, one for each memory, agent and hour of the clock in UTC, and another where it names work that no touch of that hour names; never ended; `via` holds the scope its writer worked in as `written_in`, where the command found one, and as `bears_on` the ids of the tasks, questions and intentions the note names, each joined to the touch by a `mention` too. It tells no one |
| `step_of` | anything -> Task | `from` is a step of the task: a highlight to look at, a message, another task | acyclic between tasks, as `subtask_of` is (a checked step counts); made once per thing and task; `position` orders the checklist; checked by moving it to `resolved`, with `closed_by` and `closed` saying who and when, and unchecked by moving it back to `accepted` with them cleared; no other kind is ever `resolved`; a highlight's steps move with the first thread on it (Rules, Steps); taken off the checklist by moving it to `retracted` with the reason in `closed_reason`, by the task's creator or its assignee (Rules, "Taking a step off a checklist") |
| `mention` | Message -> anything; a `touched_by` relation -> Task, Message or Intention | the message's text, or the words a memory was touched for, name `to` inline, stored there as `[[<full id>]]` (a whole file at a version as its whole-file highlight's, `[[<full id>@<version>]]`) | one per reference in the text, written with the message when it is posted and never by `fwd link`; `via` is `{"inline": true, "ordinal": n}`, its place among the text's references from 1, with `"edited": true` added on one an edit of the text wrote; an edit keeps the relations of what the new text still names, taking their new places, and retracts those of what it no longer names, with the reason, all by the text the message comes to where another edit was made at the same moment (Message, "Inline references"); a page leaves it out of the message's own lozenges, since the text shows it, and lists it as "mentioned in" on what it names. One from a touch is written with the touch, one for each thing its words name, once however often they name it; it tells no one, stands as long as the touch does and is not unlinked (Memory, below), and the page lists none |
| `concerns` | Message -> Task, Relation, Scope, Intention | the triage agent's linking of a human utterance to graph nodes; for an intention, the one statement of which intention a comment is on, written with each comment on it (Intention, below; `../DECISIONS.md`, D274) | none |
| `cites` | Task, Message or Decision -> Decision; Decision -> Task or Message | `from` rests on the ruling `to`, so it needs re-justifying when the ruling is repealed or superseded; from a decision to a task or a message, the ruling was made in that task's or that question's context | a decision at one end or both, never the same entity at both; made once (citing again answers the relation that stands, and accepts it, with the new note when one is given, when it was only proposed) |

`fwd link`, and `fwd task create` for the relations its `--after`, `--under`, `--from` and `--motivated-by` make, refuse a relation whose ends are not of the kinds its row gives (`ops::joins`), naming them and what the ends are, since what every page reads from a relation rests on them (`cli.md`, "Relations").

`blocks` is not stored; it is the inverse of `depends_on` and is derived for display and queries.

**A kind a build does not know.** Builds of fwd differ in the kinds they know, and a build may be started on a store in which another wrote, so what a relation holds as its kind is read as one of three things (`crates/fwd-core/src/model/stored_relation_kind.rs`): a kind the build knows; a well-formed word it does not (lower-case ASCII letters, digits and underscores, a letter first, 64 characters at most), kept as that word; or no kind at all, a missing one, one that is no text or a malformed word, which reads as an error. What a relation of an unknown kind means, the build cannot tell, so:

- a command that lists relations passes over it and says how many it passed over and of which words (`cli.md`, "Relations"); a read that selects relations by a kind it names, as readiness and a checklist do, never meets it; and the page draws nothing for it;
- a record that holds its id names it as what it is, "a relation of a kind this build does not know", with the word: the other end of a relation the build does know is one such, and that relation is listed like any other;
- routing passes over it, saying so in the daemon's log, and tells no one of it;
- no write changes it: approving or rejecting it, and checking, unchecking or taking off a step named by its id, are refused with its id and its word (`ChangeRefused`), and a task is not moved to another project while the move would take one along, from the task or from one of its messages (`task_move::Refused::UnknownKinds`); one written while the task moves stays where it is, and fails the move once the task has moved with everything else that belongs to it. `fwd link` and `fwd unlink` take no word that is no kind of the build's.

### CodeAnchor

An interior sub-entity of a file (Manifold's pointing contract applied to source code): lines of one version of the file, its basis, named by git's object id of the content the person was looking at, committed or not; or with no lines, the whole file at that version (Daniel, 2026-09-28, "A whole-file reference is an anchor with no line range"). It is created when someone points at lines or at a file, once per key: the same lines of the same content in the same repository are one anchor on every machine. The key is made from the id of the repository's record, so where a project holds two records of one repository, an anchor made under either is found and no second one is made; a repository recorded anew in another store has another id and gives other keys. It is never mutated afterwards, except that an anchor made before keys existed gains its key and basis when a checkout can supply them. See `anchoring.md`.

```rust
#[derive(Component)]
pub struct CodeAnchor {
    pub repo: EntityId,              // a Repository's (above): a plain id, as a relation's end is, since the Commons' component has no page bindings a Ref could name
    pub path: String,                // repo-relative, at the anchored version
    pub anchor_key: Option<String>,  // "fwd-anchor:1:" + sha256(repo, path, basis_blob, range); absent on anchors made before keys until backfilled
    pub span_key: Option<String>,    // "fwd-span:1:" + sha256(anchored text, whitespace runs collapsed); absent for a whole file
    pub basis_blob: Option<String>,  // git's id of the content seen, written and pinned under refs/fwd/basis/; the lines count it
    pub head_blob: Option<String>,   // the file's HEAD blob when the anchor was made, if any
    pub index_blob: Option<String>,  // the file's index blob when the anchor was made, if any
    pub nearest_blob: Option<String>,// whichever of those two differs least from the basis
    pub basis_patch: Option<String>, // unified diff from nearest_blob (or an empty file) to the basis, up to 256 KB
    pub blob_sha: Option<String>,    // the first cut's basis, on anchors made before basis_blob; never written now
    pub commit_sha: Option<String>,  // context: the commit checked out when the anchor was made, if any
    pub side: DiffSide,              // Worktree (the file on disk) | Base | Modified (the left or right of a diff showing a revision)
    pub start_line: i64,             // 0-based, inclusive; 0 for a whole file
    pub end_line: i64,               // 0-based, exclusive; 0 for a whole file
    pub whole_file: Option<bool>,    // true for an anchor on the whole file; absent on anchors made before them
    pub anchored_text: String,       // the exact selected lines; empty for a whole file
    pub context_before: String,      // up to 3 lines
    pub context_after: String,       // up to 3 lines
    pub pieces: Json,                // [{basis_lines, head_lines, index_lines}]: runs committed, staged only, or in neither (the working tree, or the revision the anchor was made on)
    pub symbol_path: Option<String>, // optional tree-sitter path, later
    pub created_by: Ref<Principal>,
    pub created: i64,
}
```

### Message

A comment or note: durable, visible in the UI, with a status (Daniel, Q2). Everything a human or agent *says* is a message: a comment on a line of code, a comment on a task, a question to someone, a reply, a suggestion. There is no proposal model and no message kind (Daniel): a message is free text, and some messages ask questions or make proposals at the writer's discretion; whoever reads one decides what to do. The only structured notion of "proposed" is the Proposed status on a task or relation. What the message is about lives in typed fields of its own, and whom it asks in `context` (below).

A message is one entity of four components, all of which every message carries from its making, whatever it says (`crates/fwd-core/src/messages.rs`; D315, "fwd's messages move onto the Commons' Message component as part of the upgrade to Ankurah 0.10.2"), so that other applications of the Commons read what was said, by whom and when, and fwd's own component keeps what only fwd reads:

| Component | Properties | What it says |
|---|---|---|
| `Placement`, fwd's own | `project` | the project it is a message of (Placement, below) |
| `Message`, the Commons' | `content`, a collaborative text; `reply_to` and `thread`, each a message or none | what it says, in markdown; the message it answers; and, on a reply, the first message of its thread |
| `Created`, the Commons' | `created`, `by` | when it was written, and by whom |
| `MessageRouting`, fwd's own | below | what it is about, whom it asks and whether it is still open: what routing and the lists read |

```rust
#[derive(Component)]
#[component(label = "message")]             // the name a store knows it by
pub struct MessageRouting {
    pub priority: MessagePriority,          // Now | Next | Later; its writer's, and a question's may be set again (below)
    pub status: MessageStatus,              // Active | Resolved | Deleted
    pub task: Option<Ref<Task>>,            // what it is about (below): a task,
    pub anchor: Option<Ref<CodeAnchor>>,    // code (a highlight, on lines or on the whole file),
    pub scope: Option<Ref<Scope>>,          // a scope,
    pub decision: Option<Ref<Decision>>,    // or a decision; several of these, or none
    pub context: Json,                      // see below
}
```

A message gains two more of the Commons' components once there is something for them to say, and none is in a read of whole messages: `Edited`, when and by whom its text was last changed, from its first edit on ("Editing", below); and `Closed`, from its first resolving on, with when, by whom and the outcome `resolved`, each of which is none again on a message made active again. Its `status` stays what says whether it is open, by which every read of open messages selects. One that a migration made carries `Migrated` (below).

**A question's priority.** How soon a question wants its answer, `now` for a blocker, `next` for one wanted soon and `later` for one fine to answer someday, is its asker's to say, who knows what waits on it, and may be set again once it is asked, by whoever answers for it (`answering::Answerer`: its asker while that is at work, then the last agent that succeeded its asker, then the own thread of its asker's session, or the last agent that succeeded that thread), and by the person it asks, who knows when they will answer it (D312, "A question to a person says whether it is a blocker, wanted soon or fine to answer someday, and the Current Session page shows a blocker at a glance"; `question_priority::set`, `fwd message priority`). Anyone else is refused, a triage agent as such among them (`rules::can_set_question_priority`), and so is a message that asks no one, whose priority stays its writer's. It is no edit of the text, so the question gains no `Edited`.

**Editing.** A message's author may correct its text where it stands (`ops::edit_message`, `fwd message edit`), so that a correction does not split the discussion across two threads and leave the old wording in sight (Daniel, 2026-09-28, of a question an agent had sent him: "Are you able to edit this question?"). So may an agent that succeeded its author (Principal, `succeeded_by`), directly or through a chain of successions: an agent relaunched to carry on another's job answers for what its predecessor wrote, and corrects an answer the retired agent gave where it stands (task sVCUXcEg, after Daniel asked for an edit of an answer whose author, the triage agent, had been retired and succeeded; `../DECISIONS.md`, D114, a relaunched agent's user succeeds its predecessor's). No one else edits a message (`rules::can_edit_message`, given the author's successors in turn, which `ops::edit_message` reads from the principals as routing does: `routing::Successors::chain`); anyone else answers it with a reply, which keeps who said what. The edit replaces the whole text and changes nothing else: the message keeps its id, its thread, its place (when it was written) and its author, and its `Edited` records when its text changed and who changed it, set by every edit, the author's own included, and printed as `edited` and `edited_by`; the text it had stays in the entity's history, not in a field. The page's message row and `fwd message show --format text` name whoever made the last edit when it is not the author, since the words are then not all the author's (`web-ui.md`, "A message row"; `cli.md`, "Messages"). The new text is read as a post's is (below): its references are resolved and stored as full ids, and one that names nothing refuses the edit, writing nothing. A blank text is refused, and a text that stores as the message's own changes nothing.

A comment on a decision names it in a typed `decision` field, beside `task`, `anchor` and `scope`; every move of a decision records its reason as such a comment, and a reply to one carries the decision on.

**Inline references.** A writer names a person in a message as `@handle`, and anything by its id, the first six characters or more of it, or `D12` for a decision, after an at-sign (`@vwugaN8h`; the handle is tried first) or in double brackets (`[[vwugaN8h]]`, `[[D12]]`) (`../DECISIONS.md`, "Inline references are shadowed by `mention` edges", 2026-09-28). Posting a message (`ops::post_message`, which the CLI, the page and the extension all post through) resolves each one under the command line's prefix rules, stores it in the text as `[[<full id>]]` whatever was typed, so every reader finds the thing without a lookup, and writes one `mention` relation per reference in the same transaction (`messages::create`, which makes every message, the comment a move writes among them, and `messages::edit`). A reference that names nothing, or a start of an id that several ids share, refuses the post with a sentence naming it, so a typo is caught before anyone reads it. Text in code (between backticks, or in a fenced block) names nothing. A writer names a whole file at a version by its path from the repository's root in double brackets (task nVE7KTeSqiX0; `../DECISIONS.md`, D125, "Anything a message names in its text is a mention, whatever its kind"): `[[docs/cli.md]]` as it stands on disk, unstaged changes included, `[[docs/cli.md@index]]` its staged copy, `[[docs/cli.md@e13b8e2]]` (or a branch, a tag, `HEAD`) the file at that commit; a slash or a dot tells a path from an id (`crates/fwd-core/src/file_mention.rs`; `cli.md`, "Messages"). Posting reads the file in the checkout the command runs in and refuses one that is not there at that version; the file becomes its whole-file highlight (CodeAnchor, below), found by its key or made, and the text stores the reference as that highlight's full id, an at-sign and the version, `[[<full id>@<version>]]`, the version `worktree`, `index` or the full id of the commit a revision named when the message was posted. The version goes in the text, with the mention, because the highlight is keyed by its content and serves every version that holds the same bytes, so it cannot say which version the writer named (the lead's ruling of 2026-09-30 on that task); the `mention` relation points at the highlight as any mention points at what it names. That stored form reads again anywhere, with no checkout, as a forward's quote and an edit read their text, which an edit box writes back as the start of the highlight's id and the version; a reader draws it as the highlight's path and that version, the short commit, `index` or `on disk` (fwd-core's `anchor_name::AnchorName::file_at`). Messages written before 2026-09-28 keep their text as it was. An edit resolves the new text the same way and, in the same transaction, brings the message's `mention` relations to what the new text names: a reference to what the text named before keeps its relation, which takes the reference's new place among the references; a reference to anything else gets a new relation, whose `via` says an edit wrote it, and whose person or agent, not named before, hears of it (`agents-and-inbox.md`, rule 13); and a relation to what the text no longer names is retracted with the reason, which tells no one. After its commit an edit looks at the message again: where another edit was made at the same moment, it brings the relations once more to what the text the two came to names, in a transaction of its own, until there is nothing to change. Where it cannot look, or cannot write what it finds to change, the edit fails, saying that the message has its new text and that whether its mentions match the text could not be checked.

What a message is about is in typed fields, so that a task's, a highlight's, a scope's or a decision's messages are one reverse query away over the wire (`../DECISIONS.md`, D58, "Message subjects as typed reference fields"): `task`, `anchor` (code: a highlight, on lines or on the whole file), `scope` and `decision`, each optional, so a message is about one of them, several (a comment on a task about some of its code has `task` and `anchor`) or none (a question from the page's Ask box). The intention a comment is on is the one subject with no field: a `concerns` relation from the comment to the intention says it, written with the comment, so that an intention's comments are one reverse query away too (`../DECISIONS.md`, D274, which cites D58). A reply names the message it answers in `reply_to` and the first message of its thread in `thread`, and carries on what that message is about (`ops::post_message`). The messages about a record are read by its id whichever project wrote them, as its relations are, while a list of messages is its project's (`daemon.md`, "Projects in one node"). `context` keeps the rest: when the message asks something, either `to`, the id of the one principal it asks, or `asks`, set to `"project"` on a question asked of no one in particular (until 2026-09-29 `to` could hold the string `"supervisor"`, the role; a `to` that is no principal's id is shown as the word it holds), with beside it `asks_scope`, the id of the scope the question asks, fixed as it is posted: the scope `fwd ask --scope` or the page's Ask box names, else the first scope what it is about concerns, else the one its asker wrote it in; absent where none of these finds one. The triage agent of that scope answers it, else the one that serves the whole project, and while neither exists it waits, listed under its scope, or under the project for one that asks none (`../DECISIONS.md`, D122; `agents-and-inbox.md`, rule 5). `written_in` names the scope the author wrote a message in, the scope its command found (`--scope`, else the one its checkout finds), which routing reads for a message whose subject concerns no scope's work, so that a comment on code no task is near reaches the triage agent of the scope its author works in. `first_of_step` names, by its relation's id, the step that the command which added it wrote the message with as the step's first comment (`fwd step add <task> --path ... <text>`, `ops::add_highlight_step`), a fact the writer records rather than a time its clock gave, so that the step's list of the threads open on its lines leaves the comment out and rule 14 reports it as the step's first comment, whichever of the two routing reaches first (`agents-and-inbox.md`, rule 10; task WTCAd9la). `move` names the move on the comment that records why a decision moved (Decision, below) or a task did (Task, above). And `taken_off` lists, by their ids, the principals an act took an intention off, on the comment that records it (Intention, below), so that routing tells them though they hold it no longer; a reply does not carry it on. A comment on a line of code is a message with `anchor`; a question to Daniel about T72 has `to` and `task`; an agent's note after acting on a notification is a reply with `reply_to`. A message is `Resolved` when whoever it concerned has dealt with it: a question answered, a suggestion acted on or declined, a comment addressed. When a task is created in response to a message (a `discovered_from` or `motivated_by` relation to it), the message's author is notified that the task exists, which usually says more than a reply would.

### Notification

Created only when a specific principal needs to know about a thing (Daniel). Thin: it points at the target and at what triggered it; the content stays on the message or task. One per recipient. What one author does on one task (steps added, comments on it or on its steps' highlights) reaches each recipient as one notification, which grows while it stays unread (D95; `agents-and-inbox.md`, rule 10).

```rust
#[derive(Component)]
pub struct Notification {
    pub recipient: Ref<Principal>,
    pub notification_type: NotificationType,
    pub status: NotificationStatus, // Unread | Read | Dismissed
    pub priority: MessagePriority,  // denormalized from the originating message for inbox ordering
    pub created: i64,
    pub updated: Option<i64>,       // when the last item joined its batch, so it lists as new; absent on one that never grew
    pub target: Json,               // the primary entity this is about: {"type": "Task", "id": "..."}
    pub originator: Json,           // what triggered it: {"message_id": "...", "actor_id": "...", "scope_id": "..."},
                                    // why routing chose this recipient: {"why": "parent_author"} (agents-and-inbox.md),
                                    // and for a batch its items: {"batch": {"task_id": "...", "items": [...]}}
}

pub enum NotificationType {
    TaskAssigned,    // a task's assignee became you (until 2026-09-28: a task was assigned to your scope)
    TaskCommented,   // someone commented on a task assigned to you
    CodeCommented,   // someone commented on code near a task assigned to you, or on a highlight that is a step of your task
                     // (until 2026-09-29: near a task worked in a scope you owned, D108)
    Mentioned,       // a message names you inline (@you)
    QuestionAsked,   // a question addressed to you, or asked of no one when you triage the scope it asks, or serve the whole project where no agent serves that scope
    Replied,         // a reply in a thread you are in, addressed to no one (one with a `to` is a QuestionAsked to its addressee)
    TaskProposed,    // a task or relation appeared in Proposed status that you may approve or reject
    TaskCreated,     // a task was created in response to your message (discovered_from or motivated_by it)
    TaskUnblocked,   // a task assigned to you became ready
    ReviewRequested, // a task with needs_review was submitted; you triage one of its scopes, or serve the whole project where no agent serves one, or (with no triage agent to take it) you are its approver or creator
    Digest,          // what one author did on one task, collected while unread: steps added and comments (D95);
                     // until 2026-09-28 meant for status changes within 30 seconds, never built
    DecisionProposed,   // a decision was proposed that you may accept or reject
    DecisionCommented,  // someone commented on a decision you filed or ruled on (a move's reason is such a comment)
    DecisionRepealed,   // a decision that something of yours cites was repealed: re-justify what rests on it
    DecisionSuperseded, // a decision that something of yours cites was superseded by another
    StepAdded,          // someone added a step to a task you created or are assigned, with the threads open on its lines
                        // that you did not write in, are not asked by and were not told of (task WTCAd9la); their next items join it (a Digest)
    IntentionCommented, // someone commented on an intention assigned to you or in your words; a build from before 2026-12-03 cannot read it
}
```

"Delivered into an agent's context" is `Read` (the hook sets it on injection). A human's notification stays `Unread` until opened or marked. An agent's disposition is a reply message, not a field here. The daemon's routing service creates notifications (`agents-and-inbox.md`), and grows a batch while it stays unread (its type, target, priority, `originator` and `updated`); clients change only `status`, and reading or dismissing a batch ends it. There are two exceptions. Succession moves the old principal's unread notifications to its successor, rewriting each one's `recipient` once and recording whom it was for (`originator.for_id`; `agents-and-inbox.md`, "An agent's identity"; D114). And a question's priority set again is copied to each of its notifications (`routing::bring_priority_to_notifications`), which leaves `status` and `updated` as they are.

A notification's `status` is its recipient's to change: only the principal `recipient` names reads it, dismisses it, or settles it by replying through it or forwarding it, as the page marks no card of another principal's read (task AfhuiHYS; `rules::can_settle`). `fwd read`, `fwd dismiss`, `fwd reply` and `fwd forward` given a notification addressed to another principal refuse it, naming whose it is, and change nothing, and `fwd inbox --for <another> pop`, which marks what it prints read, refuses that principal's inbox before it prints anything (`cli.md`, "Inbox and notifications"); anyone may still answer the message behind it by the message's own id, which settles no notification. A successor is refused the notifications its predecessor kept, those it had read or dismissed, since the unread ones moved to it. Until 2026-09-30 those commands changed any notification's `status`, so that an agent that mishandled an id could take a notification out of another's unread inbox, and the triage agent kept a standing rule never to mark Daniel's notifications read.

### Scope

An area of work, which anyone may work in and several people and agents share (`../DECISIONS.md`, D85, which gave this project its scopes, and D108, "A scope has no owner: scopes are not assigned to principals", 2026-09-29). Tasks attach through `worked_in` relations, which say the work happens there (`assigned_to` until 2026-09-28); who does a task is its `assignee`.

A scope is one entity of two components: fwd's own `Scope`, and the Commons' `Title`, which holds its name (D295, "fwd adopts the Commons' Title, Description and the parts of Task during the migration to Ankurah 0.10.2").

```rust
#[derive(Component)]
pub struct Scope {
    pub status: ScopeStatus,   // Planned | Active | Paused | Blocked | Done | Abandoned
    #[active_type(YrsString)] pub intention: String, // what the work in it is trying to achieve
    pub context: Json,         // {"repo": "<upstream key>", "branches": ["feat/inbox"]}; older scopes carry a single "branch"
    pub started: Option<i64>,
    pub ended: Option<i64>,
    pub created_by: Ref<Principal>, // who made it: a record, which decides nothing
    pub created: i64,
}
```

Until 2026-09-29 a scope also had an `owner`, whoever made it and never changed, left over from the vision's scopes per team member (`../DECISIONS.md`, D1), and a heartbeat (`last_heartbeat`, `heartbeat_ttl_s`, default 600) that the implementer's hook recorded and nothing read but the page. The owner decided which scope a session could work in and bind its checkout to, who heard a comment on code near a task or on the scope, and where the page opened and what Claim offered; each of those now reads the checkout, the task's assignee or the triage agent of the scope instead (D108; per scope since D122). The `ScopeStale` notification, never sent, went with the heartbeat.

A scope may move from any status to any other; nothing orders them. `started` is when it first took a status past planned: a scope made planned has none until then (2026-09-28, when the page began making scopes with a status). `ended` is set when it becomes done or abandoned and cleared when it leaves them, as a reopened task's `closed` is. Its name cannot be blank, and it names branches only with the repository they are in, since a session finds its scope by the repository and the branch its checkout is on (`ops::create_scope`, `ops::edit_scope`, which every client's writes go through).

Local-only, kept by the daemon: the checkout registry (which clones and worktrees exist on this machine, and which scope each is bound to through `fwd scope attach-dir`: any scope, whoever made it, honoured while it is active), attached agent sessions (harness, session id, messaging socket path, pid, attached_at), and the last `fwd context` output hash.

### Decision

A ruling, recorded so that it has a stable name people and agents cite (`D12`), and so that when a premise changes (a ruling repealed or replaced) everything that rested on it can be found and re-justified rather than remembered and grepped for (Daniel's working rule for a repealed premise). Rulings are not only architectural: product, process, UX, naming and dependency rulings are cited and repealed the same way, so each carries an area rather than being an architecture record. A decision is not a task: the two stay separate kinds (Daniel, 2026-09-26: "proposed tasks and proposed/draft decisions may overlap, but the distinction is worth keeping"), and where they meet (a task that waits on a ruling, a ruling that implies work) the link is a `cites` relation, never a status on either.

A decision is one entity of two components: fwd's own `Decision`, and the Commons' `Title` (D295, "fwd adopts the Commons' Title, Description and the parts of Task during the migration to Ankurah 0.10.2").

```rust
#[derive(Component)]
pub struct Decision {
    pub number: i64,                    // the project's counter, cited as D<number>: one past the highest, at creation
    #[active_type(LWW)] pub status: DecisionStatus,  // Proposed | Accepted | Rejected | Superseded | Repealed
    #[active_type(LWW)] pub area: Option<String>,    // free text; by convention architecture, product, process, ux, naming, dependency
    pub scope: Option<Ref<Scope>>,          // the scope whose work it governs; none for the whole project
    #[active_type(YrsString)] pub context: String,   // why it came up
    #[active_type(YrsString)] pub decision: String,  // the ruling, in the decider's own words when they are quoted
    #[active_type(YrsString)] pub consequences: String,
    pub author: Ref<Principal>,             // who filed it
    pub decided_by: Option<Ref<Principal>>, // who ruled: the filer by default; Daniel for his rulings, whoever records them
    pub created: i64,
    #[active_type(LWW)] pub decided: Option<i64>,    // when it was ruled on (a day given for a ruling recorded later)
    pub closed_by: Option<Ref<Principal>>,  // who repealed or superseded it, whom routing leaves out
    #[active_type(LWW)] pub closed: Option<i64>,
    #[active_type(LWW)] pub closed_reason: Option<String>, // why it was rejected, repealed or superseded
    pub closed_reason_message: Option<Ref<MessageRouting>>, // the comment a repeal or supersession wrote, in the same transaction; its notifications carry it
}
```

**Moves** (verbs in the CLI; the status is never set directly; every move records its reason as a comment on the decision, written with the move):

| Verb | From | To | Notes |
|---|---|---|---|
| create | | Accepted, or Proposed with `--propose` | a ruling recorded as given names who ruled (`--decided-by`, else the filer) and may give the day it was ruled on (`--decided`); `--from` records the task, message or decision it was decided in, as a `cites` from the new decision |
| accept | Proposed | Accepted | the one who accepts is its decider; one who records a person's ruling (`--decided-by`) names that person instead |
| reject | Proposed | Rejected | the one who rejects is its decider and its closer; one who records a person's ruling (`--decided-by`) names that person as both; the reason is `closed_reason` too |
| supersede | Accepted | Superseded | names the ruling that replaces it, which must be another decision and already Accepted; creates the `supersedes` relation from the new one |
| repeal | Accepted | Repealed | nothing takes its place; what cites it needs re-justifying |

Nothing else moves: a rejected, superseded or repealed decision stays so, and a new decision takes its place. The number is one past the highest any decision of the project has, computed at creation from the decisions themselves; two clients creating at once could draw the same number, which is acceptable while v1 is single-user and would be a diagnostic later. A move has the same window: it checks the decision's status before its transaction, and Ankurah has no compare-and-set, so two clients moving one decision at once both commit; the status the last write sets stands (last writer wins) and both reasons stay as comments. Also acceptable while v1 is single-user, and a diagnostic later. The day a ruling was made is kept at noon UTC when it is given as a day, so it is that day in every time zone people are likely to read it in; logs show days in the reader's own time zone.

**Scope** (`../DECISIONS.md`, D93, "A decision may be attached to the scope it governs; one attached to none governs the whole project, and its area is its type", 2026-09-28). A ruling given about one scope's work, such as one branch's review, read on the Decisions page as a rule for the whole project, since nothing said how far it reached (Daniel, 2026-09-28: "decisions should be attached to their relevant scope (and have their type specified) such that in any given context (project wide, or a specific scope) the list of decisions isn't overwhelmingly long"). So a decision may be attached to the one scope whose work it governs, as it is recorded (`fwd decision create --attach`) or later (`fwd decision attach`), and detached (`fwd decision detach`), after which it governs the whole project again. A decision attached to no scope governs the whole project: one recorded without `--attach`, one detached, and every decision recorded before the field existed, where the field reads as none. In the context of one scope, the rulings that apply are the project-wide ones and those attached to that scope (`rules::applies_to`), which is what the Decisions page lists for a scope and `fwd decision list --attached <scope> --project-wide` prints. The area says what kind of ruling it is; the scope says how far it reaches. Attaching and detaching change neither the ruling nor its status, so they tell nobody (routing reads a decision's status alone) and ask no permission of their own: whoever may comment on a decision may attach it (`ops::attach_decision` and `ops::detach_decision`, which refuse a scope that does not exist, as `ops::create_decision` does). Which answers become records at all, and when a ruling is attached, is the primer's to say (`../using-fwd.md`, "Decisions").

**Routing** (`agents-and-inbox.md`, rules 11 and 12): a proposal reaches the triage agent of the scope it governs, else the one that serves the whole project, and the project's people; a comment on a decision (every move's reason among them) reaches whoever filed it and whoever ruled; a repeal or a supersession reaches the authors of everything that cites the decision, which is the retraction audit's inbox side, carrying the comment the move wrote (`closed_reason_message`), and that comment's own notifications leave those authors out (the comment names its move in `context.move`), so no one hears of one move twice. None of them reaches whoever caused it.

**The log.** `fwd decision export` renders every decision as markdown in the style `docs/DECISIONS.md` was written in by hand, headed by a comment saying it is a rendering: the rulings that govern the whole project first, under "Project-wide", then each scope's under the scope's name, the scopes by name, so that whoever works in one scope reads the project's rulings and that scope's; within each, in force, proposed, then rejected, superseded and repealed, each by number (a status with no ruling is left out); each entry `- **D<n>: title** (area, governs <scope>, day, decided by …): the ruling`, a project-wide one naming no scope, with its context, consequences and links. `scripts/import-decisions.py` turned the hand-written file into records once; from then on the file is that rendering.

### Intention

A statement of something wanted, a title and a description that belong to no one, which parties are aligned or not aligned with (D229), built on the Ankurah Commons' components (`ankurah-commons`: `cognition`, `records` and `text`) rather than fwd's own, so that the records can be shared with other applications of the same components (`crates/fwd-core/src/intentions.rs`). Each is one entity carrying several components, and whose words its description holds is a quotation beside it:

    an intention  Placement + Intention + Title + Description + Created, later Edited once reworded
                  and Closed once fulfilled or withdrawn
    a quotation   Placement + Quotation + Created, Attribution when someone else wrote the words
                  down; a relates_to relation from it to the intention

`Intention` has no property and says that the record is an intention; its title and its description, which is a collaborative text, stand in `Title` and `Description`. `Created` says who wrote the record down and when, `Edited` when and by whom it was last reworded, and `Closed` when, by whom and why it ended, and how, as its `outcome`: `fulfilled` or `withdrawn`. The Commons keep no status on an intention: it is open until it carries `Closed` with a time. A read finds only the entities that carry every component it names, never those that lack one, so a read of the open intentions reads the intentions, then leaves out those that carry `Closed`.

An intention carries no `Attribution`. The words as someone gave them are a `Quotation` (`crates/fwd-core/src/intentions/quotation.rs`): its `text`; `said`, when the words were said, where known, which is where whoever wrote them down gave their own; `Created` for who wrote them down and when; and `Attribution` naming their speaker when that was someone else. Each wording given makes one, at `fwd intention create` and at each `reword` that gives new words, so the quotations of the words before stay. The latest, by when it was written down, says whose words the description holds: what `fwd intention show`, `fwd context` and the session view show apart from the words (D227), and whose they must be for the intention to be reworded or ended (`cli.md`, Intentions). A quotation is optional (D229): an intention none supports shows no speaker, and no one is known to change its words. The relation is `relates_to` until fwd's relations move to the Commons' edges, where it becomes `supports`.

Each of the Commons' components is minted: its definition, whose id says which component it is, comes with the Commons, and a node installs it at its own first use of the component. The daemon binds each one that fwd writes as its node starts, before anyone joins it (`crates/fwd-core/src/minted.rs`, `crates/fwd-core/src/durable.rs`), since a definition that a client is the first to use never reaches the daemon with the record, and the daemon then waits a second for each name it lacks, twenty-four seconds for the first intention of a store (seen in Ankurah 0.10.2). A store that has the definitions is left as it is. fwd's own components are not minted: a client registers them with the daemon, and a store knows each by its label.

A project's lists read an intention through its `Placement` and its other components in one query that carries the project, so no list leaves the project out; a record read by its id is the project's, and one an id names elsewhere is followed into its project, as a record that names its project itself is (`crates/fwd-core/src/project_graph/record.rs`). An intention, and each quotation of its words, is placed in the project of the command that records it. Only the speaker its latest quotation names changes its words, in person or through someone who writes them down for them (`cli.md`, Intentions).

An intention is assigned to the sessions whose work it governs, and may be assigned to several (`../DECISIONS.md`, D218). A session's identity in a project is today the principal bound to it, so each assignment is an `assigned_to` relation from the intention to that principal, a record of its own, so that two sessions assigning themselves one intention at once lose neither (D219); it lives with the intention, in its project. A session's active intentions are those assigned to it that are neither fulfilled nor withdrawn, which `fwd context` prints before everything else (`cli.md`, Sessions).

Whatever is done to an intention that whoever works by it must hear of is written with a comment on it, a message joined to it by a `concerns` relation written in the same transaction (Message, above; `../DECISIONS.md`, D274), so that its holders hear at once (`crates/fwd-core/src/intentions/acts.rs`; `agents-and-inbox.md`, rule 15): a response is such a comment and nothing more, and a rewording, a fulfilment, a withdrawal and taking it off principals each write their change and a comment saying what it was in one transaction, whoever makes them, so that a refused act leaves neither (`cli.md`, Intentions). Assigning it tells no one.

**Where fwd departs from the Commons' doc comments**, so that a later dump and load into a Commons store loses nothing: `Created.by`, `Edited.by`, `Closed.by` and `Attribution.speaker` hold the ids of fwd's principals (Principal, above), which do not carry the Commons' principal component yet (`crates/fwd-core/src/lifecycle.rs`). A message's `Created`, `Edited` and `Closed` hold them too.

### Memory

Something an agent learned that a later reader should know or act on, kept so that no one has to learn it again (`crates/fwd-core/src/memories.rs`). What a person ruled is a decision, what is wanted is an intention, what concerns one task is a comment on it, and where work stands is its tasks; a memory is what is left. Each is one entity of several components, made in one creation:

    a memory      Memory + Title + Reason + Description + Created + Placement, later Edited once
                  reworded and Closed once superseded or withdrawn

| Component | Whose | What it says of a memory |
|---|---|---|
| `Memory` | fwd's, with no property | that the record is a memory |
| `Title` | the Commons' | one sentence that stands alone, which every list shows, of at most 200 characters on one line |
| `Reason` | the Commons' | why it is worth keeping, and what it rests on, which is how its writer knows; never blank when it is made |
| `Description` | the Commons' | what the sentence cannot carry; an empty text for most |
| `Created` | the Commons' | who wrote it down, and when |
| `Placement` | fwd's | its project |

`Closed`, once it has a time, says when, by whom, how and why a memory ended, its `outcome` being `superseded` or `withdrawn`; until then the memory is open, and it has no status of its own. Every memory carries the six from its making, so a read takes a memory whole by them, and reads `Edited` and `Closed` one record at a time: a read that named one of these would leave out every memory that lacks it. A memory that lacks one of the six, or whose `Closed` holds a word this build does not know, cannot be read, and is counted as such by its id, never taken for an open one. An attachment that cannot be read puts its memory among those that could not be read too, since where the memory stands is not known then: for `show` and a project's list, whomever the attachment is to, and for a session's lists and acts where it is to that session.

**A memory is attached to a session**, the one whose agent wrote it down, and may be attached to others (`crates/fwd-core/src/memories/attachments.rs`). fwd holds no record of a session, so each attachment is an `attached_to` relation from the memory to a principal of one of the session's agents, and what a session has attached is what any principal of its agents has, in every project, those of finished subagents among them (`memories/actor.rs`). The relation is made in the transaction that makes the memory, so none is ever made attached to no one. An agent writes and attaches for itself alone; a person writes and attaches none yet. A second memory with the sentence of an open memory of the project, but for case and spacing, is refused, whether that one is attached to someone or to no one, so that a command run twice makes one memory, and so do two agents that learned the same. Detaching ends the attachment and keeps it: who let the memory go, when and why stay on the relation, and the memory stays, open. Several memories are attached together, or detached together, all of one project's or none. Whoever finds a memory is told first whether it is attached to them, and if not, to whom it is or from whom it was detached last and why (`memories/standing.rs`), so that no one takes it to hold more broadly than where it was learned.

**A memory is touched** when an agent says that it bore on its work: a `touched_by` relation from the memory to the agent's principal, with when, in which scope and what for, whether the memory is attached to it or not (`memories/touches.rs`). It is said on purpose, and no list, `show` or printed context touches anything, since being shown is no use. One is kept for each memory, agent and hour of the clock in UTC, by any of the agent's principals, so that each hour a memory was used in shows a use: in that hour the touch that stands answers for the next, unless the next names work that none of them does. That work is the tasks, questions and intentions the words name in double brackets. It is kept as ids beside the words, in the order named, and each is joined to the touch by a `mention`, as to a message that names it, so that the memory can be found from the work; a name of nothing, or of anything else, refuses the touch before anything is written. Touches are never ended, and grow in number, so the attachments that stand in the toucher's own session keep the time of the last one (`last_used`), and a reader of what a session has attached reads no touch; another session's attachments are left as they are.

**Lists go by when each memory came**: those attached to an agent or a session by when the memory first came to them, by the attachments that stand, a project's by when each was written down, the newest first and then by id. No touch moves a memory in a list. Nothing acts by age: no memory is ranked, hidden or dropped because time passed or because nobody used it.

**A memory is selected by its project or by its id alone**, by a read that names `Memory` beside `Placement`, which places other kinds of record too, and an attachment by its ends and its kind, or by its project and its kind. A project's attachments are read in ranges of ids, for its list and where the sentence of a new memory is compared with the project's, and so are its memories for the list, so that neither fails for how many the project holds (`crates/fwd-core/src/project_graph/in_parts.rs`); everything else is sorted and filtered after the read. `Memory` has no property to select by. Its title, its why and its description are on components that other kinds of record carry, so a selection by one of them would ask the memories and those records alike. **Nothing selects by `last_used`**: until the first touch dates an attachment no relation has it, and the store's engine answers a selection that names a property no record has by loading every record of the store in one statement, which fails outright on a store of tens of thousands (`crates/fwd-core/src/project_graph/held.rs`).

### Placement

The project a record is placed in, as a component on the record's own entity, where none of its other components names one: the Commons' components name no project, so an intention, a memory, a quotation, a repository and a message each carry it. It holds the project and nothing else:

```rust
#[derive(Component)]
pub struct Placement {
    pub project: Ref<Project>,
}
```

### Migrated

That a migration made the record, and which, as a component on the record's own entity, so that a record which states what another one held is told from one that someone made:

```rust
#[derive(Component)]
pub struct Migrated {
    pub migration: String,            // the migration's name, such as `intention_words` or `ankurah-0.10/hold-reason`
}
```

A comment that carries it names as its author whom the earlier record leads to, who may never have written the words, so wherever such a comment is shown with its author the name is followed by "carried over at the migration", and its JSON has a key `migrated` (`crates/fwd-core/src/messages/migrated.rs`; D326, "A hold's comment that the move to Ankurah 0.10.2 wrote is marked as carried over"). Quotations of the words that intentions once held themselves carry it too. One command of fwd makes records that carry one, `fwd admin record-past-hours`, which writes the active hours of the past (ActiveHour, below) under the name `past-hours`; no other does.

### FormerId

An id a record had before it was renumbered, kept so that what people cited for months still finds the record. Moving the projects' separate stores into the daemon's one store gave every record a new id, and the move to the format that began with Ankurah 0.10 gave it another, so one record can have several former ids, one record each.

```rust
#[derive(Component)]
pub struct FormerId {
    pub project: Ref<Project>,
    pub former: String,               // the earlier id as people wrote it, its base64 text, which a cited prefix is matched against
    pub record: EntityId,             // the record it names now, of any kind above but Project; re-pointed when the record is renumbered again
}
```

Every place that takes an id accepts a former id, whole or as a prefix, beside current ids (`crates/fwd-core/src/former_ids.rs`): the command line's id resolver, by which a scope is named by its id too, the reference parser and a checklist step (after its number, and among that checklist's steps alone), which read every project's former ids since a typed id names a record of any project (D181); an id a record holds, which is followed through the former ids of any project; the page's router and lozenges, which read those of every project, among which the project's own decide where it keeps such a one (`ProjectGraph::renumbered_own_first`); what the `--as` of `fwd session view` names, among every project's, since the view is of one person in all of them; and, in the project's graph alone, a principal's name anywhere else (`--as`, the page's `?as=` and `?for=`, after the handle), the scope a checkout was bound to, and the page's pickers. While the node keeps no former id, as on a store whose records were never renumbered, none of these reads is made. A prefix that names two records is refused with both listed, saying which matched through a former id. A text written before the renumbering keeps the former id as it was typed and reads as naming the record; its JSON gives the record's id and, as `former_id`, the id it stores. Only the move that renumbers records writes these.

### SessionConversation

Which principal session a Claude Code conversation belongs to, so that the session outlives it (`agents-and-inbox.md`, "A principal session across its conversations"; `../DECISIONS.md`, D276, D277, D278 and D280). A principal session is the session an agent's identity stays with across its conversations, in the Claude desktop app a row in the app's sidebar, inside which the app starts a new conversation, with a new id, at a rewind and at a `/clear`, while a principal is bound under its session's key, the app's id for the session. Whatever names a conversation finds the session's key through these: a hook's input, an unstamped command's `CLAUDE_CODE_SESSION_ID`, `fwd context --session`, the session view and its address.

```rust
#[derive(Component)]
pub struct SessionConversation {
    pub project: Ref<Project>,        // the project the command that recorded it ran in, which groups it and decides nothing
    pub conversation: String,         // the conversation's id, which Claude Code calls the session's id
    pub session: String,              // the key of the principal session it belongs to: the app's id for the session
    pub first_carried: Option<i64>,   // when the first command that carried it recorded or first carried it; none for one recorded from the app's list that no command has carried
}
```

The first command that carries a conversation with the app's id, where the app's own record of the session lists it, makes one for it and one for each other conversation that record lists and no command has recorded, in one transaction with the move of the session's principals to its key in every project (`crates/fwd-core/src/session_key.rs`); fwd never infers one, so a session forked from another never takes its principals. They are read in every project, whichever one made them, since a session's agents act in several; while the node holds none, a read by conversation or by session reads nothing (`crates/fwd-core/src/project_graph/conversations.rs`), since the store's engine answers a selection that names a property of a component it holds no record of by loading every record of the store (`held.rs`, beside it), which every stamped command would pay. A conversation two records give to two sessions, or one record gives to one session while the app's record of another lists it, is refused, naming both. No move takes a principal from under one that two records give to two sessions. Two first commands at once may each make one, which name the same session. `first_carried` says which of a session's conversations is the latest, whose principals are brought to the session's key first where some are still bound under a conversation's own id (`session_key::catch_up`).

### ActiveHour

That a session was at work in an hour of the clock: an agent of it, its own thread or a subagent, ran an fwd command in that hour, a read among them. How fresh a thing is to a session is measured in the session's active hours (`../DECISIONS.md`, D288, "A row on the Current Session page shows how fresh it is, by a small age and a subtle colour, measured in the session's active hours").

```rust
#[derive(Component)]
pub struct ActiveHour {
    pub project: Ref<Project>,        // the project the command ran in, which groups it and decides nothing
    pub session: String,              // the session's full id, its issuer and its key, `<issuer>:<key>`
    pub hour: i64,                    // the hour, by its first millisecond since the epoch, in UTC
}
```

The first such command of an hour in a project makes the record, for the session by the key that command finds, and nothing changes it afterwards (`crates/fwd-core/src/active_hours.rs`). Two first commands at once may each make one, and so may one after the session's key has changed within the hour, as it does when its conversation is recorded for it (SessionConversation, above); and a session whose agents act in several projects has one in each, so whoever counts a session's hours counts the distinct ones. An hour in which a session's agents worked and ran no fwd command is not recorded, since fwd knows of none.

The hours from before fwd recorded any are written by a command run once in each project, `fwd admin record-past-hours` (`cli.md`, "Maintenance"; `crates/fwd-core/src/active_hours/past.rs`), and each carries Migrated. They are the hours in which the project's principals wrote, by what its records say of who and when: who made a message, an intention, a memory or a quotation, who last edited it and who ended it; who made a task, a scope or a code anchor; who made a relation, a touch and an attachment among them, and who ended it; and who filed a decision and who closed it. The command takes every hour that the records show and the project holds no record of, whenever the act was, so also one that a command could not record since. Each principal's subject gives the session, by the key it has when the command runs. A past hour is therefore an hour of its writer's present session: the records say which principal wrote and not which session used the principal then, so one in which the principal was another session's, or no session's, or in which a person wrote under its name with a typed `--as`, is an hour of a session that did not work in it. No writer is guessed: a record that carries Migrated, an edit that names no editor and an ending that was taken back show no hour, who ruled on a decision is not taken for who wrote it down, and a principal whose conversation is recorded for more than one session is left out and counted. An hour in which an agent only read shows in no record. An hour that the project holds already, under the session's id or that of a conversation recorded for it, is not written again by a later run, and one that has a record of each kind is an hour that a command opened.

A session's active hours are read in one place, `active_hours::of_session`: in every project, each hour once, and from an hour on, that of the oldest moment the reader measures from, so that a session of many months is not read whole. What a reader of them listens to for the next is chosen there too (`LiveRead::active_hours_of`): the same hours, live, or any active hour while the node holds none. They are the hours recorded under the session's id and those recorded under the id of each conversation recorded for it (SessionConversation, above), with the same issuer: until a conversation is recorded, its commands open their hours under the conversation's own id, and no record of an hour is changed when the session's principals move to its key. While the node holds no record of an hour, both the read that looks for one and the read of a session's ask only whether it holds one, by a read of one record at most, as with a conversation's (`crates/fwd-core/src/project_graph/active_hours.rs`).

## Rules (implemented once, in fwd-core)

**Readiness** of a task is three-valued, following Manifold: `ready`, `not_ready`, `unknown`.
- A dependency is followed wherever it leads (`../DECISIONS.md`, D176): a task of another project gates readiness as one of the task's own does, and each reason that names it names its project (`BlockedByTaskIn`, `DependencyClosedIn`).
- `ready` when: `status == Open`, the present is not before `not_before` when the task has one (Task, "Availability overlays"; the rule takes the present as an argument, so that it stays pure), and every accepted `depends_on` target is `Done`.
- `not_ready` when any of those fails for a known reason (the reason list is returned: `BlockedBy` with each accepted target still to be done, `NotYetDue` with the date, and `Status` with the status where that is not open, as `Status(OnHold)`), and when a `depends_on` target is one the node holds no task for, which cannot be followed here and so blocks (`DependencyNotHeld`).
- `unknown` when a dependency target cannot be read by a reader that holds only some of the project's tasks, as the page's store does; the CLI never reports "no blockers" for an incomplete domain.
- A Cancelled or Rejected dependency target makes the dependent `not_ready` with reason `DependencyClosed`, which the triage agent brings to its lead to resolve (retract the relation or cancel the dependent), as it brings everything that needs a decision (`../DECISIONS.md`, D129).

**Active, backlog, on hold**: the tasks assigned to an agent that are not finished stand in three lists, by the status of each (`TaskStatus::listed_as`; D287, "Active Tasks lists only what is being worked on now; what is next up for the session is its backlog, shown as a count"): active while in progress or in review, the work it does now; in its backlog while open or proposed, what is next up; and on hold. `fwd context`, for the agent, and the session view, for the person, list an agent's tasks by this one rule, so that both name the same tasks as active (`cli.md`, "Sessions").

**The age of a thing in a session** is the number of the session's active hours (ActiveHour, above) that began after the hour in which the thing was last used there (`fading::age`; `../DECISIONS.md`, D288). The hour of the use counts 0 and the session's next active hour 1, so a thing used at 10:50 is 1 active hour old once an agent of the session runs a command at 11:10, and one used on a Friday evening is as old on Monday morning as it was then, until the session's first command. A session whose agents run no command ages nothing. A subagent's command ages what the whole session holds, and a thing that two sessions hold has an age in each. Age 0 says that no active hour of the session's is recorded after that of the use, whenever that was, which is also so where none is recorded at all, and nothing of the present. An hour in which the agents worked without an fwd command is not counted, so a thing may look fresher than it is. It may look older than it is where an hour of the past is counted for a session that did not work in it (ActiveHour, above).

**What stands, fades and is forgotten**: by its age in a session a thing stands there, fades, or is forgotten there (`fading::Fading`). Each kind has its lines, in one table (`HeldKind::lines`). A memory stands up to 8 active hours, fades up to 24 and is then forgotten. A question and an intention fade past 8 and an active task past 4, and none of the three is ever forgotten, since somebody owes it or works by it. A task in the backlog or on hold waits by somebody's choice and stands at every age. Work on a thing, its coming to the session among it, and a touch of a memory each make it as old as they are. A mention, the naming of it in a message or in the words of a touch, counts as a use that was one hour past the first line when it was made, so it keeps a memory from being forgotten and makes nothing stand. Of these the one that makes the thing youngest gives its age. A thing one of whose uses, or whose session's hours, cannot be read is not known to have faded. Nothing is written for any of this, and it ends, closes and detaches nothing. No list and no view goes by it.

**Cycles**: `depends_on`, `subtask_of` and `step_of` are each acyclic over the relations that hold (accepted ones, and for steps checked ones too), followed from record to record into whichever project they lead (`ops::edges_reachable`), so a cycle through two projects is refused as one within a project is. A create or approve that would close a cycle is refused (exit 5) with the cycle listed. A cycle that arrives through sync is recorded as a diagnostic and the involved tasks show `readiness = unknown` until repaired; no edge is dropped automatically.

**Starting**: `fwd task start T72` sets `status = InProgress` and makes the caller its assignee, and, when the caller works in scope S3 and the task is worked in no scope, makes the task `worked_in` S3, in one transaction. It is refused while the task is assigned to someone else, so two people never hold one task; `fwd task assign` reassigns it first. A task on hold is started as an open one is, which is how its assignee goes on with it (`rules::can_start`; Task, "On hold"). A start is refused while the task is worked in scopes none of which is S3 as well, so that a start never moves a task out of the scopes someone chose for it (`../DECISIONS.md`, D87, "Starting a task worked in another scope is refused, with a prompt to switch to that scope first", 2026-09-28): the refusal names each of the task's scopes and how to switch to one, `--scope` for each and a binding of the checkout for each active one (`rules::can_start_in`), and `fwd task next` passes such a task over. A task worked in several scopes starts from any of them and stays in each (D136, "A task may be worked in several scopes"; until 2026-10-03 only a race could leave a task in two, and it started from either). Before D87, a start from another scope moved the task there, retracting its `worked_in` to the scope it left. A person with no scope starts a task all the same, and the task's scopes stay as they are. The page's Start button makes the same start, in the first of the task's own scopes, which changes none of them, or, for a task worked in no scope, in the active scope the button names, or with several active the one chosen in the picker after it, and shows only where the start would be let through, so never on a task assigned to someone else (`web-ui.md`, the Tasks page); until 2026-10-03 it read "Claim, in <scope>" and showed on every open task. Until 2026-10-03 a start also wrote the scope it was made in into the task's `context` (`scope_id`), which nothing reads now. Until 2026-09-28 a claim was the start plus an `assigned_to` relation, refused while another accepted one existed (the answer to Q2; `../DECISIONS.md`, "Assignment is an optional field on the task, never an edge"). Until 2026-09-29 agent scopes recorded a heartbeat, and the design marked a scope whose heartbeat was older than its time to live "stale", for the triage agent to reassign its tasks; nothing was built on it, and it went with the owner (D108).

**Steps**: checking a step moves its `step_of` relation from `accepted` to `resolved`, and unchecking moves it back; the rules refuse `resolved` on every other kind, and a proposed, retracted or rejected step is on no checklist to be checked (`rules::check_step`). A highlight's steps and the first thread on it, the thread started first that answers no other message and is not deleted (`rules::first_thread`), move together, so that a checklist and the conversation on its lines never disagree (`../DECISIONS.md`, D99, "Checking a step resolves its highlight's first thread, and resolving that thread checks the step; each control says it does both", which superseded D91): checking or unchecking any of the highlight's steps resolves that thread's first message or sets it back to active, and resolving it or setting it back checks or unchecks every step the highlight is, each member that moves recording who moved it and when (a message in its `Closed`, a step in its `closed_by` and `closed`), in one transaction. A later thread, a reply, a step that is a message or a task, and a highlight with no thread move alone (`rules::move_step_and_thread`). None of it notifies anyone: it adds nothing for routing to react to.

**Taking a step off a checklist**: a step that no longer belongs on its task's checklist is retracted rather than checked, with who, when and the reason in its closing fields, and what the step is stays (task 9dvGW0EI, "Take a step off a checklist and retire its highlight in one command: fwd step remove"). Only the task's creator and its assignee, whose checklist it is, take a step off (`rules::can_remove_step`); anyone else is refused with a sentence naming them. Retiring a highlight as its step comes off resolves the first message of every thread on it that is open, so the editor stops drawing it, and resolving its first thread checks the highlight's steps on other checklists, as the rule above (D99) moves them (`rules::retire_highlight`); all of it is one transaction, which adds nothing and so notifies no one.

**Acceptance**: with `needs_review`, `accept` must come from a principal other than the one who submitted.

**Editing a message**: only its author edits it, and an agent that succeeded its author, directly or through a chain of successions (`rules::can_edit_message`); anyone else is refused with a sentence naming the author and pointing to a reply instead, or to the agent that carries on the author's job now (Message, "Editing").

**Rights** (policy configuration, not code): by default humans do everything directly; a triage agent may, in the scopes it serves or, endorsed, in the whole project, create `concerns` and other relations, append to `why`, `what` and `done_when`, and create tasks (Proposed) and subtasks directly; it approves or rejects Proposed tasks and relations, and accepts or returns a review, only where a person's words or a recorded decision plainly settle it, bringing every other to its lead (`../DECISIONS.md`, D129, "The triage agent is a Sonnet agent that annotates and relays"), and asks a person, in a message, for cancels and retractions; implementer agents move their own assigned tasks' status, create subtasks of them directly, create everything else as Proposed, and ask for the rest in a message. Whoever may comment on a decision may attach it to a scope or detach it, the ruling being unchanged (D93). (Provisional, Q5.)

**Where rules run**: each rule is a `fwd-core` function used twice: as a pre-check in the client (to explain a refusal before committing) and in the daemon's validation service (to catch races and misbehaving clients after the fact, marking violations with a diagnostic and, for relations, `status = Rejected`). With multi-user the second use moves into `PolicyAgent::check_event` and becomes a refusal at commit.

## Derived views the daemon serves

- Task with computed readiness, blockers, dependents, subtasks, its assignee and the scopes it is worked in, its steps with how many are checked, open messages.
- The "frontier": ready tasks, the caller's first, then unassigned ones; tasks assigned to someone else are left out.
- Scope with tasks, inbox counts, and local-only fields.
- Graph neighbourhood: bounded traversal from roots over selected relation kinds, with explicit `omitted` counts (Manifold's rule: no implied completeness).
- Inbox: `recipient = ? AND status != 'Dismissed'` ordered by priority then created, the simplikeys query.
- Project diagnostics: cycles, orphaned anchors, old proposals. (Until 2026-10-03 also a task worked in two scopes, which a task may be since D136.)

## What v1 does not model

Of time, one date on a task is modelled (Task, `not_before`); due dates, estimates and recurrence are not. Nor are multi-target relations (RefSet) and per-field permissions. References from one project's records to another's are ordinary ids: no field records the far end's project, which a reader reads from the record it follows (`daemon.md`, "Projects in one node"). Each has a place to grow without changing the CLI.

## Implementation notes

fwd's own components live in `crates/fwd-core/src/model.rs`, and `crates/fwd-core/tests/roundtrip.rs` writes a store of records, opens it again and reads them back. fwd builds against the published Ankurah 0.10.2, since its move there, with the Commons from git at one commit (`Cargo.toml`), on stable Rust; no nightly toolchain is needed. Until that move `fwd admin migrate` carried a graph that an older build wrote over in place.

What the design above depends on, each seen in Ankurah 0.10.2 unless it says otherwise:

- **A read that selects more than 32,766 records fails whole.** The store's engine loads what a selection found with one value for each record in one statement, and SQLite takes no more. The read of the messages about any of several records asks in parts (`IDS_PER_READ`, `crates/fwd-core/src/project_graph.rs`), and so do the read of a project's relations of one kind that a new memory is compared by and the read of every record of one kind a project holds (`relations_of_kind` and `all_in_parts`, `crates/fwd-core/src/project_graph/in_parts.rs`): each part is a range of ids and finds 1,000 records at most (`RECORDS_PER_READ`), and a range that comes back full is read again as its two halves. The page holds no collection of the former ids, which can come to more than that: it asks about one when it meets it, and reads none while the node keeps no former id, which it asks first (`crates/fwd-web/src/store/former_id_lookups.rs`). It does hold a project's tasks, relations, messages and highlights whole (`crates/fwd-web/src/store.rs`), so one of those lists that grew past that size would not load.
- **A selection that names a property of a component no record of the store carries loads every record of the store**, and so fails whole on one past that size; a selection that names no property does not. So a read by a property of a component that a store may hold no record of asks first, by such a selection, whether there is one (`crates/fwd-core/src/project_graph/held.rs`).
- **A read of several components finds only the records that carry each**, and says nothing of the others ("Components", above). It may nest a tuple in a tuple, as `(TaskView, TaskParts)` does; a creation takes a flat one.
- **No read promises an order**, and a read of one component, a read of several and a live query each give their own, so whatever lists records sorts them, down to the id where nothing else tells two apart. No read carries an `ORDER BY`: in the browser's engine one leaves out every record that lacks the property (`scripts/check-no-order-by.sh`).
- **In the browser's engine a comparison that is weighed on each record, as an `IN` or one under an `OR` is, fails the whole read on a record that lacks the property** or the JSON path it compares, where SQLite passes the record over, so such a comparison of one a record may lack is guarded by `IS NOT NULL`, and so is every comparison of a JSON path (`crates/fwd-core/src/project_graph/selections.rs`). A plain `=` on a property, alone or joined by `AND`, is read as a range of its index, which holds no record that lacks the property, and carries no guard.
- **A client that is the first to use a minted component waits** for the daemon to learn it, so the daemon binds each at its start (Intention, above).
- **A component of a record other than the one that names its project is bound before it is edited**, so that edit waits, where one of the component that names the project does not (`ProjectTransaction::edit_part`).
- **An empty collaborative text reads as `PropertyError::Missing`** on a record made with it, and as an empty string once a text was emptied; both go through one function, which gives `""` for either (`project_graph::text`).
- **A fresh entity appears in a change set as both `added` and `appeared`**; the routing service consumes `added` only and keeps a bounded set of handled ids (`crates/fwd/src/services.rs`). A component given to a record later makes a live query that names it report the record as added too, so of `added` only what the change made is taken.
- **An optional field added later reads as none on what was written before it**, so records written before `Task.assignee`, `Relation.position`, `Notification.updated` or `Principal.member` existed load unchanged. A kind that is renamed is another matter, since an enum reads a stored name it does not know as an error.
- Ankurah's `#[derive(Property)]` stores a custom type as its serde JSON encoding, so a unit enum would be stored as `"\"open\""` and predicates would have to match that. fwd-core instead implements `Property` for each enum by hand through a small macro that stores the strum `snake_case` name, so `status = 'in_progress'` works as written in this document.
- Relation endpoints, which may point at any entity, are plain `EntityId` fields: `EntityId` stores the same `Value::Ref` a `Ref<T>` does, and a `Ref` needs one component `T`.
- Enum-typed fields and those of text, `String` and `Option<String>`, that are to be last-writer-wins say so (`#[active_type(LWW)]`), as a bare `String` is a collaborative text; `bool`, `i64`, `Json`, `EntityId` and `Ref<T>` need no word of it.
- A reverse query binds a typed `EntityId` literal into the predicate (`to_id = ?`, `query::with_id`). A string in its place once missed live updates (Ankurah issue #259); 0.10.2 casts the string to the property's type, which no test of fwd's shows.
- Two shapes of predicate that the reactor did not serve in Ankurah 0.9.3 have not been tried since, and no live query of fwd's has either: one on `created >= 0` never notified, while `created > 0` did; and a boolean literal (`active = true`) did not match entities that arrived over the wire, so `active` is filtered in Rust.
