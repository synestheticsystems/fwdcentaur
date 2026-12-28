//! An agent's tasks in the document: the section each stands in by its status, and what the row of a
//! task on hold carries.

use super::*;

/// A task assigned to the principal stands in one of three sections by its status, as `fwd context`
/// lists it: among its active tasks while in progress or in review; in its backlog while open or
/// proposed; and on hold. Each is tagged by its status, but one on hold, whose heading says so: its row
/// carries the first words of the reason of its hold, as many as that field takes, which are none of
/// its tags, and its first line gives the reason whole, before its own text. It is tagged as any task
/// is, less the word of its status: by its project's name, where that is not its agent's, and then by
/// when it was last touched. A hold whose comment is blank gives its row no reason and no such line,
/// and its task is tagged the same. The backlog and the tasks on hold are collapsed, each saying how
/// many it holds, and a section with no task is not in the document.
#[test]
fn a_task_stands_among_the_active_tasks_in_the_backlog_or_on_hold_by_its_status() {
    let long = format!("waits for the merge of pull request 12, {}", "which waits for its review ".repeat(4));
    // `held` as a task of beta, which is not its agent's project, that last changed at 20:01.
    let in_beta = |held: Record| Record { project: project(1), changed: Some(1_794_600_060_000), ..held };
    let assigned = vec![
        task(40, TaskStatus::InProgress, "", 0),
        task(41, TaskStatus::Open, "", 0),
        task(42, TaskStatus::InReview, "", 0),
        task(43, TaskStatus::Proposed, "", 0),
        on_hold(44, "waits for the merge of pull request 12", "Retry once the daemon answers."),
        on_hold(45, &long, ""),
        on_hold(46, " ", ""),
        in_beta(on_hold(48, "waits for its review", "")),
        in_beta(on_hold(49, " ", "")),
    ];
    let document = |assigned| {
        let lead = holding(20, "lead-sam", "main", vec![section(SectionKind::Assigned, assigned)]);
        printed(&held(vec![lead], person(&[])).document(PAGE))
    };
    let json = document(assigned);
    let sections = |json: &Value| -> Vec<Value> {
        let headed = |kind| {
            let section = list(json, kind);
            json!([kind, section["title"], section["prominence"], section["of"]])
        };
        kinds(json).into_iter().map(headed).collect()
    };
    assert_eq!(
        sections(&json),
        [
            json!(["active_tasks", "Active Tasks", "secondary", 2]),
            json!(["backlog", "Backlog", "collapsed", 2]),
            json!(["on_hold", "On Hold", "collapsed", 5]),
        ]
    );
    let only_parked = document(vec![on_hold(47, "parked", "")]);
    assert_eq!(sections(&only_parked), [json!(["on_hold", "On Hold", "collapsed", 1])], "no task, no section");
    let rows = |section: &str| -> Vec<(&Value, &Value)> {
        let rows = list(&json, section)["records"].as_array().unwrap().iter();
        rows.map(|r| (&r["title"], &r["tags"][0]["text"])).collect()
    };
    assert_eq!(
        rows("active_tasks"),
        [(&json!("Task 40"), &json!("in progress")), (&json!("Task 42"), &json!("in review"))]
    );
    assert_eq!(rows("backlog"), [(&json!("Task 41"), &json!("open")), (&json!("Task 43"), &json!("proposed"))]);
    let parked = &list(&json, "on_hold")["records"];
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
