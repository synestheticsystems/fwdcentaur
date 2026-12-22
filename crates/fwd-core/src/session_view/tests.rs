//! How what a session holds becomes the person's view: which list each record stands in, what its
//! row says and what can be done from it, how prominent each list is, the caps and the document's
//! other states.
//! Reading it from a node is tested in crates/fwd-core/tests/session_view/, and the command in
//! crates/fwd/tests/session_view/.

use super::*;
use crate::model::AgentRole;
use crate::working_set::{Asking, RecordKind, Section};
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
        about: None,
        project: project(in_project),
        route: Some(Route::question(id(n))),
    }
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

fn task(n: u8, status: ShownStatus, what: &str, in_project: u8) -> Record {
    Record {
        id: id(n),
        kind: RecordKind::Task { status: Some(status), hold_reason: None },
        title: format!("Task {n}"),
        text: Some(what.into()),
        created: Some(0),
        changed: None,
        about: None,
        project: project(in_project),
        route: Some(Route::task(id(n))),
    }
}

/// The task `id(n)`, on hold for `reason`, its what `what`.
fn on_hold(n: u8, reason: &str, what: &str) -> Record {
    let kind = RecordKind::Task { status: Some(ShownStatus::OnHold), hold_reason: Some(reason.into()) };
    Record { kind, ..task(n, ShownStatus::OnHold, what, 0) }
}

fn section(kind: SectionKind, records: Vec<Record>) -> Section {
    Section { kind, total: records.len(), records, listed_elsewhere: 0, unreadable: Vec::new() }
}

/// A holding of the principal `id(n)`, named `handle`, in alpha, bound to the session's agent
/// `agent`, with `unread` unread notifications.
fn holding(n: u8, handle: &str, agent: &str, sections: Vec<Section>, unread: usize) -> Holding {
    let mut sections = sections;
    sections.push(Section { total: unread, ..section(SectionKind::Unread, Vec::new()) });
    Holding {
        project: project(0),
        principal: id(n),
        handle: handle.into(),
        kind: PrincipalKind::Agent,
        role: Some(AgentRole::Lead),
        subject: Some(format!("claude-code:s1/{agent}")),
        sections,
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
        session: "s1".into(),
        holdings,
        left_on_hold: Vec::new(),
        retired: BTreeSet::new(),
        person,
        projects: vec![project(0), project(1), project(2)],
        names,
        cited: Cited::default(),
        intentions: Vec::new(),
        unreadable_intentions: 0,
        assigned: Vec::new(),
        quoted: Vec::new(),
    }
}

/// The JSON of `document`, as the command prints it.
fn printed(document: &Document) -> Value {
    serde_json::to_value(document).expect("a document serializes")
}

/// A question the principal asked the person waits on them, by the person's principal in any
/// project or by their name, unless they answered it in its thread; one it asked anyone else, or no
/// one in particular, waits on others; its active tasks are the questions asked of it, then the
/// tasks it works on now, and a task it has yet to start is in its backlog, which is collapsed.
/// Each row carries its own text, its tags and its path, other parties named by their names, and no
/// attribution, which an intention's row alone carries; only what waits on the person can be
/// answered, as the person's principal in the question's project, by its id, in the person's words
/// on standard input.
#[test]
fn each_record_stands_in_the_list_of_whom_it_waits_on() {
    let asked = vec![
        ask(10, by(to(1)), 0),
        ask(11, by(Addressee::Name("@tester".into())), 0),
        ask(12, by(to(1)), 1),
        ask(13, by(to(30)), 0),
        ask(14, by(Addressee::NoOne), 0),
        ask(15, by(to(1)), 0),
    ];
    let holds = vec![
        section(SectionKind::AskedOfYou, vec![ask(16, from(1), 0)]),
        section(
            SectionKind::Assigned,
            vec![
                task(17, ShownStatus::InProgress, "Retry once the daemon answers.", 0),
                task(18, ShownStatus::Open, "", 1),
            ],
        ),
    ];
    let sections = [vec![section(SectionKind::YouAsked, asked)], holds].concat();
    let view = held(vec![holding(20, "lead-sam", "main", sections, 0)], person(&[id(15)]));
    let json = printed(&view.document(PAGE));
    let group = &json["principals"][0];
    let lists: Vec<(&str, Vec<&str>)> = group["sections"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| {
            let titles = s["records"].as_array().unwrap().iter().map(|r| r["title"].as_str().unwrap()).collect();
            (s["section"].as_str().unwrap(), titles)
        })
        .collect();
    assert_eq!(
        lists,
        [
            (
                "waits_on_you",
                vec!["Question 10? The whole of it.", "Question 11? The whole of it.", "Question 12? The whole of it."]
            ),
            ("active_tasks", vec!["Question 16? The whole of it.", "Task 17"]),
            ("backlog", vec!["Task 18"]),
            ("waits_on_others", vec!["Question 13? The whole of it.", "Question 14? The whole of it."]),
        ],
        "the question the person answered is in no list: {json}"
    );
    let waits = &group["sections"][0];
    assert_eq!(waits["records"][0]["kind"], "ask");
    assert_eq!(
        waits["records"][0]["tags"],
        json!([{"text": "asked", "tone": "attention", "at": "2026-11-13T20:00:10Z"}])
    );
    assert_eq!(waits["records"][0]["lines"], json!([]), "the title holds the whole text");
    assert_eq!(waits["records"][0]["path"], format!("?p={}#/questions/{}", project(0).uuid, id(10).to_base64()));
    assert_eq!(
        waits["records"][2]["tags"][1],
        json!({"text": "in beta", "tone": null, "at": null}),
        "a record of another project names it"
    );
    assert_eq!(
        waits["records"][2]["actions"],
        json!([{
            "label": "Answer",
            "args": ["--project", project(1).uuid.to_string(), "--as", id(2).to_base64(), "--format", "pane", "reply", id(12).to_base64(), "-"],
            "input": {"prompt": "Your answer", "multiline": true, "default": null},
            "act": "answer",
            "by": id(2).to_base64(),
        }]),
        "the answer runs in the question's project, as the person's principal there"
    );
    let active = &group["sections"][1]["records"];
    assert_eq!(active[0]["tags"][0]["text"], "from tester");
    assert_eq!(active[1]["tags"], json!([{"text": "in progress", "tone": null, "at": null}]));
    assert_eq!(active[1]["lines"], json!(["Retry once the daemon answers."]));
    let next_up = &group["sections"][2]["records"][0];
    assert_eq!(next_up["lines"], json!([]), "a task with no what has no line");
    assert_eq!((&next_up["tags"][0]["text"], &next_up["tags"][1]["text"]), (&json!("open"), &json!("in beta")));
    let others = &group["sections"][3];
    let tags: Vec<&Value> = others["records"].as_array().unwrap().iter().map(|r| &r["tags"][0]["text"]).collect();
    assert_eq!(tags, [&json!("to impl-sam"), &json!("to no one in particular")]);
    for list in group["sections"].as_array().unwrap() {
        let answerable = list["section"] == "waits_on_you";
        for row in list["records"].as_array().unwrap() {
            assert_eq!(row["actions"].as_array().unwrap().is_empty(), !answerable, "{row}");
            assert_eq!(row["attribution"], Value::Null, "{row}");
        }
    }
    let headed: Vec<(&Value, &Value)> =
        group["sections"].as_array().unwrap().iter().map(|s| (&s["title"], &s["prominence"])).collect();
    let (secondary, collapsed) = (json!("secondary"), json!("collapsed"));
    assert_eq!(
        headed,
        [
            (&json!("Waiting On You"), &secondary),
            (&json!("Active Tasks"), &secondary),
            (&json!("Backlog"), &collapsed),
            (&json!("Waiting On Others"), &secondary)
        ]
    );
}

