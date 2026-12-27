//! The lists of a principal's group: the list each record stands in by whom it waits on, when each
//! row was last touched, the records that could not be read, said in their list, and the page
//! that Waiting On You gives when it is cut short.

use super::*;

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
                task(17, TaskStatus::InProgress, "Retry once the daemon answers.", 0),
                task(18, TaskStatus::Open, "", 1),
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

/// Each question that waits on the person says how soon it wants its answer, in the word a message
/// keeps, and the list how many are blockers, none included; a question that waits on anyone else
/// says nothing of it, a blocker or not.
#[test]
fn what_waits_on_the_person_says_how_soon_it_is_wanted_and_counts_its_blockers() {
    let to_an_agent = Record { priority: Some(MessagePriority::Now), ..ask(14, by(to(30)), 0) };
    let printed_of = |asked: Vec<Record>| {
        let sections = vec![section(SectionKind::YouAsked, asked)];
        let json = printed(&held(vec![holding(20, "lead-sam", "main", sections, 0)], person(&[])).document(PAGE));
        json["principals"][0]["sections"].clone()
    };
    let lists = printed_of(vec![
        asked_you(10, MessagePriority::Now),
        asked_you(11, MessagePriority::Now),
        asked_you(12, MessagePriority::Next),
        asked_you(13, MessagePriority::Later),
        to_an_agent,
    ]);
    let said: Vec<&Value> = lists[0]["records"].as_array().unwrap().iter().map(|row| &row["priority"]).collect();
    assert_eq!(said, ["now", "now", "next", "later"], "{lists}");
    assert_eq!(lists[0]["blockers"], 2);
    assert_eq!(lists[1]["section"], "waits_on_others");
    assert_eq!((lists[1].get("blockers"), lists[1]["records"][0].get("priority")), (None, None), "{lists}");
    assert_eq!(printed_of(vec![asked_you(12, MessagePriority::Next)])[0]["blockers"], 0);
}

/// The blockers are counted before the list is cut to keep the document short, so that the person
/// is told of those they are not shown.
#[test]
fn blockers_the_document_leaves_out_are_counted_still() {
    let long = |n: u8| Record { text: Some("word ".repeat(400)), ..asked_you(n, MessagePriority::Now) };
    let sections = vec![section(SectionKind::YouAsked, (0..80u8).map(long).collect())];
    let document = held(vec![holding(20, "lead-sam", "main", sections, 0)], person(&[])).document(PAGE);
    let waits = &document.principals[0].sections[0];
    assert!(waits.shown < 80, "{}", waits.shown);
    assert_eq!(waits.blockers, Some(80));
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

/// Records that could not be read are said in the list they would stand in, by count, with no id:
/// the questions asked of the principal and its tasks among its active tasks, the first of the
/// three lists a task whose status is not known could stand in, which then stands with no rows;
/// and the questions it asked, whose addressee is not known, in what waits on others.
#[test]
fn records_that_could_not_be_read_are_said_in_their_list() {
    let mut asked_of = section(SectionKind::AskedOfYou, Vec::new());
    asked_of.unreadable = vec![id(40), id(41)];
    let mut assigned = section(SectionKind::Assigned, vec![task(17, TaskStatus::Open, "", 0)]);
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
