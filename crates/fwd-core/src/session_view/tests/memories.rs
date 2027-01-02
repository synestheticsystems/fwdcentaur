//! The section of the memories attached to the session: where it stands, whom each row says its
//! memory is attached to, what else a row says, and what is said of those that could not be read.

use super::memory::{AttachedMemory, SessionPrincipal};
use super::*;

/// What the section says of the order and the ages of its rows.
const ORDER_AND_AGES: &str = "Newest first. Each age is since the memory was attached or last touched.";

/// When [`memory`]'s memories were written down, in milliseconds since the epoch: some days before any is
/// touched.
const WRITTEN: i64 = 1_794_000_000_000;

/// The memory `id(n)` of alpha, written down by `lead-sam` ([`held`]), attached to `to`, last touched
/// `n` seconds after a fixed moment.
pub(super) fn memory(n: u8, to: &[SessionPrincipal]) -> AttachedMemory {
    AttachedMemory {
        id: id(n),
        title: format!("Memory {n}"),
        description: String::new(),
        why: format!("Reason {n}"),
        writer: id(20),
        written: WRITTEN,
        project: project(0),
        touched: Some(1_794_600_000_000 + i64::from(n) * 1000),
        to: to.to_vec(),
    }
}

/// The session's own thread, `lead-sam` ([`held`]), in the project `in_project`.
pub(super) fn own_thread(in_project: u8) -> SessionPrincipal {
    SessionPrincipal { id: id(20), project: project(in_project), own_thread: true }
}

/// A subagent's principal `id(n)`, in the project `in_project`; `id(30)` is `impl-sam` ([`held`]).
pub(super) fn subagent(n: u8, in_project: u8) -> SessionPrincipal {
    SessionPrincipal { id: id(n), project: project(in_project), own_thread: false }
}

/// The section of the memories in the document of a view that holds `memories`.
fn section_of(memories: Vec<AttachedMemory>) -> List {
    let view = Held { memories, ..held(Vec::new(), person(&[])) };
    view.document(PAGE).section(ListKind::Memories).expect("the section").clone()
}

/// The memories stand once, for the whole session, after every other section, under a heading that
/// is not collapsed: the own thread's and a subagent's in one list, in the order they were read,
/// though the ages beside them run otherwise, which a line under the heading says.
#[test]
fn the_memories_stand_last_once_for_the_whole_session() {
    let asked = vec![section(SectionKind::YouAsked, vec![ask(10, by(to(30)), 0), ask(11, by(to(1)), 0)])];
    let statuses = [TaskStatus::InProgress, TaskStatus::Open, TaskStatus::OnHold];
    let tasks = (40..).zip(statuses).map(|(n, status)| task(n, status, "", 0)).collect();
    let assigned = vec![section(SectionKind::Assigned, tasks)];
    let mut view =
        held(vec![holding(20, "lead-sam", "main", asked), holding(30, "impl-sam", "a1", assigned)], person(&[]));
    view.memories = vec![memory(51, &[own_thread(0)]), memory(53, &[subagent(30, 0)]), memory(52, &[own_thread(0)])];
    let json = printed(&view.document(PAGE));
    assert_eq!(kinds(&json), ["waits_on_you", "active_tasks", "backlog", "on_hold", "waits_on_others", "memories"]);
    let section = list(&json, "memories");
    assert_eq!(titles(&section["records"]), ["Memory 51", "Memory 53", "Memory 52"]);
    assert_eq!(
        json!([section["title"], section["prominence"], section["shown"], section["of"], section["lines"]]),
        json!(["Memories", "secondary", 3, 3, [ORDER_AND_AGES]])
    );
}

/// A memory attached to a subagent alone says so by its name, whether or not a row beside it does;
/// one attached to the session's own thread, alone or with a subagent, names no one.
#[test]
fn a_memory_attached_to_a_subagent_alone_names_it_and_one_attached_to_the_own_thread_too_names_no_one() {
    let both = [subagent(30, 0), own_thread(0)];
    let rows = section_of(vec![memory(50, &both[1..]), memory(51, &both[..1]), memory(52, &both)]);
    let agents: Vec<Value> = rows.records.iter().map(|row| json!(row.agent)).collect();
    assert_eq!(agents, [Value::Null, json!({"name": "impl-sam", "whose": "attached to impl-sam"}), Value::Null]);
}

/// A memory attached to several subagents says how many they are, and in words names each, in the
/// session's order; an agent with a principal in each of two projects is counted and named once, and
/// one fwd cannot find is named without its id. A long name is cut where it stands alone, and long names
/// in words are cut together.
#[test]
fn a_memory_attached_to_several_subagents_says_how_many_they_are_and_names_each() {
    let said = |name: &str, names: &str| Some((name.to_string(), format!("attached to {names}")));
    let names = [(31, "impl-tide".to_string()), (32, "impl-sam".into()), (33, "x".repeat(250)), (34, "y".repeat(250))];
    let named = |to: &[SessionPrincipal]| {
        let mut view = Held { memories: vec![memory(50, to)], ..held(Vec::new(), person(&[])) };
        view.names.extend(names.clone().map(|(n, name)| (id(n), name)));
        let agent = view.document(PAGE).section(ListKind::Memories)?.records[0].agent.clone();
        agent.map(|agent| (agent.name, agent.whose))
    };
    assert_eq!(named(&[subagent(31, 0), subagent(30, 0)]), said("2 agents", "impl-tide and impl-sam"));
    let and_in_beta = [subagent(30, 0), subagent(31, 0), subagent(32, 1)];
    assert_eq!(named(&and_in_beta), said("2 agents", "impl-sam and impl-tide"));
    assert_eq!(named(&and_in_beta[..1]), said("impl-sam", "impl-sam"));
    assert_eq!(named(&[subagent(30, 0), subagent(32, 1)]), said("impl-sam", "impl-sam"));
    assert_eq!(named(&[subagent(99, 0)]), said("someone fwd cannot find", "someone fwd cannot find"));
    let (x, y) = ("x".repeat(250), "y".repeat(LINE_LIMIT - "attached to ".len() - 250 - " and ".len() - 1));
    assert_eq!(named(&[subagent(33, 0)]), said(&format!("{}…", "x".repeat(TITLE_LIMIT - 1)), &x));
    assert_eq!(named(&[subagent(33, 0), subagent(34, 0)]), said("2 agents", &format!("{x} and {y}…")));
}

