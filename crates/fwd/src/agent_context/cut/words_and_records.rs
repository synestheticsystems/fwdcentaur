//! That a budget chooses which intentions keep their words together with which records are left out
//! ([`Contents::fit_with_words`]), held over every budget there is for what an agent holds.

use super::super::memories::tests::memories;
use super::super::tests::{contents, holding, of_sections};
use super::super::{pretty, Answer, Contents, Format};
use super::tests::{records, text_within, two_of_each, with_intentions, SHORT};
use super::{Budget, Shown};
use fwd_core::working_set::SectionKind::*;
use serde_json::Value;

/// `p` with its last project renamed to `name`.
fn last_project_named(mut p: Contents, name: &str) -> Contents {
    let last = p.holdings.last_mut().expect("a project");
    last.project.name = name.into();
    last.sections.iter_mut().flat_map(|s| &mut s.records).for_each(|r| r.project.name = name.into());
    p
}

/// What an agent holds in the project it runs in and in one of a long name, a list or two of few records in
/// each, with two intentions: the line that says a list of the second was left out is longer than the list.
fn in_a_project_of_a_long_name(format: Format) -> Contents {
    let mut p = contents(vec![holding(0, &[(Assigned, 1, 1), (Ready, 2, 2)]), holding(1, &[(Unread, 1, 1)])]);
    for ready in &mut p.holdings[0].sections[1].records {
        ready.title = format!("{} {}", ready.title, "x".repeat(150));
    }
    let p = last_project_named(p, &"widgets".repeat(9));
    with_intentions(p, format, &[(1, "the list stays", true), (2, &"so does the order of it ".repeat(20), true)])
}

/// What an agent holds whose standing directions are shorter whole than in one line: it includes its
/// notifications alone, of which it has none, and the command the one line names has a long `--as`.
fn read_by_a_long_command() -> Contents {
    let held = contents(vec![holding(0, &[(Unread, 0, 0)])]);
    let whole_command = format!("fwd --as '{}' context --format text", "a".repeat(200));
    Contents { whole_command, ..with_intentions(held, Format::Text, &[(1, "the list stays", true)]) }
}

/// How long the answer `p` gives of `shown` and of `words` intentions' words is, as `budget` counts.
fn length(p: &Contents, shown: &Shown, words: usize, budget: Budget) -> usize {
    match p.format {
        Format::Json => budget.size(&pretty(&p.json(shown, words))),
        _ => budget.size(&p.text(shown, words, &[], Some(budget), None)),
    }
}

/// Every arrangement of the records of `p` that a budget can leave, from all of them down to none.
fn arrangements(p: &Contents) -> Vec<Shown> {
    let every = records(&p.fit(None, records));
    (0..=every).rev().map(|n| p.fit(Some(n), records)).collect()
}

/// What an answer was read to give.
struct Given {
    printed: String,
    length: usize,
    /// How many intentions have their words in it.
    words: usize,
    records: usize,
    /// The line that says what was left out.
    last: String,
}

/// What `p` gives within `chars` characters, read from what it prints.
fn given(p: &Contents, chars: usize) -> Given {
    match p.answer(Some(chars), &[]) {
        Answer::Text(text) => {
            // The words of an intention stand under it, indented by four; a record's title ends with its number.
            let words = text.lines().filter(|line| line.starts_with("    ")).count();
            let kinds = [" ready ", " unread ", " memory ", " you_asked ", " asked_of_you ", " assigned "];
            let numbered = |line: &str, kind: &str| {
                line.split_once(kind).is_some_and(|(_, number)| number.starts_with(|c: char| c.is_ascii_digit()))
            };
            let records = text.lines().filter(|line| kinds.iter().any(|kind| numbered(line, kind))).count();
            let last = text.lines().last().unwrap_or_default().to_string();
            Given { length: text.chars().count() + 1, printed: text, words, records, last }
        }
        Answer::Json(json, said) => {
            let sections = json["principals"].as_array().into_iter().flatten().map(|p| &p["sections"]);
            let lists = sections.flat_map(|s| s.as_array().into_iter().flatten()).chain(
                json["sections"].as_array().into_iter().flatten().filter(|s| s["section"] != "active_intentions"),
            );
            let records = lists.map(|list| list["records"].as_array().map_or(0, Vec::len)).sum();
            let intentions = json["sections"][0]["records"].as_array().expect("the intentions").iter();
            let words = intentions.filter(|i| i["words"] != Value::Null).count();
            let printed = pretty(&json);
            Given { length: printed.chars().count() + 1, printed, words, records, last: said.unwrap_or_default() }
        }
    }
}