/// A task assigned to the principal stands in one of three sections by the status it is shown
/// with, as `fwd prime` lists it: among its active tasks while in progress or in review; in its
/// backlog while open or proposed; and on hold. Each is tagged by its status, but one on hold,
/// whose heading says so: its row carries the first words of the reason of its hold, as many as
/// that field takes, which are none of its tags, and its first line gives the reason whole, before
/// its own text. It is tagged as any task is, less the word of its status: by its project's name,
/// where that is not its agent's, and then by when it was last touched. A hold an earlier build
/// stored with a blank reason gives its row no reason and no such line, and its task is tagged the
/// same. The backlog and the tasks on hold are collapsed, each saying how many it holds, and a
/// section with no task is not in the document.
#[test]
fn a_task_stands_among_the_active_tasks_in_the_backlog_or_on_hold_by_its_shown_status() {
    let long = format!("waits for the merge of pull request 12, {}", "which waits for its review ".repeat(4));
    // `held` as a task of beta, which is not its agent's project, that last changed at 20:01.
    let in_beta = |held: Record| Record { project: project(1), changed: Some(1_794_600_060_000), ..held };
    let assigned = vec![
        task(40, ShownStatus::InProgress, "", 0),
        task(41, ShownStatus::Open, "", 0),
        task(42, ShownStatus::InReview, "", 0),
        task(43, ShownStatus::Proposed, "", 0),
        on_hold(44, "waits for the merge of pull request 12", "Retry once the daemon answers."),
        on_hold(45, &long, ""),
        on_hold(46, " ", ""),
        in_beta(on_hold(48, "waits for its review", "")),
        in_beta(on_hold(49, " ", "")),
    ];
    let lead = holding(20, "lead-sam", "main", vec![section(SectionKind::Assigned, assigned)], 0);
    let parked = vec![section(SectionKind::Assigned, vec![on_hold(47, "parked", "")])];
    let json = printed(&held(vec![lead, holding(21, "impl-sam", "a1", parked, 0)], person(&[])).document(PAGE));
    let sections = |g: usize| -> Vec<(&Value, &Value, &Value, &Value)> {
        let sections = json["principals"][g]["sections"].as_array().unwrap().iter();
        sections.map(|s| (&s["section"], &s["title"], &s["prominence"], &s["of"])).collect()
    };
    let (secondary, collapsed) = (json!("secondary"), json!("collapsed"));
    assert_eq!(
        sections(0),
        [
            (&json!("active_tasks"), &json!("Active Tasks"), &secondary, &json!(2)),
            (&json!("backlog"), &json!("Backlog"), &collapsed, &json!(2)),
            (&json!("on_hold"), &json!("On Hold"), &collapsed, &json!(5)),
        ]
    );
    assert_eq!(sections(1), [(&json!("on_hold"), &json!("On Hold"), &collapsed, &json!(1))], "no task, no section");
    let rows = |section: usize| -> Vec<(&Value, &Value)> {
        let rows = json["principals"][0]["sections"][section]["records"].as_array().unwrap().iter();
        rows.map(|r| (&r["title"], &r["tags"][0]["text"])).collect()
    };
    assert_eq!(rows(0), [(&json!("Task 40"), &json!("in progress")), (&json!("Task 42"), &json!("in review"))]);
    assert_eq!(rows(1), [(&json!("Task 41"), &json!("open")), (&json!("Task 43"), &json!("proposed"))]);
    let parked = &json["principals"][0]["sections"][2]["records"];
    assert_eq!(
        (&parked[0]["hold_reason"], &parked[0]["tags"]),
        (&json!("waits for the merge of pull request 12"), &json!([])),
        "the reason is the row's own field, and none of its tags"
    );
    assert_eq!(
        parked[0]["lines"],
        json!(["On hold: waits for the merge of pull request 12", "Retry once the daemon answers."])
    );
    let cut = parked[1]["hold_reason"].as_str().unwrap();
    assert!(cut.chars().count() <= HOLD_REASON_LIMIT && long.chars().count() > HOLD_REASON_LIMIT, "{cut}");
    assert!(cut.starts_with("waits for the merge of pull request 12, which waits") && cut.ends_with('…'), "{cut}");
    assert_eq!(parked[1]["lines"], json!([format!("On hold: {}", long.trim())]), "the whole reason");
    assert_eq!(
        (&parked[2]["hold_reason"], &parked[2]["tags"], &parked[2]["lines"]),
        (&Value::Null, &json!([]), &json!([])),
        "a blank reason says nothing"
    );
    let project_then_age = json!([
        {"text": "in beta", "tone": null, "at": null},
        {"text": TOUCHED, "tone": null, "at": "2026-11-13T20:01:00Z"},
    ]);
    assert_eq!(
        (&parked[3]["hold_reason"], &parked[3]["tags"]),
        (&json!("waits for its review"), &project_then_age),
        "tagged as any task is, less its status"
    );
    assert_eq!(
        (&parked[4]["hold_reason"], &parked[4]["tags"]),
        (&Value::Null, &project_then_age),
        "a blank reason is no reason, and its task is tagged the same"
    );
}

