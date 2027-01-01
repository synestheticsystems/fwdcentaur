//! What the document says and keeps of a session's principals that have retired.

use super::*;

/// A session with no active principal says which of two it is. One whose principals have all
/// retired has had agents: it says that they have retired and nothing of how an agent names
/// itself, and keeps what one of them left on hold, where one did. One no principal
/// was ever bound to is the one that is told how one comes to be bound.
#[test]
fn a_session_whose_principals_have_all_retired_says_so_and_is_not_told_how_an_agent_names_itself() {
    let mut view = held(Vec::new(), person(&[]));
    view.records.retired = BTreeSet::from([id(20), id(22)]);
    let left = vec![section(SectionKind::Assigned, vec![on_hold(50, "waits for the merge of pull request 12", "")])];
    view.records.left_on_hold = vec![Holding { sections: left, ..holding(22, "impl-done", "a2", Vec::new()) }];
    let all_retired = view.document(PAGE);
    assert_eq!(all_retired.lines, ["Every fwd principal bound to this session has retired."]);
    assert_eq!(kinds(&printed(&all_retired)), ["on_hold"]);
    view.records.left_on_hold.clear();
    let nothing_left = view.document(PAGE);
    assert_eq!(nothing_left.lines, all_retired.lines);
    assert_eq!(kinds(&printed(&nothing_left)), Vec::<&str>::new());

    view.records.retired.clear();
    let never_bound = view.document(PAGE);
    let told = "Its agent names itself with `fwd principal add <name> --role <role>`, or a principal that exists already is bound to it (`fwd principal bind`).";
    assert!(matches!(&never_bound.lines[..], [line] if line.ends_with(told)), "{:?}", never_bound.lines);
}

/// What a retired principal left on hold stands with the session's other tasks on hold, after those
/// of its active principals, with the reason of its hold and the name of the agent that left it.
#[test]
fn what_a_retired_principal_left_on_hold_stands_after_the_active_principals_tasks_on_hold() {
    let parks = |n: u8, reason| vec![section(SectionKind::Assigned, vec![on_hold(n, reason, "")])];
    let mut view = held(vec![holding(20, "lead-sam", "main", parks(49, "waits for a review"))], person(&[]));
    let waits = "waits for the merge of pull request 12";
    view.records.left_on_hold = vec![holding(22, "impl-done", "a2", parks(50, waits))];
    let json = printed(&view.document(PAGE));
    assert_eq!(kinds(&json), ["on_hold"]);
    let rows = &list(&json, "on_hold")["records"];
    assert_eq!(titles(rows), ["Task 49", "Task 50"]);
    let left = &rows[1];
    assert_eq!((&left["hold_reason"], &left["agent"]["name"]), (&json!(waits), &json!("impl-done")));
    assert_eq!(left["lines"], json!([format!("On hold: {waits}")]));
}
