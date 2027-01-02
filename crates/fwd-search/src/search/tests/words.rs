//! The words of a query, and whether a line's record holds one of them.

use super::*;
use fwd_core::search_contract::likeness::LeaningRecord;

#[test]
fn a_search_asks_once_how_common_a_word_is_and_counts_the_records_for_a_query_with_a_word_alone() -> Tested {
    let mut indexes = Indexes::with(&[("task-a", "Count the lanterns"), ("task-b", "Mend sails"), ("task-c", "Coil")])?;
    let mut asked = |query: &str| -> Result<(usize, usize), SearchError> {
        let search =
            |index: &SearchIndex| search_by(index, query, &unbound(&[]), &no_dial(), |_| Err(LikenessOff::NoEmbedder));
        let (answer, run) = made_up::statements_of(&mut indexes.index, search);
        assert_eq!(records(&answer?.lines), ["task-a"], "{query}");
        let how_common = run.iter().filter(|statement| statement.contains("LIMIT 1 OFFSET")).count();
        let counted = run.iter().filter(|statement| *statement == "SELECT count(*) FROM record").count();
        Ok((how_common, counted))
    };
    assert_eq!(asked("count the lanterns")?, (3, 1));
    assert_eq!(asked("\"the lanterns\"")?, (0, 0), "a phrase is asked however common it is");
    Ok(())
}

#[test]
fn records_are_asked_for_by_common_words_only_after_the_other_words_found_none() -> Tested {
    let counts = [("task-a", "Count lanterns"), ("task-b", "Count sails"), ("task-c", "Count ropes")];
    let mut indexes = Indexes::with(&[&counts[..], &[("task-d", "Oil hinges")]].concat())?;
    for (query, found, times) in [("count hinges", 1, 1), ("count zebra", 3, 2), ("count", 3, 1), ("zebra", 0, 1)] {
        let search =
            |index: &SearchIndex| search_by(index, query, &unbound(&[]), &no_dial(), |_| Err(LikenessOff::NoEmbedder));
        let (answer, run) = made_up::statements_of(&mut indexes.index, search);
        let answer = answer?;
        assert_eq!(answer.lines.len(), found, "{query}");
        assert!(answer.lines.iter().all(|line| line.holds_a_word), "{query}");
        assert_eq!(run.iter().filter(|statement| statement.contains("bm25")).count(), times, "{query}");
    }
    Ok(())
}

/// Three tasks that count, which is a common word among them, and two that do not. The made-up model knows a word of
/// those two alone, so likeness can bring no other.
const MOST_COUNT: [(&str, &str); 5] = [
    ("count-hinges", "Count hinges"),
    ("count-hooks", "Count hooks"),
    ("count-wheels", "Count wheels"),
    ("light", "Light the lanterns"),
    ("trim", "Trim the lanterns"),
];

/// The records of the lines of `answer`, by id.
fn by_id(answer: &Answer) -> Vec<&str> {
    let mut records = records(&answer.lines);
    records.sort();
    records
}

#[test]
fn what_likeness_brings_keeps_the_common_words_of_a_query_from_being_asked_for() -> Tested {
    let mut indexes = Indexes::with(&MOST_COUNT)?;
    for query in ["count zebra", "count"] {
        indexes.embedder.gives_next = Some(Ok(vec![counted("lantern")]));
        let answer = indexes.search(query, &unbound(&[]), &no_dial())?;
        assert_eq!(by_id(&answer), ["light", "trim"], "{query}: and nothing that only counts");
        assert!(answer.lines.iter().all(|line| !line.holds_a_word), "{query}");

        let off = search_by(&indexes.index, query, &unbound(&[]), &no_dial(), |_| Err(LikenessOff::NoEmbedder))?;
        assert_eq!(by_id(&off), ["count-hinges", "count-hooks", "count-wheels"], "{query}: with likeness off");
    }
    Ok(())
}

#[test]
fn common_words_are_asked_for_where_likeness_answers_and_neither_of_its_lists_has_a_record_in_reach() -> Tested {
    let indexes = Indexes::with(&MOST_COUNT)?;
    let active = [holds("count-hooks")];
    let all_that_count = ["count-hinges", "count-hooks", "count-wheels"];
    for (plain, leaning, brought) in
        [("gone", "gone", &all_that_count[..]), ("trim", "gone", &["trim"]), ("gone", "trim", &["trim"])]
    {
        let likeness = |_: &LikenessAsk| {
            Ok(NearestRecords {
                plain: vec![plain.to_owned()],
                leaning: vec![LeaningRecord { record: leaning.to_owned(), nearest_to: None }],
                leaned_toward: vec!["count-hooks".to_owned()],
                waiting: Some(0),
                plain_short_by: 0,
                leaning_short_by: 0,
            })
        };
        let answer = search_by(&indexes.index, "count zebra", &with_active(&active), &no_dial(), likeness)?;
        assert_eq!(answer.likeness_off, None);
        assert_eq!(by_id(&answer), brought, "plain {plain}, leaning {leaning}");
    }
    Ok(())
}