/// The session's active intentions stand at the document's root, before its principals, above
/// everything else; with none assigned the section is there all the same, saying so, and what could
/// not be read is said by count.
#[test]
fn the_sessions_active_intentions_stand_first_and_say_so_when_there_are_none() {
    let mut view = held(vec![holding(20, "lead-sam", "main", Vec::new(), 0)], person(&[]));
    let none = printed(&view.document(PAGE));
    assert_eq!(
        none["sections"],
        json!([{
            "section": "active_intentions", "prominence": "primary", "title": "Active Intentions",
            "lines": ["No active intentions recorded for this session yet."], "shown": 0, "of": 0, "more": null,
            "records": [],
        }])
    );
    view.unreadable_intentions = 1;
    let unread = printed(&view.document(PAGE));
    assert_eq!(
        unread["sections"][0]["lines"],
        json!(["fwd could not read 1 of the intentions assigned to this session."])
    );
}

/// What the person can do with an intention, acting as their principal in its project, wherever
/// the row stands. In their own words and open: respond, retitle, withdraw, giving "not my
/// intention" as why when they type nothing, and take it off the session's principals that hold
/// it. In another's words, or no one's, a line says whose and why it cannot be retitled or
/// withdrawn, and the rest stays; once it ended, nothing says so and it is still answered and taken
/// off. Where they have no principal of their own, nothing, and a line says why; a reader who names
/// no person is told nothing on the row.
#[test]
fn an_intention_offers_what_its_rules_let_the_person_do_and_says_why_not_the_rest() {
    let me = person(&[]);
    let (it, holding) = (id(40), [id(20), id(21)]);
    let labels = |actions: &[Action]| actions.iter().map(|a| a.label.clone()).collect::<Vec<_>>();
    let all = ["Respond", "Edit title", "This is not my intention", "Not for this session"];
    let without_changes = ["Respond", "Not for this session"];

    let (own, line) = intention::intention_actions(&me, it, &project(1), true, Some((id(2), "tester")), &holding);
    assert_eq!((labels(&own), line), (all.map(String::from).to_vec(), None));
    let args = |a: &Action| a.args.iter().map(String::as_str).collect::<Vec<_>>().join(" ");
    let (beta, mine) = (project(1).uuid.to_string(), id(2).to_base64());
    let start = format!("--project {beta} --as {mine} --format pane intention");
    let it64 = it.to_base64();
    assert_eq!(args(&own[0]), format!("{start} respond {it64} -"));
    assert_eq!(args(&own[1]), format!("{start} reword {it64} --title -"));
    assert_eq!(args(&own[2]), format!("{start} withdraw {it64} --reason -"));
    let (twenty, twenty_one) = (id(20).to_base64(), id(21).to_base64());
    assert_eq!(args(&own[3]), format!("{start} unassign {it64} --to {twenty} --to {twenty_one} --note -"));
    let acts: Vec<&Act> = own.iter().map(|a| &a.act).collect();
    let off = Act::Unassign { from: holding.to_vec() };
    assert_eq!(acts, [&Act::Respond, &Act::Retitle, &Act::Withdraw, &off]);
    assert!(own.iter().all(|a| a.by == id(2)), "as the person's principal in beta, where it is placed");
    let inputs: Vec<(&str, bool, Option<&str>)> = own
        .iter()
        .map(|a| a.input.as_ref().map(|i| (i.prompt.as_str(), i.multiline, i.default.as_deref())).unwrap())
        .collect();
    assert_eq!(
        inputs,
        [
            ("Your response", true, None),
            ("Title", false, None),
            ("Why it is not your intention (optional)", true, Some("not my intention")),
            ("Why it is not for this session (optional)", true, None)
        ],
        "each prompt labels the box the person types in"
    );

    let (theirs, line) = intention::intention_actions(&me, it, &project(1), true, Some((id(30), "Ines")), &holding);
    assert_eq!(labels(&theirs), without_changes.map(String::from));
    assert_eq!(line.as_deref(), Some("In the words of Ines, who alone can retitle or withdraw it."));
    let (no_ones, line) = intention::intention_actions(&me, it, &project(1), true, None, &holding);
    assert_eq!(labels(&no_ones), without_changes.map(String::from));
    assert_eq!(line.as_deref(), Some("No quotation says whose words it is in, so no one can retitle or withdraw it."));
    for speaker in [Some((id(2), "tester")), Some((id(30), "Ines")), None] {
        let (ended, line) = intention::intention_actions(&me, it, &project(1), false, speaker, &holding);
        assert_eq!((labels(&ended), line), (without_changes.map(String::from).to_vec(), None));
    }

    let (elsewhere, line) = intention::intention_actions(&me, it, &project(2), true, Some((id(2), "tester")), &holding);
    assert!(elsewhere.is_empty());
    assert_eq!(
        line.as_deref(),
        Some("You have no principal in gamma, where this intention is, so nothing can be done with it here.")
    );
    let no_person = Person { handle: None, said: Some("an agent".into()), ..person(&[]) };
    let no_person = Person { principals: BTreeMap::new(), ..no_person };
    assert_eq!(intention::intention_actions(&no_person, it, &project(1), true, None, &holding), (Vec::new(), None));
}

