//! The sections of what the session's agents hold: the one each record stands in by whom it waits
//! on, the order of what waits on the person, when each row was last touched, and the records that
//! could not be read, said in their section.

use super::*;

/// A question an agent of the session asked the person waits on them, by the person's principal in
/// any project or by their name, unless they answered it in its thread; one it asked anyone else,
/// or no one in particular, waits on others; the active tasks are the questions asked of the agent,
/// then the tasks it works on now, and a task it has yet to start is in the backlog, which is
/// collapsed. Each row carries its own text, its tags and its path, other parties named by their
/// names, and no attribution, which an intention's row alone carries; only what waits on the person
/// can be answered, as the person's principal in the question's project, by its id, in the person's
/// words on standard input.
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
                task(17, TaskStatus::InProgress, "Retry once the daemon answers.", 0),
                task(18, TaskStatus::Open, "", 1),
            ],
        ),
    ];
    let sections = [vec![section(SectionKind::YouAsked, asked)], holds].concat();
    let view = held(vec![holding(20, "lead-sam", "main", sections)], person(&[id(15)]));
    let json = printed(&view.document(PAGE));
    let lists: Vec<(&str, Vec<&str>)> =
        kinds(&json).into_iter().map(|kind| (kind, titles(&list(&json, kind)["records"]))).collect();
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
    let waits = list(&json, "waits_on_you");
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
    let active = &list(&json, "active_tasks")["records"];
    assert_eq!(active[0]["tags"][0]["text"], "from tester");
    assert_eq!(active[1]["tags"], json!([{"text": "in progress", "tone": null, "at": null}]));
    assert_eq!(active[1]["lines"], json!(["Retry once the daemon answers."]));
    let next_up = &list(&json, "backlog")["records"][0];
    assert_eq!(next_up["lines"], json!([]), "a task with no what has no line");
    assert_eq!((&next_up["tags"][0]["text"], &next_up["tags"][1]["text"]), (&json!("open"), &json!("in beta")));
    let others = list(&json, "waits_on_others");
    let tags: Vec<&Value> = others["records"].as_array().unwrap().iter().map(|r| &r["tags"][0]["text"]).collect();
    assert_eq!(tags, [&json!("to impl-sam"), &json!("to no one in particular")]);
    for section in json["sections"].as_array().unwrap() {
        let answerable = section["section"] == "waits_on_you";
        for row in section["records"].as_array().unwrap() {
            assert_eq!(row["actions"].as_array().unwrap().is_empty(), !answerable, "{row}");
            assert_eq!(row["attribution"], Value::Null, "{row}");
        }
    }
    let headed: Vec<(&Value, &Value)> =
        json["sections"].as_array().unwrap().iter().skip(1).map(|s| (&s["title"], &s["prominence"])).collect();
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

/// What waits on the person is one list in the order they triage it: now, then next, then later;
/// within one priority the oldest first; and of two asked in the same moment the one of the lesser
/// id. Who asks changes no place in it.
#[test]
fn what_waits_on_the_person_is_in_priority_order_then_the_oldest_first_whoever_asks() {
    let asked_at =
        |question: Record, seconds: i64| Record { created: Some(1_794_600_000_000 + seconds * 1000), ..question };
    let question = |n: u8, priority, seconds| asked_at(asked_you(n, priority), seconds);
    let leads = vec![
        question(10, MessagePriority::Later, 1),
        question(11, MessagePriority::Now, 9),
        question(12, MessagePriority::Next, 5),
        question(15, MessagePriority::Next, 7),
    ];
    let implementers = vec![
        question(13, MessagePriority::Now, 3),
        question(14, MessagePriority::Next, 7),
        question(16, MessagePriority::Later, 0),
    ];
    let holdings = vec![
        holding(20, "lead-sam", "main", vec![section(SectionKind::YouAsked, leads)]),
        holding(30, "impl-sam", "a1", vec![section(SectionKind::YouAsked, implementers)]),
    ];
    let json = printed(&held(holdings, person(&[])).document(PAGE));
    let waits = list(&json, "waits_on_you");
    let ids: Vec<&Value> = waits["records"].as_array().unwrap().iter().map(|r| &r["id"]).collect();
    assert_eq!(ids, [13, 11, 12, 14, 15, 16, 10].map(|n| json!(id(n).to_base64())).iter().collect::<Vec<_>>());
    assert_eq!(waits["agents"], json!([]), "never divided by who asks");
}