/// The longest title a memory may have stands on its row whole.
#[test]
fn the_longest_title_a_memory_may_have_stands_on_its_row_uncut() {
    let title = "é".repeat(crate::memories::TITLE_LIMIT);
    let row = &section_of(vec![AttachedMemory { title: title.clone(), ..memory(50, &[own_thread(0)]) }]).records[0];
    assert_eq!((&row.title, row.title_is_cut), (&title, false));
}

/// A memory's row says when it was last touched, last of its tags, and offers nothing to do and no
/// page to open.
#[test]
fn a_memorys_row_has_no_action_and_no_path() {
    let row = json!(section_of(vec![memory(50, &[own_thread(0)])]).records[0]);
    assert_eq!(json!([row["kind"], row["actions"], row["path"]]), json!(["memory", [], null]));
    assert_eq!(row["tags"], json!([{"text": "touched", "tone": null, "at": "2026-11-13T20:00:50Z"}]));
}

/// A memory's row opens into its description, then why it was written down, attributed to its writer and
/// the day, with what a text cites named and never shown by id; one with no description opens into why
/// alone, and says that it is that; and a long one is cut naming no page, since the page has none for a
/// memory.
#[test]
fn a_memory_opens_into_its_description_then_why_it_was_written_down() {
    let cites = |words: &str| format!("{words} [[{}]].", id(90).to_base64());
    let whole = AttachedMemory {
        description: cites("Seen while building"),
        why: cites("A write sent again made two records in"),
        writer: id(30),
        ..memory(50, &[own_thread(0)])
    };
    let long = AttachedMemory { why: "word ".repeat(1000), ..memory(52, &[own_thread(0)]) };
    let rows = section_of(vec![whole, memory(51, &[own_thread(0)]), long]).records;
    let opened: Vec<Value> = rows.iter().map(|row| json!([row.lines, row.attribution])).collect();
    let day = crate::decision_log::date(WRITTEN);
    let named = [
        "Seen while building something fwd cannot find.",
        "Why: A write sent again made two records in something fwd cannot find.",
    ];
    assert_eq!(opened[0], json!([named, {"by": "impl-sam", "at": day}]));
    assert_eq!(opened[1], json!([["Why: Reason 51"], {"by": "lead-sam", "at": day}]));
    assert!(rows[2].lines[0].ends_with(" characters.*"), "{:?}", rows[2].lines);
}

/// A memory's project is named by the rule a task's is: where the memories are attached to
/// principals of one project, a row whose memory is of another names it, and where they are
/// attached to principals of several, every row names its own.
#[test]
fn a_memorys_row_names_its_project_as_a_tasks_does() {
    let projects = |memories: Vec<AttachedMemory>| -> Vec<Value> {
        let named = |row: &Row| json!(row.tags.iter().filter(|t| t.at.is_none()).map(|t| &t.text).collect::<Vec<_>>());
        section_of(memories).records.iter().map(named).collect()
    };
    let of_beta = |n, to: &[SessionPrincipal]| AttachedMemory { project: project(1), ..memory(n, to) };
    let one = vec![memory(50, &[own_thread(0)]), of_beta(51, &[subagent(30, 0)])];
    assert_eq!(projects(one), [json!([]), json!(["in beta"])]);
    let several = vec![memory(50, &[own_thread(0)]), of_beta(51, &[subagent(30, 1)])];
    assert_eq!(projects(several), [json!(["in alpha"]), json!(["in beta"])]);
}

/// Memories that could not be read are said by count, also where none could, whose section says nothing
/// of an order, having no rows.
#[test]
fn memories_that_could_not_be_read_are_said_where_none_is_listed() {
    let mut view = Held { unreadable_memories: 2, ..held(Vec::new(), person(&[])) };
    let said = "fwd could not read 2 of the memories attached to this session.";
    let section = view.document(PAGE).section(ListKind::Memories).expect("the section").clone();
    assert_eq!((json!(section.lines), section.of), (json!([said]), 0));
    view.memories = vec![memory(50, &[own_thread(0)])];
    let section = view.document(PAGE).section(ListKind::Memories).expect("the section").clone();
    assert_eq!((json!(section.lines), section.of), (json!([ORDER_AND_AGES, said]), 1));
}

/// A session that no memory is attached to has no section for them.
#[test]
fn a_session_with_no_memory_attached_has_no_section_for_them() {
    let document = held(vec![holding(20, "lead-sam", "main", Vec::new())], person(&[])).document(PAGE);
    assert_eq!(document.section(ListKind::Memories), None);
}