/// A question asked of the person, now in a project where they have no principal of their own,
/// still waits on them but has no Answer, a line saying why; one where their name is shared says
/// that instead, and the document says the name is shared there; one that asks their name where
/// they have no principal asks someone else.
#[test]
fn a_question_where_the_person_has_no_principal_of_their_own_has_no_answer_and_says_why() {
    let by_name = ask(12, by(Addressee::Name("tester".into())), 2);
    let sections = vec![section(SectionKind::YouAsked, vec![ask(10, by(to(1)), 2), ask(11, by(to(1)), 1), by_name])];
    let mut shared = person(&[]);
    shared.principals.remove(&project(1).record);
    shared.shared.push(project(1));
    let json = printed(&held(vec![holding(20, "lead-sam", "main", sections, 0)], shared).document(PAGE));
    let rows = &json["principals"][0]["sections"][0]["records"];
    assert_eq!(rows[0]["actions"], json!([]));
    assert_eq!(
        rows[0]["lines"],
        json!(["You have no principal in gamma, where this question now is, so it cannot be answered here."])
    );
    assert_eq!(rows[1]["actions"], json!([]));
    assert_eq!(
        rows[1]["lines"],
        json!([
            "More than one person shares your name in beta, where this question now is, so it cannot be answered here."
        ])
    );
    assert_eq!(
        json["lines"],
        json!(["More than one person is named tester in beta: what they are asked there is not counted as waiting on you, and none of it can be answered here."])
    );
    // By their name, in a project where the name is no principal of theirs, it asks someone else.
    assert_eq!(json["principals"][0]["sections"][1]["records"][0]["tags"][0]["text"], "to tester");
}

/// The session's own thread comes first, and each group says whether it is the own thread's; a
/// subagent's group says what it is doing, the first task it has in progress, which neither an open
/// task nor one on hold is, and how many active tasks it has, those in progress or in review, none
/// among them; each group names the principal, its role and its project, and how many unread
/// notifications it has; a list with nothing in it is not in the document.
#[test]
fn the_own_threads_group_comes_first_and_a_subagents_says_what_it_is_doing() {
    let doing = section(
        SectionKind::Assigned,
        vec![
            task(16, ShownStatus::OnHold, "", 0),
            task(17, ShownStatus::Open, "", 0),
            task(18, ShownStatus::InProgress, "", 0),
            task(19, ShownStatus::InProgress, "", 0),
        ],
    );
    let quiet = holding(21, "impl-quiet", "a1", vec![doing], 3);
    let reviewed = section(SectionKind::Assigned, vec![task(24, ShownStatus::InReview, "", 0)]);
    let asking = section(SectionKind::YouAsked, vec![ask(10, by(to(1)), 0)]);
    let asking = holding(22, "impl-asking", "a2", vec![asking, reviewed], 0);
    let idle = holding(25, "impl-idle", "a3", Vec::new(), 0);
    let main = holding(
        20,
        "lead-sam",
        "main",
        vec![section(SectionKind::Assigned, vec![task(23, ShownStatus::InProgress, "", 0)])],
        0,
    );
    let json = printed(&held(vec![main, quiet, asking, idle], person(&[])).document(PAGE));
    let groups: Vec<(&Value, &Value, usize)> = json["principals"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| (&g["title"], &g["own_thread"], g["sections"].as_array().unwrap().len()))
        .collect();
    let (own, subagent) = (json!(true), json!(false));
    assert_eq!(
        groups,
        [
            (&json!("lead-sam"), &own, 1),
            (&json!("impl-quiet"), &subagent, 3),
            (&json!("impl-asking"), &subagent, 2),
            (&json!("impl-idle"), &subagent, 0),
        ]
    );
    assert_eq!(
        json["principals"][1]["tags"],
        json!([
            {"text": "lead", "tone": null, "at": null},
            {"text": "alpha", "tone": null, "at": null},
            {"text": "Task 18", "tone": null, "at": null},
            {"text": "2 active tasks", "tone": null, "at": null},
            {"text": "3 unread", "tone": null, "at": null},
        ])
    );
    let said = |g: usize| -> Vec<&str> {
        json["principals"][g]["tags"].as_array().unwrap().iter().skip(2).map(|t| t["text"].as_str().unwrap()).collect()
    };
    assert_eq!(said(2), ["1 active task"], "one in review is active, and is not what it is doing");
    assert_eq!(said(3), ["no active tasks"]);
    assert_eq!(json["principals"][0]["tags"].as_array().map(Vec::len), Some(2), "the own thread says no task");
    assert_eq!(json["principals"][1]["id"], id(21).to_base64());
    assert_eq!(json["page"], PAGE);
    assert_eq!(json["lines"], json!([]));
}

/// What a retired principal left on hold stands in a group of its own after the groups of the
/// active principals, drawn as any group is: its name, what it is and its project, and under On
/// Hold the tasks, each with the reason of its hold.
#[test]
fn what_a_retired_principal_left_on_hold_stands_in_a_group_of_its_own_after_the_others() {
    let waits = "waits for the merge of pull request 12";
    let left = vec![section(SectionKind::Assigned, vec![on_hold(50, waits, "")])];
    let retired = Holding { sections: left, ..holding(22, "impl-done", "a2", Vec::new(), 0) };
    let working = vec![section(SectionKind::Assigned, vec![task(17, ShownStatus::InProgress, "", 0)])];
    let active = vec![holding(20, "lead-sam", "main", working, 0), holding(21, "impl-sam", "a1", Vec::new(), 0)];
    let mut view = held(active, person(&[]));
    view.left_on_hold = vec![retired];
    let json = printed(&view.document(PAGE));
    let titles: Vec<&Value> = json["principals"].as_array().unwrap().iter().map(|g| &g["title"]).collect();
    assert_eq!(titles, [&json!("lead-sam"), &json!("impl-sam"), &json!("impl-done")]);
    let group = &json["principals"][2];
    assert_eq!(group["own_thread"], false);
    let tags: Vec<&Value> = group["tags"].as_array().unwrap().iter().map(|tag| &tag["text"]).collect();
    assert_eq!(tags, [&json!("lead"), &json!("alpha"), &json!("no active tasks")]);
    let sections: Vec<&Value> = group["sections"].as_array().unwrap().iter().map(|s| &s["section"]).collect();
    assert_eq!(sections, [&json!("on_hold")]);
    let row = &group["sections"][0]["records"][0];
    assert_eq!((&row["title"], &row["hold_reason"]), (&json!("Task 50"), &json!(waits)));
    assert_eq!(row["lines"], json!([format!("On hold: {waits}")]));
}

