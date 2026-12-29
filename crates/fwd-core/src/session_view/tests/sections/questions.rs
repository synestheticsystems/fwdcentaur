//! A question's row: why it cannot be answered where the person has no principal of their own, how
//! it is titled and what its lines hold beneath its title, and the task it is about.

use super::*;

/// A question of one line that is longer than its title, and that title.
const LONG_QUESTION: &str = "Should the primer name the page? It costs every session about forty characters, and most sessions never open the page they would be told of.";
const LONG_QUESTION_TITLE: &str =
    "Should the primer name the page? It costs every session about forty characters, and most sessions never open the page…";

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
    let json = printed(&held(vec![holding(20, "lead-sam", "main", sections)], shared).document(PAGE));
    let rows = &list(&json, "waits_on_you")["records"];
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
    assert_eq!(list(&json, "waits_on_others")["records"][0]["tags"][0]["text"], "to tester");
}

/// A row's lines never repeat its title: a short question, whose title is its whole text, opens
/// into its actions alone, even when its text holds spaces the title joins; a question whose title
/// is a cut of its text keeps the whole text as its line.
#[test]
fn a_title_that_holds_the_whole_text_is_not_said_again_beneath_it() {
    let mut short = ask(10, by(to(1)), 0);
    short.text = Some("May I cap the backoff \t at two seconds?\n".into());
    let mut long = ask(11, by(to(1)), 0);
    long.text = Some(LONG_QUESTION.into());
    let sections = vec![section(SectionKind::YouAsked, vec![short, long])];
    let json = printed(&held(vec![holding(20, "lead-sam", "main", sections)], person(&[])).document(PAGE));
    let rows = &list(&json, "waits_on_you")["records"];
    assert_eq!(rows[0]["title"], "May I cap the backoff at two seconds?");
    assert_eq!(rows[0]["lines"], json!([]));
    assert_eq!(rows[0]["actions"][0]["label"], "Answer");
    assert_eq!(rows[1]["title"], LONG_QUESTION_TITLE);
    assert_eq!(rows[1]["lines"], json!([LONG_QUESTION]));
}

/// A question whose text goes on after its first line is titled by that line, whole, however many
/// words it has, and its line is the rest of its text, so that it reads as a title over a
/// description; its title is no cut. A question of one line is titled by the words its text opens
/// with, as is one whose first line is longer than a title takes, and one whose text opens with a
/// block of code: each, cut, keeps its whole text as its line.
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
    let code_first = "```\nfwd context --format hook\n```\nIs that the command the hook runs at the start of a session, or does it run another once the session is compacted?";
    let questions = vec![
        question(10, &format!("{first}\n\n{rest}\n")),
        question(11, LONG_QUESTION),
        question(12, &format!("{long_line}\nAnd a second line.")),
        question(13, code_first),
    ];
    let sections = vec![section(SectionKind::YouAsked, questions)];
    let json = printed(&held(vec![holding(20, "lead-sam", "main", sections)], person(&[])).document(PAGE));
    let rows = &list(&json, "waits_on_you")["records"];
    assert_eq!(
        (&rows[0]["title"], &rows[0]["lines"], &rows[0]["title_is_cut"]),
        (&json!(first), &json!([rest]), &json!(false))
    );
    for (row, title) in [
        (&rows[1], LONG_QUESTION_TITLE.to_string()),
        (&rows[2], format!("{}word…", "word ".repeat(23))),
        (
            &rows[3],
            "``` fwd context --format hook ``` Is that the command the hook runs at the start of a session, or does it run another…"
                .to_string(),
        ),
    ] {
        assert_eq!((&row["title"], &row["title_is_cut"]), (&json!(title), &json!(true)), "{row}");
        assert_eq!(row["lines"].as_array().map(Vec::len), Some(1), "its whole text: {row}");
    }
    assert_eq!(rows[3]["lines"], json!([code_first]));
}

/// A question of one line is titled by the whole of it where it takes 120 characters or fewer, and
/// has then no line and a title that is no cut. One character more and the title ends with the last
/// word that ends within the 120, or inside the first word where that alone is longer, and the row's
/// line holds the text.
#[test]
fn a_question_of_one_line_is_titled_by_its_words_that_end_within_120_characters() {
    let words = "word ".repeat(23);
    let (fits, longer) = (format!("{words}whole"), format!("{words}wholes"));
    assert_eq!((fits.len(), longer.len()), (120, 121));
    let one_word = "w".repeat(130);
    let question = |(n, text): (u8, &String)| Record { text: Some(text.clone()), ..ask(n, by(to(1)), 0) };
    let questions = [(10, &fits), (11, &longer), (12, &one_word)].map(question).into();
    let sections = vec![section(SectionKind::YouAsked, questions)];
    let json = printed(&held(vec![holding(20, "lead-sam", "main", sections)], person(&[])).document(PAGE));
    let rows = list(&json, "waits_on_you")["records"].as_array().unwrap();
    let shown: Vec<Value> = rows.iter().map(|r| json!([r["title"], r["title_is_cut"], r["lines"]])).collect();
    let up_to_the_last_word = format!("{}…", words.trim_end());
    assert_eq!(
        shown,
        [
            json!([fits, false, []]),
            json!([up_to_the_last_word, true, [longer]]),
            json!([format!("{}…", "w".repeat(120)), true, [one_word]]),
        ]
    );
}

/// A question's title cut from its text, which its first line holds whole, says it is a cut; no
/// other title does here: not that of a short question that cites nothing, which holds its whole
/// text, though a line saying why it cannot be answered follows it; not one whose text could not be
/// read; and not a task's, though its what starts with it.
#[test]
fn only_a_title_cut_from_the_text_its_first_line_holds_says_it_is_cut() {
    let mut long = ask(10, by(to(1)), 0);
    long.text = Some(LONG_QUESTION.into());
    let mut short = ask(11, by(to(1)), 2);
    short.text = Some("May I cap the backoff?".into());
    let mut unread = ask(12, by(to(1)), 0);
    unread.text = None;
    let mut retry = task(17, TaskStatus::Open, "Retry on disconnect once the daemon answers, at most twice.", 0);
    retry.title = "Retry on disconnect".into();
    let sections =
        vec![section(SectionKind::YouAsked, vec![long, short, unread]), section(SectionKind::Assigned, vec![retry])];
    let json = printed(&held(vec![holding(20, "lead-sam", "main", sections)], person(&[])).document(PAGE));
    let rows: Vec<(&str, &str, bool)> = json["sections"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|s| s["records"].as_array().unwrap())
        .map(|r| (r["title"].as_str().unwrap(), r["lines"][0].as_str().unwrap(), r["title_is_cut"].as_bool().unwrap()))
        .collect();
    assert_eq!(
        rows,
        [
            (LONG_QUESTION_TITLE, LONG_QUESTION, true),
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
        section(SectionKind::Assigned, vec![task(40, TaskStatus::InProgress, "", 0)]),
    ];
    let json = printed(&held(vec![holding(20, "lead-sam", "main", sections)], person(&[])).document(PAGE));
    let asked = &list(&json, "waits_on_you")["records"];
    assert_eq!(asked[0]["about"], json!({"title": "something fwd cannot find", "tone": null, "path": null}));
    assert_eq!(asked[1]["about"], Value::Null);
    assert_eq!(list(&json, "active_tasks")["records"][0]["about"], Value::Null);
}