/// Holds over every budget from the whole answer of `p` down to one character, `p` having `most` intentions
/// with words of one line each: a text that is not the whole one has its standing directions in one line; an
/// answer is over its budget only with every record and all words left out, and then its last line says its
/// length; an intention lost its words only where no arrangement of the records leaves room for them; and a
/// record was left out only where it does not fit beside the words kept.
fn loses_no_more_than_it_must(p: &Contents, most: usize) {
    let arrangements = arrangements(p);
    let every = arrangements.len() - 1;
    // A text that left something out states its budget, so its length goes by how many digits that has.
    let lengths: Vec<Vec<Vec<usize>>> = (0..5)
        .map(|digits| {
            let budget = Budget::MaxChars(10_usize.pow(digits));
            (0..=most).map(|words| arrangements.iter().map(|shown| length(p, shown, words, budget)).collect()).collect()
        })
        .collect();
    let whole = given(p, usize::MAX);
    assert_eq!((whole.words, whole.records), (most, every), "the whole answer gives everything");
    // No length of a JSON goes by its budget, so what it gives changes at those lengths alone.
    let changes: Vec<usize> = lengths[0].iter().flatten().flat_map(|&length| [length, length - 1]).chain([1]).collect();
    let matters = |budget: &usize| p.format != Format::Json || changes.contains(budget);
    let mut kept_words = vec![false; most + 1];
    for budget in (1..=whole.length).rev().filter(matters) {
        let answer = given(p, budget);
        let lengths = &lengths[budget.ilog10() as usize];
        kept_words[answer.words] = true;
        if p.format != Format::Json && answer.printed != whole.printed {
            let printed = &answer.printed;
            assert!(printed.contains(SHORT) && !printed.contains("Use `fwd"), "a budget of {budget}: {printed}");
        }
        if answer.length > budget {
            assert_eq!((answer.words, answer.records), (0, 0), "a budget of {budget}: {}", answer.last);
            let says = format!("at {} characters this is longer than the budget of {budget}", answer.length);
            assert!(answer.last.contains(&says), "a budget of {budget}: {}", answer.last);
        }
        let with_more_words = lengths[answer.words + 1..].iter().flatten().min().unwrap_or(&usize::MAX);
        assert!(*with_more_words > budget, "a budget of {budget} leaves {} words, and holds more", answer.words);
        let with_more_records = lengths[answer.words][..every - answer.records].iter().min().unwrap_or(&usize::MAX);
        assert!(*with_more_records > budget, "a budget of {budget} leaves {} records, and holds more", answer.records);
    }
    assert!(kept_words.iter().all(|kept| *kept), "the budgets leave every count of words: {kept_words:?}");
}

/// Under no budget does an answer lose an intention's words, or a record, that it has room for: with a record
/// or two of every list and words longer than the rest, in two projects one of which has a long name, and with
/// more questions than fit beside the words, in the text and in the JSON.
#[test]
fn no_budget_leaves_out_words_or_records_it_has_room_for() {
    let long = "word ".repeat(200);
    let intentions = [(1, "the list stays", true), (2, long.trim(), true)];
    loses_no_more_than_it_must(&with_intentions(two_of_each(), Format::Text, &intentions), 2);
    loses_no_more_than_it_must(&in_a_project_of_a_long_name(Format::Text), 2);
    loses_no_more_than_it_must(&in_a_project_of_a_long_name(Format::Json), 2);
    let questions = Contents { memories: Some(Ok(memories(1))), ..contents(vec![holding(0, &[(YouAsked, 12, 12)])]) };
    loses_no_more_than_it_must(&with_intentions(questions, Format::Text, &[(1, long.trim(), true)]), 1);
}

