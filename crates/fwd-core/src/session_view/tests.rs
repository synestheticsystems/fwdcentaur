//! How what a session holds becomes the person's view: which list each record stands in, what its
//! row says and what can be done from it, how prominent each list is, the caps and the document's
//! other states.
//! Reading it from a node is tested in crates/fwd-core/tests/session_view/, and the command in
//! crates/fwd/tests/session_view/.

mod active_intentions;
mod document;
mod live_reads;
mod memories;
mod sections;

use super::text::{HOLD_REASON_LIMIT, TAG_LIMIT, TITLE_LIMIT};
use super::*;
use crate::model::{AgentRole, MessagePriority, PrincipalKind, TaskStatus};
use crate::subject::Issuer;
use crate::working_set::{Addressee, Asking, Party, Record, RecordKind, Section, SectionKind};
use anyhow::anyhow;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use uuid::Uuid;

const PAGE: &str = "http://127.0.0.1:4242/";

fn id(n: u8) -> EntityId {
    EntityId::from_bytes([n; 32])
}

fn project(n: u8) -> ProjectRecord {
    let name = ["alpha", "beta", "gamma"][usize::from(n)].to_string();
    ProjectRecord { record: id(100 + n), uuid: Uuid::from_bytes([n + 1; 16]), name }
}

/// The person `tester`, whose principal in alpha is `id(1)` and in beta `id(2)`, with none in
/// gamma.
fn person(answered: &[EntityId]) -> Person {
    Person {
        handle: Some("tester".into()),
        principals: BTreeMap::from([(project(0).record, id(1)), (project(1).record, id(2))]),
        shared: Vec::new(),
        said: None,
        answered: answered.iter().copied().collect(),
    }
}

fn ask(n: u8, asking: Asking, in_project: u8) -> Record {
    Record {
        id: id(n),
        kind: RecordKind::Ask(asking),
        title: format!("Question {n}?"),
        text: Some(format!("Question {n}? The whole of it.")),
        created: Some(1_794_600_000_000 + i64::from(n) * 1000),
        changed: None,
        edited_by: None,
        about: None,
        priority: Some(MessagePriority::Next),
        project: project(in_project),
        route: Some(Route::question(id(n))),
    }
}

/// The question [`ask`] makes to the person, of `priority`.
fn asked_you(n: u8, priority: MessagePriority) -> Record {
    Record { priority: Some(priority), ..ask(n, by(to(1)), 0) }
}

fn by(to: Addressee) -> Asking {
    Asking::By { to }
}

fn from(n: u8) -> Asking {
    Asking::Of { from: Party { id: id(n), handle: format!("handle-of-{n}") } }
}

fn to(n: u8) -> Addressee {
    Addressee::Principal(Party { id: id(n), handle: format!("handle-of-{n}") })
}

fn task(n: u8, status: TaskStatus, what: &str, in_project: u8) -> Record {
    Record {
        id: id(n),
        kind: RecordKind::Task { status: Some(status), hold_reason: None },
        title: format!("Task {n}"),
        text: Some(what.into()),
        created: Some(0),
        changed: None,
        edited_by: None,
        about: None,
        priority: None,
        project: project(in_project),
        route: Some(Route::task(id(n))),
    }
}

/// The task `id(n)`, on hold for `reason`, its what `what`.
fn on_hold(n: u8, reason: &str, what: &str) -> Record {
    let kind = RecordKind::Task { status: Some(TaskStatus::OnHold), hold_reason: Some(reason.into()) };
    Record { kind, ..task(n, TaskStatus::OnHold, what, 0) }
}

fn section(kind: SectionKind, records: Vec<Record>) -> Section {
    Section { kind, total: records.len(), records, listed_elsewhere: 0, unreadable: Vec::new() }
}

/// A holding of the principal `id(n)`, named `handle`, in alpha, bound to the session's agent
/// `agent`.
fn holding(n: u8, handle: &str, agent: &str, sections: Vec<Section>) -> Holding {
    Holding {
        project: project(0),
        principal: id(n),
        handle: handle.into(),
        kind: PrincipalKind::Agent,
        role: Some(AgentRole::Lead),
        subject: Some(format!("claude-code:s1/{agent}")),
        sections,
        hold_reasons_read_of: Vec::new(),
    }
}

/// `holding` as one of a principal of beta.
fn in_beta(holding: Holding) -> Holding {
    Holding { project: project(1), ..holding }
}

/// The one session under the key `s1`, asked for by that key alone, as a node that holds Claude
/// Code's subjects alone gives it.
fn session() -> NamedSession {
    let claude_code = Issuer::new("claude-code");
    NamedSession {
        key: session_key::Key { id: "s1".into(), origin: session_key::Origin::App },
        name: SessionName::parse("s1").expect("a session's name"),
        found: SessionFound::One(claude_code.session("s1")),
        listened: vec![SessionSubjects::OfKeyAlone { key: "s1".into(), issuers: BTreeSet::from([claude_code]) }],
    }
}

/// What the view is drawn from, with the names of the person's principals and of `id(20)` and
/// `id(30)` known.
fn held(holdings: Vec<Holding>, person: Person) -> Held {
    let names = HashMap::from([
        (id(1), "tester".to_string()),
        (id(2), "tester".to_string()),
        (id(20), "lead-sam".to_string()),
        (id(30), "impl-sam".to_string()),
    ]);
    Held {
        conversation_records: Some(LiveRead::AnySessionConversation),
        session: session(),
        records: HeldRecords {
            holdings,
            left_on_hold: Vec::new(),
            retired: BTreeSet::new(),
            last_replies: HashMap::new(),
            person,
        },
        projects: vec![project(0), project(1), project(2)],
        names,
        cited: Cited::default(),
        intentions: Vec::new(),
        unreadable_intentions: 0,
        assigned: Vec::new(),
        quoted: Vec::new(),
        memories: Vec::new(),
        unreadable_memories: 0,
        hours: BTreeSet::new(),
        hours_followed: None,
    }
}

/// The JSON of `document`, as the command prints it.
fn printed(document: &Document) -> Value {
    serde_json::to_value(document).expect("a document serializes")
}

/// The section `kind` of the printed document `json`, which has it.
fn list<'a>(json: &'a Value, kind: &str) -> &'a Value {
    let mut of_kind = json["sections"].as_array().expect("sections").iter().filter(|s| s["section"] == kind);
    let found = of_kind.next().unwrap_or_else(|| panic!("no section {kind}: {json}"));
    assert!(of_kind.next().is_none(), "more than one section {kind}: {json}");
    found
}

/// The kinds of the sections of `json`, in order, less the active intentions, which stand first in
/// every document.
fn kinds(json: &Value) -> Vec<&str> {
    let all: Vec<&str> =
        json["sections"].as_array().expect("sections").iter().filter_map(|s| s["section"].as_str()).collect();
    assert_eq!(all[0], "active_intentions", "{json}");
    all[1..].to_vec()
}

/// The titles of `records`, rows of the printed document.
fn titles(records: &Value) -> Vec<&str> {
    records.as_array().expect("rows").iter().filter_map(|r| r["title"].as_str()).collect()
}
