//! The session's active intentions: their section, which stands first in the document and says so
//! when it holds none, and what the person can do with an intention, with why not the rest.

use super::*;

/// The row of the intention `id(n)`, placed in the project `in_project`.
pub(super) fn intention(n: u8, in_project: u8) -> IntentionRow {
    let row = Row {
        id: id(n),
        kind: RowKind::Intention,
        title: format!("Intention {n}"),
        title_is_cut: false,
        priority: None,
        about: None,
        agent: None,
        hold_reason: None,
        tags: Vec::new(),
        age: None,
        lines: Vec::new(),
        attribution: None,
        holders: Some(vec!["lead-sam".into()]),
        path: None,
        actions: Vec::new(),
    };
    IntentionRow { row, project: project(in_project), touched: Some(0) }
}

/// The session's active intentions stand first in the document, above everything else; with none
/// assigned the section is there all the same, saying so, and what could not be read is said by
/// count.
#[test]
fn the_sessions_active_intentions_stand_first_and_say_so_when_there_are_none() {
    let mut view = held(vec![holding(20, "lead-sam", "main", Vec::new())], person(&[]));
    let none = printed(&view.document(PAGE));
    assert_eq!(
        none["sections"],
        json!([{
            "section": "active_intentions", "prominence": "primary", "title": "Active Intentions",
            "lines": ["No active intentions recorded for this session yet."], "shown": 0, "of": 0,
            "over": false, "threshold": WAITING_THRESHOLD, "more": null,
            "records": [], "agents": [],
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

/// An intention's row names those of the session's principals that hold it, in their order, each
/// name once though two hold it under one, as plain text on one line, cut where it is long. One fwd
/// cannot find is left out, never shown by its id.
#[test]
fn an_intentions_holders_are_named_once_each_in_plain_text() {
    let long = format!("lead\u{7}\n{}", "x".repeat(300));
    let names = HashMap::from([(20, "lead-ines"), (21, "lead-sam"), (22, "lead-ines"), (23, long.as_str())])
        .into_iter()
        .map(|(n, name)| (id(n), name.to_string()))
        .collect();
    let named = intention::holders_named(&[21, 20, 22, 24, 23].map(id), &names);
    let cut = format!("lead {}…", "x".repeat(TITLE_LIMIT - "lead ".len() - 1));
    assert_eq!(named, ["lead-sam", "lead-ines", cut.as_str()]);
}