/// An intention keeps its words where the one arrangement that leaves room for them is neither every record
/// nor none: the ready task takes more than the line that says it was left out, and the notification, in a
/// project of a long name, less than that line grows by when it goes too.
#[test]
fn an_intention_keeps_its_words_where_leaving_out_some_of_the_records_makes_the_room() {
    let mut p = contents(vec![holding(0, &[(Ready, 1, 1)]), holding(1, &[(Unread, 1, 1)])]);
    p.holdings[0].sections[0].records[0].title = "x".repeat(250);
    let p = with_intentions(last_project_named(p, &"widgets".repeat(6)), Format::Text, &[(1, "the list stays", true)]);
    let of =
        |ready: usize, unread: usize| Shown { directions_whole: false, ..of_sections([vec![ready], vec![unread]]) };
    // As many digits as the budget has that the last line states.
    let three_digits = Budget::MaxChars(999);
    let [both, notification, neither] = [of(1, 1), of(0, 1), of(0, 0)].map(|shown| length(&p, &shown, 1, three_digits));
    assert!(notification < both.min(neither) && notification < 1_000, "{both}, {notification}, {neither}");

    let text = text_within(&p, Some(notification));
    assert_eq!(text, p.text(&of(0, 1), 1, &[], Some(Budget::MaxChars(notification)), None));
    assert!(text.contains("\n    the list stays\n") && text.contains(" unread 0\n"), "{text}");
    assert!(!text.contains(&"x".repeat(250)) && text.contains(SHORT), "{text}");
}

/// Where the standing directions are shorter whole than in one line, no budget gives the one line: a text that
/// just fits whole is given whole, the intention's words with it, and one that does not fit loses those and
/// keeps the directions as they are.
#[test]
fn the_directions_stay_whole_where_one_line_would_be_longer() {
    let p = read_by_a_long_command();
    let whole = text_within(&p, None);
    let fits = whole.chars().count() + 1;
    assert!(whole.contains("\n    the list stays\n") && whole.ends_with("to read notifications."), "{whole}");
    assert!(p.short_directions().len() > whole.len() - whole.find("Keep these").expect("directions"), "{whole}");
    assert_eq!(text_within(&p, Some(fits)), whole);
    for budget in 1..fits {
        let text = text_within(&p, Some(budget));
        assert!(!text.contains("the list stays") && !text.contains(&p.short_directions()), "{budget}: {text}");
        assert!(text.contains("Use `fwd inbox pop` to read notifications.\nfwd: 0 of 1 active"), "{budget}: {text}");
    }
}

/// Which of the two is shorter goes by what the budget counts: a name of characters beyond the basic plane
/// makes the one line the longer to a start, where each counts two, and not to `--max-chars`.
#[test]
fn which_directions_are_shorter_goes_by_what_the_budget_counts() {
    let whole_command = format!("fwd --as '{}' context --format text", "🦀".repeat(100));
    let p = Contents { whole_command, ..read_by_a_long_command() };
    assert_eq!([Budget::MaxChars(1), Budget::Start].map(|budget| p.one_line_is_shorter(budget)), [true, false]);
}

/// An answer within its budget is the answer with no budget, to the last character it may have, and one
/// character less changes it: as text, as a hook's with its notices, and as JSON.
#[test]
fn an_answer_that_fits_is_the_answer_with_no_budget() {
    let intentions = [(1, "the list stays", true), (2, "it was done", false)];
    let held: [fn() -> Contents; 5] = [
        two_of_each,
        || in_a_project_of_a_long_name(Format::Text),
        read_by_a_long_command,
        || contents(vec![holding(0, &[(YouAsked, 131, 131), (Assigned, 2, 2), (Unread, 20, 31), (Ready, 10, 60)])]),
        || contents(vec![holding(0, &[])]),
    ];
    let notices = ["a notice".to_string()];
    for (n, held) in held.iter().enumerate() {
        for format in [Format::Text, Format::Hook, Format::Json] {
            let p = with_intentions(held(), format, &intentions);
            let most = Shown { directions_whole: true, ..p.fit(None, records) };
            let printed = |budget: usize| match p.answer(Some(budget), &notices) {
                Answer::Text(text) => (text, None),
                Answer::Json(json, said) => (pretty(&json), said),
            };
            let (whole, said) = match format {
                Format::Json => (pretty(&p.json(&most, 2)), p.last_line(&most, 2, None, None)),
                Format::Hook => (p.text(&most, 1, &notices, None, None), None),
                _ => (p.text(&most, 1, &[], None, None), None),
            };
            let fits = whole.chars().count() + 1;
            for budget in [fits, fits + 1, usize::MAX] {
                assert_eq!(printed(budget), (whole.clone(), said.clone()), "contents {n} within {budget}");
            }
            assert_ne!(printed(fits - 1).0, whole, "contents {n} one character over");
        }
    }
}