/// A session with no active principal says which of two it is. One whose principals have all
/// retired has had agents: it says that they have retired and nothing of how an agent names
/// itself, and keeps the group of what one of them left on hold, where one did. One no principal
/// was ever bound to is the one that is told how its agent names itself.
#[test]
fn a_session_whose_principals_have_all_retired_says_so_and_is_not_told_how_an_agent_names_itself() {
    let mut view = held(Vec::new(), person(&[]));
    view.retired = BTreeSet::from([id(20), id(22)]);
    let left = vec![section(SectionKind::Assigned, vec![on_hold(50, "waits for the merge of pull request 12", "")])];
    view.left_on_hold = vec![Holding { sections: left, ..holding(22, "impl-done", "a2", Vec::new(), 0) }];
    let all_retired = view.document(PAGE);
    assert_eq!(all_retired.lines, ["Every fwd principal bound to this session has retired."]);
    assert_eq!(all_retired.principals.iter().map(|g| g.title.as_str()).collect::<Vec<_>>(), ["impl-done"]);
    view.left_on_hold.clear();
    let nothing_left = view.document(PAGE);
    assert_eq!((&nothing_left.lines, nothing_left.principals.len()), (&all_retired.lines, 0));

    view.retired.clear();
    let never_bound = view.document(PAGE);
    let told = "Its agent names itself with `fwd principal add <name> --role <role>`.";
    assert!(matches!(&never_bound.lines[..], [line] if line.ends_with(told)), "{:?}", never_bound.lines);
}

/// The document gives the address of the session's companion view, the page's own route for the
/// session after the page's address, which the page reads back as that session's.
#[test]
fn the_document_gives_the_address_of_the_sessions_companion_view() {
    let json = printed(&held(Vec::new(), person(&[])).document(PAGE));
    assert_eq!(json["companion"], format!("{PAGE}#/sessions/s1"));
    let route = json["companion"].as_str().and_then(|address| address.strip_prefix(PAGE)).expect("after the page");
    assert_eq!(Route::parse(route), Route::Session("s1".into()));
}

/// A session no principal is bound to says so in one line; with the daemon out of reach, the last
/// principals stay, with no page and a line saying so; before anything was read, the section of the
/// active intentions stands all the same, saying fwd cannot read them, not that none is assigned; a
/// read that failed says why in plain words with no id, and keeps them too; what keeps the reader
/// from answering is said on the document.
#[test]
fn the_documents_other_states_say_what_they_are_and_keep_the_last_principals() {
    let unbound = held(Vec::new(), person(&[])).document(PAGE);
    assert_eq!(
        unbound.lines,
        ["No fwd principal is bound to this session yet. Its agent names itself with `fwd principal add <name> --role <role>`."]
    );
    assert!(unbound.principals.is_empty());

    let shown = held(vec![holding(20, "lead-sam", "main", Vec::new(), 1)], person(&[])).document(PAGE);
    let lost = shown.out_of_reach();
    assert_eq!((lost.page.as_deref(), &lost.principals), (None, &shown.principals));
    assert_eq!(lost.companion, None, "no page to open while the daemon is out of reach");
    assert_eq!(
        lost.lines,
        ["fwd's daemon is out of reach; this is what it last said, and it will show again when the daemon answers."]
    );
    let never = Document::never_read();
    assert_eq!((&never.lines, never.principals.is_empty()), (&lost.lines, true));
    assert_eq!(
        printed(&never)["sections"],
        json!([{
            "section": "active_intentions", "prominence": "primary", "title": "Active Intentions",
            "lines": ["fwd cannot read the intentions assigned to this session right now."], "shown": 0, "of": 0,
            "more": null, "records": [],
        }])
    );

    let error = anyhow::Error::new(PropertyError::Missing).context(format!("reading {}", id(9).to_base64()));
    let failed = shown.unreadable(&error);
    assert_eq!((failed.page.as_deref(), &failed.principals), (Some(PAGE), &shown.principals));
    assert_eq!(failed.companion, shown.companion);
    assert_eq!(
        failed.lines,
        ["fwd could not read what this session holds: a field of a record it reads could not be read. This is what it last read; it tries again."]
    );
    let other = shown.unreadable(&anyhow!("no such table {}", id(9).to_base64()));
    assert_eq!(
        other.lines,
        ["fwd could not read what this session holds: the daemon did not give what it asked for. This is what it last read; it tries again."]
    );

    let mut nobody = person(&[]);
    nobody.handle = None;
    nobody.principals.clear();
    nobody.said = Some(
        "`--as` names an agent, and the view is a person's, so nothing here waits on you and nothing can be answered."
            .into(),
    );
    let sections = vec![section(SectionKind::YouAsked, vec![ask(10, by(to(1)), 0)])];
    let json = printed(&held(vec![holding(20, "lead-sam", "main", sections, 0)], nobody).document(PAGE));
    assert_eq!(
        json["lines"],
        json!(["`--as` names an agent, and the view is a person's, so nothing here waits on you and nothing can be answered."])
    );
    assert_eq!(json["principals"][0]["sections"][0]["section"], "waits_on_others");
}

