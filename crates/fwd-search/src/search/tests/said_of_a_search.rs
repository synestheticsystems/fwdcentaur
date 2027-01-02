//! What an answer says of the search it answers.

use super::*;
use crate::keeping::search_index::handed_in::sweep::DRIFT_ALLOWED;
use crate::keeping::search_index::made_up::PROJECT;
use crate::search::made_up::{lead, thing};
use crate::search::searcher::ActiveThing;
use fwd_core::search_contract::health::words_state::{WhyNotLevel, WordsLevel};

#[test]
fn an_unbound_searcher_stands_on_its_project_and_scope_and_the_answer_says_so() -> Tested {
    let mut indexes =
        Indexes::with(&[("task-a", "Count lanterns"), ("task-quay", "Trim lanterns"), ("other", "Coil")])?;
    indexes.relate("worked_in", "task-quay", "scope-quay")?;
    let answer = indexes.search("count lanterns", &unbound(&["scope-quay"]), &SearchOptions::default())?;
    assert_eq!(records(&answer.lines)[0], "task-quay", "it is lifted by the scope");
    assert_eq!((answer.asked.by, &answer.asked.scopes[..]), (AskedBy::NotKnown, &["scope-quay".to_owned()][..]));
    assert_eq!(answer.asked.project, PROJECT);
    assert_eq!((answer.asked.active, answer.asked.waits_on_the_person_for), (vec![], vec![]));
    Ok(())
}

#[test]
fn an_answer_says_how_many_records_still_wait_for_a_vector_and_whether_that_is_known() -> Tested {
    let mut indexes = Indexes::with(&LANTERNS_AND)?;
    for waiting in [Some(212), None] {
        let likeness = likeness_by(&mut indexes.embedder, &indexes.vectors, waiting);
        let answer = search_by(&indexes.index, "sail", &unbound(&[]), &no_dial(), likeness)?;
        assert_eq!(answer.waiting, waiting);
    }
    Ok(())
}

#[test]
fn an_answer_says_whether_the_search_index_was_ever_filled_whole() -> Tested {
    let mut indexes = Indexes::with(&LANTERNS_AND)?;
    assert!(!indexes.search("sail", &unbound(&[]), &no_dial())?.filled_whole);
    indexes.index.sweep(DRIFT_ALLOWED)?.end()?;
    assert!(indexes.search("sail", &unbound(&[]), &no_dial())?.filled_whole);
    Ok(())
}

#[test]
fn an_answer_says_how_the_words_stand_as_the_search_was_told_it() -> Tested {
    let indexes = Indexes::with(&LANTERNS_AND)?;
    let state = WordsState {
        level: WordsLevel::Behind,
        reason: Some(WhyNotLevel::NoRoom),
        last_level_ms: Some(951_825_600_000),
        unreadable: 2,
    };
    let kept = KeptWords { keeper: &made_up::keeper(), state: &state };
    let by_words = |_: &LikenessAsk| Err(LikenessOff::NoEmbedder);
    let answer = indexes.index.search("sail", &[], &kept, &unbound(&[]), &no_dial(), by_words)?;
    assert_eq!(answer.words_state, state);
    assert_eq!(records(&answer.lines), ["work-sail", "lantern-sail"], "and it is answered all the same");
    Ok(())
}

#[test]
fn an_answer_says_what_of_the_session_was_used() -> Tested {
    let mut indexes = Indexes::with(&LANTERNS_AND)?;
    let agent = ComesBy::Agent("quay-builder");
    let comes_by = |record, kind, comes_by| ActiveThing { comes_by, ..thing(record, kind) };
    let active = [
        holds("work-rope"),
        comes_by("work-sail", SearchedKind::Task, agent),
        comes_by("intention-a", SearchedKind::Intention, ComesBy::Searcher),
        // One asked it and another is asked by it: it is one question.
        comes_by("question-a", SearchedKind::Question, ComesBy::Searcher),
        comes_by("question-a", SearchedKind::Question, agent),
        comes_by("decision-9", SearchedKind::Decision, ComesBy::WaitsOnThePerson),
    ];
    let searcher = lead(&["scope-quay"], &active);
    let asked = indexes.search("lantern", &searcher, &SearchOptions::default())?.asked;
    assert_eq!(asked.by, AskedBy::Agent("quay-lead".to_owned()));
    assert_eq!(asked.scopes, ["scope-quay"]);
    assert_eq!(asked.active, [(SearchedKind::Task, 2), (SearchedKind::Question, 1), (SearchedKind::Intention, 1)]);
    assert_eq!(asked.waits_on_the_person_for, [(SearchedKind::Decision, 1)]);
    Ok(())
}
