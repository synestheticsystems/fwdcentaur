//! Whose groups the document holds: the own thread's before its subagents', what a subagent's group
//! says it is doing, and what the document says of a session whose principals have all retired.

use super::*;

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
