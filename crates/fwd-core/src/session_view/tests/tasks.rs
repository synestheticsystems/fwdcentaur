//! An agent's tasks in the document: the list each stands in by the status it is shown with, what
//! the row of a task on hold carries, and what a retired principal left on hold.

use super::*;

/// A task assigned to the principal stands in one of three sections by the status it is shown
/// with, as `fwd context` lists it: among its active tasks while in progress or in review; in its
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