#[test]
fn a_query_without_a_word_is_refused_and_no_module_is_asked() -> Tested {
    let mut indexes = Indexes::with(&LANTERNS_AND)?;
    // As many dashes as an id has characters.
    let drawn = "-".repeat(43);
    for query in ["", "  ", "?", "\"\"", "\" - \" ...", "------", &drawn] {
        indexes.embedder.gives_next = Some(Ok(vec![counted("lantern")]));
        let with_likeness = indexes.search(query, &unbound(&[]), &no_dial());
        assert!(matches!(with_likeness, Err(SearchError::NoWord)), "{query:?}");
        let by_words = search_by(&indexes.index, query, &unbound(&[]), &no_dial(), |_| Err(LikenessOff::NoEmbedder));
        assert!(matches!(by_words, Err(SearchError::NoWord)), "{query:?}: {by_words:?}");
    }
    assert_eq!(indexes.embedder.queries_asked, [""; 0]);
    assert_eq!(*indexes.vectors.asked.borrow(), [0; 0]);

    indexes.embedder.gives_next = None;
    for query in ["9", "é", "\"lantern\"", "D7", "lantern-r"] {
        assert!(indexes.search(query, &unbound(&[]), &no_dial()).is_ok(), "{query:?}");
    }
    Ok(())
}

#[test]
fn a_query_of_more_than_two_thousand_characters_is_refused_without_being_printed_and_no_module_is_asked() -> Tested {
    let mut indexes = Indexes::with(&LANTERNS_AND)?;
    // Of two bytes each, so that it is the characters that are counted.
    let of = |characters: usize| format!("lantern {}", "é".repeat(characters - 8));
    let too_long = of(2_001);
    let by_words = search_by(&indexes.index, &too_long, &unbound(&[]), &no_dial(), |_| Err(LikenessOff::NoEmbedder));
    for refused in [indexes.search(&too_long, &unbound(&[]), &no_dial()), by_words] {
        assert!(matches!(refused, Err(SearchError::QueryTooLong { characters: 2_001 })), "{refused:?}");
        let sentence = refused.unwrap_err().to_string();
        assert!(sentence.contains("2000") && !sentence.contains("lantern"), "{sentence}");
    }
    assert_eq!(indexes.embedder.queries_asked, [""; 0]);
    assert_eq!(*indexes.vectors.asked.borrow(), [0; 0]);
    assert_eq!(records(&indexes.search(&of(2_000), &unbound(&[]), &no_dial())?.lines)[0], "lantern");
    Ok(())
}

#[test]
fn a_record_below_the_fiftieth_by_words_that_likeness_brings_forward_did_match_a_word() -> Tested {
    let mut tasks: Vec<(String, String)> = (0..60).map(|n| (format!("task-{n:02}"), "Wick".to_owned())).collect();
    tasks.extend((0..70).map(|n| (format!("other-{n:02}"), "Nothing".to_owned())));
    tasks
        .push(("near".to_owned(), "Lantern of a long title in which the one word wick stands far from all".to_owned()));
    tasks.push(("near-only".to_owned(), "Lantern".to_owned()));
    let tasks: Vec<(&str, &str)> = tasks.iter().map(|(id, title)| (id.as_str(), title.as_str())).collect();
    let mut indexes = Indexes::with(&tasks)?;
    indexes.embedder.gives_next = Some(Ok(vec![counted("lantern")]));
    let answer = indexes.search("wick", &unbound(&[]), &no_dial())?;
    let line = |record: &str| answer.lines.iter().find(|line| line.record == record).unwrap();
    assert_eq!(line("near").placing.as_ref().and_then(|by| by.by_words), None, "words did not bring it");
    assert!(line("near").holds_a_word);
    assert!(!line("near-only").holds_a_word);
    assert!(line("task-00").holds_a_word);
    Ok(())
}

#[test]
fn a_line_holds_a_word_when_a_comment_folded_under_it_does() -> Tested {
    let mut indexes = Indexes::with(&[("task-a", "Count crates"), ("task-b", "Wind"), ("task-c", "Mend")])?;
    indexes.index.hand_in(&made_up::comment_on_task("comment-a", "Seven were dark", "task-a"))?;
    // Likeness brings the task, and the word brings its comment.
    for (query, holds_a_word) in [("seven", true), ("nine", false)] {
        indexes.embedder.gives_next = Some(Ok(vec![counted("crate")]));
        let answer = indexes.search(query, &unbound(&[]), &no_dial())?;
        assert_eq!(records(&answer.lines), ["task-a"]);
        assert_eq!(answer.lines[0].holds_a_word, holds_a_word, "{query}");
    }
    Ok(())
}

#[test]
fn a_query_whose_words_find_nothing_is_answered_by_likeness() -> Tested {
    let mut indexes = Indexes::with(&LANTERNS_AND)?;
    // No record holds the word, and the model knows the one inside it.
    let answer = indexes.search("sailcloth", &unbound(&[]), &no_dial())?;
    assert_eq!(answer.lines.len(), 6);
    assert_eq!(answer.lines[0].record, "work-sail");
    assert!(answer.lines.iter().all(|line| !line.holds_a_word));
    Ok(())
}