/// Each question that waits on the person says how soon it wants its answer, in the word a message
/// keeps, and the list how many are blockers, none included; a question that waits on anyone else
/// says nothing of it, a blocker or not.
#[test]
fn what_waits_on_the_person_says_how_soon_it_is_wanted_and_counts_its_blockers() {
    let to_an_agent = Record { priority: Some(MessagePriority::Now), ..ask(14, by(to(30)), 0) };
    let printed_of = |asked: Vec<Record>| {
        let sections = vec![section(SectionKind::YouAsked, asked)];
        printed(&held(vec![holding(20, "lead-sam", "main", sections)], person(&[])).document(PAGE))
    };
    let json = printed_of(vec![
        asked_you(10, MessagePriority::Now),
        asked_you(11, MessagePriority::Now),
        asked_you(12, MessagePriority::Next),
        asked_you(13, MessagePriority::Later),
        to_an_agent,
    ]);
    let waits = list(&json, "waits_on_you");
    let said: Vec<&Value> = waits["records"].as_array().unwrap().iter().map(|row| &row["priority"]).collect();
    assert_eq!(said, ["now", "now", "next", "later"], "{waits}");
    assert_eq!(waits["blockers"], 2);
    let others = list(&json, "waits_on_others");
    assert_eq!(titles(&others["records"]), ["Question 14? The whole of it."]);
    assert_eq!((others.get("blockers"), others["records"][0].get("priority")), (None, None), "{others}");
    assert_eq!(list(&printed_of(vec![asked_you(12, MessagePriority::Next)]), "waits_on_you")["blockers"], 0);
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
        changed(task(40, TaskStatus::InProgress, "", 1), 60),
        changed(task(41, TaskStatus::Open, "", 0), 120),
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
    let json = printed(&held(vec![holding(20, "lead-sam", "main", sections)], person(&[])).document(PAGE));
    let tags: Vec<Vec<(&str, Option<&str>)>> = json["sections"]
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

/// Records that could not be read are said in the list they would stand in, by count, with no id:
/// the questions asked of the session's agents and their tasks among the active tasks, the first of
/// the three lists a task whose status is not known could stand in, which then stands with no rows,
/// those of a retired principal's, which it may have left on hold, among them; and the questions
/// they asked, whose addressee is not known, in what waits on others.
#[test]
fn records_that_could_not_be_read_are_said_in_their_list() {
    let mut asked_of = section(SectionKind::AskedOfYou, Vec::new());
    asked_of.unreadable = vec![id(40), id(41)];
    let mut assigned = section(SectionKind::Assigned, vec![task(17, TaskStatus::Open, "", 0)]);
    assigned.unreadable = vec![id(42)];
    let mut asked = section(SectionKind::YouAsked, Vec::new());
    asked.unreadable = vec![id(43)];
    let mut view = held(vec![holding(20, "lead-sam", "main", vec![asked, asked_of, assigned])], person(&[]));
    let left = Section { unreadable: vec![id(44)], ..section(SectionKind::Assigned, Vec::new()) };
    view.records.left_on_hold = vec![holding(22, "impl-done", "a2", vec![left])];
    let json = printed(&view.document(PAGE));
    let lists: Vec<(&Value, &Value)> =
        json["sections"].as_array().unwrap().iter().skip(1).map(|s| (&s["section"], &s["lines"])).collect();
    assert_eq!(
        lists,
        [
            (
                &json!("active_tasks"),
                &json!([
                    "fwd could not read 2 of the questions asked of this session's agents.",
                    "fwd could not read 2 of the tasks assigned to this session's agents."
                ])
            ),
            (&json!("backlog"), &json!([])),
            (
                &json!("waits_on_others"),
                &json!([
                    "fwd could not read 1 of the questions this session's agents asked, so whom they ask is not known."
                ])
            ),
        ]
    );
}