/// The document has the contract's keys and no others, at every level, and no string holds a
/// control or direction character but a line's own newlines, whatever the records' text and names
/// hold; a principal the view cannot find is named without its id; a text that could not be read
/// says so.
#[test]
fn the_document_has_the_contracts_keys_and_no_control_characters() {
    let mut tricky = ask(10, by(to(1)), 0);
    tricky.text = Some("First\r\nsecond\tline\u{0} and more words than a title\u{202E}".into());
    tricky.about = Some(id(98));
    let mut unread = task(17, ShownStatus::Open, "", 0);
    unread.text = None;
    let sections = vec![
        section(SectionKind::YouAsked, vec![tricky]),
        section(SectionKind::AskedOfYou, vec![ask(11, from(99), 0)]),
        section(SectionKind::Assigned, vec![unread]),
    ];
    let json = printed(&held(vec![holding(20, "lead\u{7}-sam", "main", sections, 0)], person(&[])).document(PAGE));
    let keys = |v: &Value| -> Vec<String> {
        let mut keys: Vec<String> = v.as_object().expect("an object").keys().cloned().collect();
        keys.sort();
        keys
    };
    let expect = |names: &[&str]| -> Vec<String> {
        let mut names: Vec<String> = names.iter().map(|n| n.to_string()).collect();
        names.sort();
        names
    };
    assert_eq!(keys(&json), expect(&["title", "page", "companion", "lines", "sections", "principals"]));
    let list_keys = expect(&["section", "prominence", "title", "lines", "shown", "of", "more", "records"]);
    assert_eq!(keys(&json["sections"][0]), list_keys);
    let group = &json["principals"][0];
    assert_eq!(keys(group), expect(&["id", "title", "own_thread", "tags", "lines", "sections"]));
    let list = &group["sections"][0];
    assert_eq!(keys(list), list_keys);
    let row = &list["records"][0];
    assert_eq!(
        keys(row),
        expect(&[
            "id",
            "kind",
            "title",
            "title_is_cut",
            "about",
            "hold_reason",
            "tags",
            "lines",
            "attribution",
            "path",
            "actions"
        ])
    );
    assert_eq!(keys(&row["about"]), expect(&["title", "tone", "path"]));
    assert_eq!(keys(&row["tags"][0]), expect(&["text", "tone", "at"]));
    assert_eq!(keys(&row["actions"][0]), expect(&["label", "args", "input", "act", "by"]));
    assert_eq!(keys(&row["actions"][0]["input"]), expect(&["prompt", "multiline", "default"]));

    fn strings<'a>(v: &'a Value, key: &str, out: &mut Vec<(String, &'a str)>) {
        match v {
            Value::String(s) => out.push((key.to_string(), s)),
            Value::Array(items) => items.iter().for_each(|i| strings(i, key, out)),
            Value::Object(map) => map.iter().for_each(|(k, i)| strings(i, k, out)),
            _ => {}
        }
    }
    let mut all = Vec::new();
    strings(&json, "", &mut all);
    for (key, s) in all {
        let allowed = |c: char| key == "lines" && c == '\n';
        assert!(!s.chars().any(|c| (c.is_control() || c == '\u{202E}') && !allowed(c)), "{key}: {s:?}");
    }
    assert_eq!(row["lines"], json!(["second    line and more words than a title"]));
    assert_eq!((&row["title"], &group["title"]), (&json!("First"), &json!("lead-sam")));
    assert_eq!(group["sections"][1]["records"][0]["tags"][0]["text"], "from someone fwd cannot find");
    assert_eq!(group["sections"][2]["records"][0]["lines"], json!(["Its text could not be read."]));
}

/// Titles, tags and lines are capped, so that a principal with an enormous name and a task with an
/// enormous title still give a document within the budget.
#[test]
fn every_string_is_capped_and_the_whole_document_stays_within_the_budget() {
    let enormous = "x".repeat(100_001);
    let mut long = task(17, ShownStatus::InProgress, "", 0);
    long.title = "word ".repeat(1000);
    let subagent = holding(21, &enormous, "a1", vec![section(SectionKind::Assigned, vec![long])], 0);
    let document = held(vec![subagent], person(&[])).document(PAGE);
    assert!(serde_json::to_string(&document).unwrap().len() <= fit::BUDGET);
    let group = &document.principals[0];
    assert_eq!(group.title.chars().count(), TITLE_LIMIT);
    assert!(group.tags.iter().all(|tag| tag.text.chars().count() <= TAG_LIMIT));
    assert!(group.sections[0].records[0].title.chars().count() <= TITLE_LIMIT);
}

/// What the view listens to: the projects, the records of the conversation the view was asked for
/// by, which say the session it belongs to, every project's principals of the session, each
/// principal's working set, the thread of each question that asks the person, answered or not, the
/// intentions assigned to the principal of the session's own thread, each of those intentions, one
/// that could not be read included, with the relations that join its quotations to it, and each
/// record they join. Asked for by a session's key that a live record names, it listens to no
/// conversation's records. The task a question is about is listened to where fwd holds it, which
/// is read from a node, in crates/fwd-core/tests/session_view/; one fwd cannot find gives
/// nothing to listen to. The tasks of the session's retired principals are listened to as one
/// read, those of a principal that left nothing on hold among them, and a retired principal's
/// working set is not.
#[test]
fn the_live_reads_cover_what_the_document_is_made_from() {
    let mut about_a_task = ask(11, by(to(30)), 0);
    about_a_task.about = Some(id(98));
    let asked = vec![ask(10, by(to(1)), 0), about_a_task];
    let sections = vec![section(SectionKind::YouAsked, asked), section(SectionKind::Assigned, Vec::new())];
    let mut view = held(vec![holding(20, "lead-sam", "main", sections, 0)], person(&[id(10)]));
    view.assigned = vec![id(50), id(51)];
    view.quoted = vec![id(60)];
    let left = vec![section(SectionKind::Assigned, vec![on_hold(40, "waits for the merge", "")])];
    view.left_on_hold = vec![Holding { sections: left, ..holding(70, "impl-done", "a2", Vec::new(), 0) }];
    view.retired = BTreeSet::from([id(70), id(71)]);
    let session = |n| LiveRead::SessionPrincipals { project: project(n), session: "s1".into() };
    let expected = BTreeSet::from([
        LiveRead::Projects,
        LiveRead::AnySessionConversation,
        session(0),
        session(1),
        session(2),
        LiveRead::QuestionsTo(id(20)),
        LiveRead::QuestionsBy(id(20)),
        LiveRead::QuestionsByName { project: project(0), handle: "lead-sam".into(), of_no_one: false },
        LiveRead::TasksAssignedTo(id(20)),
        LiveRead::TasksAssignedToAny(BTreeSet::from([id(70), id(71)])),
        LiveRead::Unread { project: project(0), principal: id(20) },
        LiveRead::AnswersTo(id(10)),
        LiveRead::IntentionsAssignedTo(id(20)),
        LiveRead::AssignedIntention(id(50)),
        LiveRead::AssignedIntention(id(51)),
        LiveRead::QuotationsOf(id(50)),
        LiveRead::QuotationsOf(id(51)),
        LiveRead::Quotation(id(60)),
    ]);
    assert_eq!(view.live_reads(), expected);
    view.conversation_records = None;
    let of_a_conversation =
        |read: &LiveRead| matches!(read, LiveRead::SessionOfConversation(_) | LiveRead::AnySessionConversation);
    assert!(!view.live_reads().iter().any(of_a_conversation));
}

