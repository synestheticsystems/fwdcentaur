//! Whose file a search has: it looks at that first, in the read that it answers from.

use super::*;
use crate::search::made_up::LEVEL;

/// Searches for lanterns by `keeper`, and fails the test when likeness is asked.
fn search_unasked(index: &SearchIndex, keeper: &Keeper) -> Result<Answer, SearchError> {
    let kept = KeptWords { keeper, state: &LEVEL };
    index.search("lanterns", &[], &kept, &unbound(&[]), &no_dial(), |ask| panic!("it asked: {ask:?}"))
}

#[test]
fn a_search_of_a_file_that_another_daemon_keeps_or_that_none_does_yet_ends_and_asks_nothing() -> Tested {
    let index = made_up::search_index()?;
    let another = Keeper { instance_id: "daemon-b".to_owned() };
    match search_unasked(&index, &another) {
        Err(SearchError::SearchIndex(error @ SearchIndexError::KeptByAnother { .. })) => {
            assert!(error.to_string().contains("kept by the daemon daemon-a, which is another than"), "{error}");
            assert!(matches!(error, SearchIndexError::KeptByAnother { keeper, .. } if keeper == made_up::keeper()));
        }
        other => panic!("{other:?}"),
    }
    made_up::another_connection(&index)?.execute("UPDATE keeper SET instance_id = NULL", [])?;
    let by_none = search_unasked(&index, &another);
    assert!(matches!(by_none, Err(SearchError::SearchIndex(SearchIndexError::BeingMade { .. }))), "{by_none:?}");
    Ok(())
}

#[test]
fn a_search_of_a_file_that_was_laid_out_by_another_build_since_it_was_opened_ends_and_asks_nothing() -> Tested {
    let index = made_up::search_index()?;
    let another = made_up::another_connection(&index)?;
    another.pragma_update(None, "user_version", i32::MAX)?;
    let newer = search_unasked(&index, &made_up::keeper());
    let is_newer =
        matches!(newer, Err(SearchError::SearchIndex(SearchIndexError::NewerLayout { found: i32::MAX, .. })));
    assert!(is_newer, "{newer:?}");

    // An older layout may lack the row that names the keeper, so the layout is looked at before it.
    another.execute_batch("DROP TABLE keeper; PRAGMA user_version = 0")?;
    let older = search_unasked(&index, &made_up::keeper());
    let is_older = matches!(older, Err(SearchError::SearchIndex(SearchIndexError::OlderLayout { found: 0, .. })));
    assert!(is_older, "{older:?}");
    Ok(())
}

#[test]
fn a_search_that_has_seen_its_keeper_answers_from_that_state_though_another_takes_the_file_over() -> Tested {
    let mut index = made_up::search_index()?;
    index.hand_in(&made_up::task("task-a", "Count lanterns"))?;
    let another = made_up::another_connection(&index)?;
    // The first read of a record: the word may start an id.
    made_up::just_before("min(id)", &mut index, move || {
        another.execute_batch("UPDATE keeper SET instance_id = 'daemon-b'; DELETE FROM record")
    });
    let by_words = |_: &LikenessAsk| Err(LikenessOff::NoEmbedder);
    let answer = search_by(&index, "lanterns", &unbound(&[]), &no_dial(), by_words)?;
    made_up::it_happened()?;
    assert_eq!(records(&answer.lines), ["task-a"]);
    let next = search_by(&index, "lanterns", &unbound(&[]), &no_dial(), by_words);
    assert!(matches!(next, Err(SearchError::SearchIndex(SearchIndexError::KeptByAnother { .. }))), "{next:?}");
    Ok(())
}