/// A row's lines never repeat its title: a short question, whose title is its whole text, opens
/// into its actions alone, even when its text holds spaces the title joins; a question whose title
/// is a cut of its text keeps the whole text as its line.
#[test]
fn a_title_that_holds_the_whole_text_is_not_said_again_beneath_it() {
    let mut short = ask(10, by(to(1)), 0);
    short.text = Some("May I cap the backoff \t at two seconds?\n".into());
    let mut long = ask(11, by(to(1)), 0);
    long.text = Some("Should the primer name the page? It costs every session about forty characters.".into());
    let sections = vec![section(SectionKind::YouAsked, vec![short, long])];
    let json = printed(&held(vec![holding(20, "lead-sam", "main", sections, 0)], person(&[])).document(PAGE));
    let rows = &json["principals"][0]["sections"][0]["records"];
    assert_eq!(rows[0]["title"], "May I cap the backoff at two seconds?");
    assert_eq!(rows[0]["lines"], json!([]));
    assert_eq!(rows[0]["actions"][0]["label"], "Answer");
    assert_eq!(rows[1]["title"], "Should the primer name the page? It costs…");
    assert_eq!(
        rows[1]["lines"],
        json!(["Should the primer name the page? It costs every session about forty characters."])
    );
}

/// A question whose text goes on after its first line is titled by that line, whole, however many
/// words it has, and its line is the rest of its text, so that it reads as a title over a
/// description; its title is no cut. A question of one line is titled by its first words, as is
/// one whose first line is longer than a title takes, and one whose text opens with a block of
/// code: each keeps its whole text as its line.
#[test]
fn a_question_that_goes_on_after_its_first_line_is_titled_by_that_line_whole() {
    let question = |n: u8, text: &str| {
        let mut question = ask(n, by(to(1)), 0);
        question.text = Some(text.into());
        question
    };
    let first = "Should the primer name the page in every project the session works in?";
    let rest = "It costs every session about forty characters.\n\nI would name it.";
    let long_line = "word ".repeat(TITLE_LIMIT);
    let code_first = "```\nfwd prime --format hook\n```\nIs that the command the hook runs at the start?";
    let questions = vec![
        question(10, &format!("{first}\n\n{rest}\n")),
        question(11, "Should the primer name the page in every project the session works in, or in one?"),
        question(12, &format!("{long_line}\nAnd a second line.")),
        question(13, code_first),
    ];
    let sections = vec![section(SectionKind::YouAsked, questions)];
    let json = printed(&held(vec![holding(20, "lead-sam", "main", sections, 0)], person(&[])).document(PAGE));
    let rows = &json["principals"][0]["sections"][0]["records"];
    assert_eq!(
        (&rows[0]["title"], &rows[0]["lines"], &rows[0]["title_is_cut"]),
        (&json!(first), &json!([rest]), &json!(false))
    );
    for (row, title) in [
        (&rows[1], "Should the primer name the page in every…"),
        (&rows[2], "word word word word word word word word…"),
        (&rows[3], "``` fwd prime --format hook ``` Is that…"),
    ] {
        assert_eq!((&row["title"], &row["title_is_cut"]), (&json!(title), &json!(true)), "{row}");
        assert_eq!(row["lines"].as_array().map(Vec::len), Some(1), "its whole text: {row}");
    }
    assert_eq!(rows[3]["lines"], json!([code_first]));
}

/// A question's title cut from its text, which its first line holds whole, says it is a cut; no
/// other title does: not a short question's, which holds its whole text, though a line saying why it
/// cannot be answered follows it; not one whose text could not be read; and not a task's, though
/// its what starts with it.
#[test]
fn only_a_title_cut_from_the_text_its_first_line_holds_says_it_is_cut() {
    let mut long = ask(10, by(to(1)), 0);
    long.text = Some("Should the primer name the page? It costs every session about forty characters.".into());
    let mut short = ask(11, by(to(1)), 2);
    short.text = Some("May I cap the backoff?".into());
    let mut unread = ask(12, by(to(1)), 0);
    unread.text = None;
    let mut retry = task(17, ShownStatus::Open, "Retry on disconnect once the daemon answers, at most twice.", 0);
    retry.title = "Retry on disconnect".into();
    let sections =
        vec![section(SectionKind::YouAsked, vec![long, short, unread]), section(SectionKind::Assigned, vec![retry])];
    let json = printed(&held(vec![holding(20, "lead-sam", "main", sections, 0)], person(&[])).document(PAGE));
    let rows: Vec<(&str, &str, bool)> = json["principals"][0]["sections"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|s| s["records"].as_array().unwrap())
        .map(|r| (r["title"].as_str().unwrap(), r["lines"][0].as_str().unwrap(), r["title_is_cut"].as_bool().unwrap()))
        .collect();
    assert_eq!(
        rows,
        [
            (
                "Should the primer name the page? It costs…",
                "Should the primer name the page? It costs every session about forty characters.",
                true
            ),
            (
                "May I cap the backoff?",
                "You have no principal in gamma, where this question now is, so it cannot be answered here.",
                false
            ),
            ("Question 12?", "Its text could not be read.", false),
            ("Retry on disconnect", "Retry on disconnect once the daemon answers, at most twice.", false),
        ]
    );
}

/// Every row carries when it was last touched, as the one tag of it that has a time. A question's
/// is the tag that says when it was asked, of whom or by whom, while it stands as it was asked;
/// once its text was edited it is `touched`, the last of its tags, at that edit, and the tag that
/// says whom it asks gives no time; an edit stamped before the asking, as a writer whose clock runs
/// behind stamps one, leaves the asking the later. A task's is `touched`, the last of its tags,
/// after its status, which a task on hold has no tag for, and its project, at the time the task
/// last changed.
#[test]
fn every_row_is_dated_once_by_when_it_was_last_touched() {
    let changed = |mut record: Record, seconds: i64| {
        record.changed = Some(1_794_600_000_000 + seconds * 1000);
        record
    };
    let assigned = vec![
        changed(task(40, ShownStatus::InProgress, "", 1), 60),
        changed(task(41, ShownStatus::Open, "", 0), 120),
        changed(on_hold(42, "waits for the merge", ""), 180),
    ];
    let asked = vec![
        ask(10, by(to(1)), 0),
        ask(11, by(to(30)), 0),
        changed(ask(13, by(to(1)), 1), 3600),
        changed(ask(14, by(to(30)), 0), 3600),
        changed(ask(15, by(to(1)), 0), 5),
    ];
    let sections = vec![
        section(SectionKind::YouAsked, asked),
        section(SectionKind::AskedOfYou, vec![ask(12, from(1), 0)]),
        section(SectionKind::Assigned, assigned),
    ];
    let json = printed(&held(vec![holding(20, "lead-sam", "main", sections, 0)], person(&[])).document(PAGE));
    let tags: Vec<Vec<(&str, Option<&str>)>> = json["principals"][0]["sections"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|s| s["records"].as_array().unwrap())
        .map(|r| {
            r["tags"].as_array().unwrap().iter().map(|t| (t["text"].as_str().unwrap(), t["at"].as_str())).collect()
        })
        .collect();
    assert_eq!(
        tags,
        [
            vec![("asked", Some("2026-11-13T20:00:10Z"))],
            vec![("asked", None), ("in beta", None), (TOUCHED, Some("2026-11-13T21:00:00Z"))],
            vec![("asked", Some("2026-11-13T20:00:15Z"))],
            vec![("from tester", Some("2026-11-13T20:00:12Z"))],
            vec![("in progress", None), ("in beta", None), (TOUCHED, Some("2026-11-13T20:01:00Z"))],
            vec![("open", None), (TOUCHED, Some("2026-11-13T20:02:00Z"))],
            vec![(TOUCHED, Some("2026-11-13T20:03:00Z"))],
            vec![("to impl-sam", Some("2026-11-13T20:00:11Z"))],
            vec![("to impl-sam", None), (TOUCHED, Some("2026-11-13T21:00:00Z"))],
        ]
    );
}

/// A question asked about a task carries that task for its lozenge, and no other row carries one:
/// not a question about no task, and not a task. A task the view cannot find is named as a
/// reference that names nothing is, with no page; one it finds is read from a node, in
/// crates/fwd-core/tests/session_view/.
#[test]
fn only_a_question_asked_about_a_task_carries_the_task_it_is_about() {
    let mut about_a_task = ask(10, by(to(1)), 0);
    about_a_task.about = Some(id(98));
    let sections = vec![
        section(SectionKind::YouAsked, vec![about_a_task, ask(11, by(to(1)), 0)]),
        section(SectionKind::Assigned, vec![task(40, ShownStatus::InProgress, "", 0)]),
    ];
    let json = printed(&held(vec![holding(20, "lead-sam", "main", sections, 0)], person(&[])).document(PAGE));
    let rows = &json["principals"][0]["sections"];
    assert_eq!(
        rows[0]["records"][0]["about"],
        json!({"title": "something fwd cannot find", "tone": null, "path": null})
    );
    assert_eq!(rows[0]["records"][1]["about"], Value::Null);
    assert_eq!(rows[1]["records"][0]["about"], Value::Null);
}

/// Records that could not be read are said in the list they would stand in, by count, with no id:
/// the questions asked of the principal and its tasks among its active tasks, the first of the
/// three lists a task whose status is not known could stand in, which then stands with no rows;
/// and the questions it asked, whose addressee is not known, in what waits on others.
#[test]
fn records_that_could_not_be_read_are_said_in_their_list() {
    let mut asked_of = section(SectionKind::AskedOfYou, Vec::new());
    asked_of.unreadable = vec![id(40), id(41)];
    let mut assigned = section(SectionKind::Assigned, vec![task(17, ShownStatus::Open, "", 0)]);
    assigned.unreadable = vec![id(42)];
    let mut asked = section(SectionKind::YouAsked, Vec::new());
    asked.unreadable = vec![id(43)];
    let view = held(vec![holding(20, "lead-sam", "main", vec![asked, asked_of, assigned], 0)], person(&[]));
    let json = printed(&view.document(PAGE));
    let lists: Vec<(&Value, &Value)> =
        json["principals"][0]["sections"].as_array().unwrap().iter().map(|s| (&s["section"], &s["lines"])).collect();
    assert_eq!(
        lists,
        [
            (
                &json!("active_tasks"),
                &json!([
                    "fwd could not read 2 of the questions asked of it.",
                    "fwd could not read 1 of the tasks assigned to it."
                ])
            ),
            (&json!("backlog"), &json!([])),
            (
                &json!("waits_on_others"),
                &json!(["fwd could not read 1 of the questions it asked, so whom they ask is not known."])
            ),
        ]
    );
}

/// What waits on the person, cut to keep the document short, gives the person's own Questions page
/// in the principal's project when every question of it is there, and no page when one is in
/// another project, which that page does not list.
#[test]
fn what_waits_on_the_person_cut_short_gives_their_questions_page_only_where_it_lists_them_all() {
    let many = |last_project: u8| -> Vec<Record> {
        (0..80u8)
            .map(|n| {
                let mut question = ask(n, by(to(1)), if n == 79 { last_project } else { 0 });
                question.text = Some("word ".repeat(400));
                question
            })
            .collect()
    };
    let document = |records| {
        held(vec![holding(20, "lead-sam", "main", vec![section(SectionKind::YouAsked, records)], 0)], person(&[]))
            .document(PAGE)
    };
    let here = document(many(0));
    let waits = &here.principals[0].sections[0];
    assert!(waits.shown < waits.of, "{} of {}", waits.shown, waits.of);
    assert_eq!(waits.more, Some(format!("?p={}#/questions?for={}", project(0).uuid, id(1).to_base64())));
    let elsewhere = document(many(1));
    let waits = &elsewhere.principals[0].sections[0];
    assert_eq!(waits.more, None);
    assert_eq!(waits.lines, [format!("{} of 80 shown; the rest are left out to keep this view short.", waits.shown)]);
}
