//! What an answer says of the words of the search index: in its first line whether they are level with the store,
//! why they are not and since when, and in its last why one that found nothing does not say that there is nothing.

use super::*;
use fwd_core::search_contract::health::words_state::{WhyNotLevel, WordsLevel, WordsState};

/// The words at `level` with no reason beside it, last level with the store at noon or never since the daemon
/// started.
fn at(level: WordsLevel, was_level: bool) -> WordsState {
    let last_level_ms = was_level.then_some(951_825_600_000);
    WordsState { level, reason: None, last_level_ms, unreadable: 0 }
}

/// What the first line of an answer says beyond who asked and where, when its words stand so.
fn said(
    quay: &Quay,
    answer: &mut Answer,
    filled_whole: bool,
    state: WordsState,
) -> Result<String, Box<dyn std::error::Error>> {
    (answer.filled_whole, answer.words_state) = (filled_whole, state);
    let first = quay.lines(answer)?.remove(0);
    let start = "0 of 0 in Harbour, for a searcher that is not known, in no scope";
    Ok(first.strip_prefix(start).ok_or("another start")?.to_owned())
}

const WORDS_ONLY: &str = "; words only: likeness is off, since fwd was built without an embedding model";
const COMPARED: &str =
    "; the search index is being compared with the store since the daemon started, so the newest changes may be missing";
const FIRST_FILLING: &str = "; the search index is still being filled for the first time, so records may be missing";

#[test]
fn the_first_line_says_how_the_words_stand_and_when_they_were_last_level() -> Tested {
    let quay = Quay::new()?;
    let mut answer = quay.answer("nets", &unbound(&[]), &options())?;
    for (level, was_level, says) in [
        (WordsLevel::NotOpenYet, false, COMPARED),
        (WordsLevel::NotOpenYet, true, COMPARED),
        (WordsLevel::CatchingUp, false, COMPARED),
        (WordsLevel::CatchingUp, true, COMPARED),
        (WordsLevel::Current, false, ""),
        (WordsLevel::Current, true, ""),
        (
            WordsLevel::Behind,
            true,
            "; the search index is behind the store, and was last level with it at 2000-02-29T12:00:00Z",
        ),
        (
            WordsLevel::Behind,
            false,
            "; the search index is behind the store, and has not been level with it since the daemon started",
        ),
        (
            WordsLevel::Failed,
            true,
            "; the search index is no longer kept, and was last level with the store at 2000-02-29T12:00:00Z",
        ),
        (
            WordsLevel::Failed,
            false,
            "; the search index is no longer kept, and has not been level with the store since the daemon started",
        ),
    ] {
        assert_eq!(said(&quay, &mut answer, true, at(level, was_level))?, says, "{level:?}, {was_level}");
    }
    Ok(())
}

#[test]
fn the_first_line_says_why_the_words_are_behind_or_no_longer_kept_before_it_says_that_likeness_is_off() -> Tested {
    let quay = Quay::new()?;
    let mut answer = quay.answer("nets", &unbound(&[]), &options())?;
    answer.likeness_off = Some(LikenessOff::NoEmbedder);
    for (reason, why) in [
        (WhyNotLevel::FolderHeld, "another process holds the folder it is kept in"),
        (WhyNotLevel::NoRoom, "there is too little room on the disk to write it"),
        (WhyNotLevel::LiveQueryNotOpen, "the daemon does not hear of every change yet"),
        (WhyNotLevel::Failed, "reading or writing it failed"),
    ] {
        for (level, stands, store) in
            [(WordsLevel::Behind, "behind the store", "it"), (WordsLevel::Failed, "no longer kept", "the store")]
        {
            let state = WordsState { reason: Some(reason), ..at(level, true) };
            assert_eq!(
                said(&quay, &mut answer, true, state)?,
                format!(
                    "; the search index is {stands}, since {why}, and was last level with {store} at \
                     2000-02-29T12:00:00Z{WORDS_ONLY}"
                )
            );
        }
    }
    // It lasts until the daemon is started again, so what it says of that start stands behind the time.
    let in_doubt = WordsState { reason: Some(WhyNotLevel::ViewInDoubt), ..at(WordsLevel::Behind, true) };
    assert_eq!(
        said(&quay, &mut answer, true, in_doubt)?,
        format!(
            "; the search index is behind the store, and was last level with it at 2000-02-29T12:00:00Z: the daemon \
             cannot be sure that it sees every record, and brings the index level when it is next started{WORDS_ONLY}"
        )
    );
    Ok(())
}

/// The last line of an answer that found nothing, up to when to search again.
const NOTHING_YET: &str = "fwd: nothing was found, but the search index is not level with the store, so do not take \
                           it that there is nothing; search again";

#[test]
fn an_answer_that_found_nothing_says_at_its_end_that_there_may_be_something_unless_the_words_hold_all() -> Tested {
    let quay = Quay::new()?;
    let mut answer = quay.answer("nets", &unbound(&[]), &options())?;
    let mut end = |filled_whole, state| -> Result<Option<String>, Box<dyn std::error::Error>> {
        (answer.filled_whole, answer.words_state) = (filled_whole, state);
        Ok(quay.lines(&answer)?.into_iter().nth(1))
    };
    let (later, started_again) = (format!("{NOTHING_YET} later"), "when the daemon has been started again");
    let started_again = format!("{NOTHING_YET} {started_again}");
    for level in [WordsLevel::NotOpenYet, WordsLevel::CatchingUp, WordsLevel::Behind] {
        assert_eq!(end(true, at(level, true))?.as_ref(), Some(&later), "{level:?}");
    }
    let in_doubt = WordsState { reason: Some(WhyNotLevel::ViewInDoubt), ..at(WordsLevel::Behind, true) };
    for lasts in [in_doubt, at(WordsLevel::Failed, true)] {
        assert_eq!(end(true, lasts)?.as_ref(), Some(&started_again), "waiting does not bring it level: {lasts:?}");
    }
    let current = at(WordsLevel::Current, true);
    assert_eq!(end(false, current)?.as_ref(), Some(&later));
    assert_eq!(end(true, current)?, None);
    let behind = WordsState { unreadable: 1, ..at(WordsLevel::Behind, true) };
    assert_eq!(end(true, behind)?.as_ref(), Some(&later), "the first line counts what could not be read");
    Ok(())
}

#[test]
fn an_answer_that_found_nothing_in_words_that_are_level_but_for_some_says_so_and_promises_no_later_search() -> Tested {
    let quay = Quay::new()?;
    let mut answer = quay.answer("nets", &unbound(&[]), &options())?;
    for (unreadable, which) in [(1, "1 record or tie"), (2, "2 records or ties")] {
        answer.words_state = WordsState { unreadable, ..at(WordsLevel::Current, true) };
        assert_eq!(
            quay.lines(&answer)?[1..],
            [format!(
                "fwd: nothing was found, but {which} of the store could not be read for search, so do not take it \
                 that there is nothing"
            )]
        );
    }
    Ok(())
}

#[test]
fn an_answer_with_a_line_or_with_more_beyond_the_cut_is_not_said_to_have_found_nothing() -> Tested {
    let mut quay = Quay::new()?;
    for id in ["task-001", "task-002"] {
        quay.task(id, "Mend a net")?;
    }
    let end = |quay: &Quay, limit| -> Result<String, Box<dyn std::error::Error>> {
        let mut answer = quay.answer("net", &unbound(&[]), &SearchOptions { limit, ..options() })?;
        answer.words_state = at(WordsLevel::Behind, true);
        Ok(quay.lines(&answer)?.pop().unwrap_or_default())
    };
    assert_eq!(end(&quay, 6)?, "task-002 task open · in no scope: Mend a net");
    quay.hide("task-001");
    assert_eq!(end(&quay, 1)?, "fwd: 1 more with --limit 2; 1 record brought forward is no longer there");
    Ok(())
}

#[test]
fn an_answer_of_which_every_record_is_gone_says_why_there_may_be_more_and_not_that_nothing_was_found() -> Tested {
    let mut quay = Quay::new()?;
    quay.task("task-001", "Mend a net")?;
    let mut answer = quay.answer("net", &unbound(&[]), &options())?;
    quay.hide("task-001");
    let gone = "fwd: 1 record brought forward is no longer there".to_owned();
    let level = at(WordsLevel::Current, true);
    for (state, last) in [
        (
            at(WordsLevel::Behind, true),
            Some(
                "fwd: the search index is not level with the store, so do not take it that there is nothing; search \
                 again later",
            ),
        ),
        (
            WordsState { unreadable: 1, ..level },
            Some(
                "fwd: 1 record or tie of the store could not be read for search, so do not take it that there is \
                 nothing",
            ),
        ),
        (level, None),
    ] {
        answer.words_state = state;
        let said: Vec<String> = [gone.clone()].into_iter().chain(last.map(str::to_owned)).collect();
        assert_eq!(quay.lines(&answer)?[1..], said);
    }
    Ok(())
}

#[test]
fn of_words_that_were_never_filled_whole_the_first_line_does_not_say_that_they_are_being_compared() -> Tested {
    let quay = Quay::new()?;
    let mut answer = quay.answer("nets", &unbound(&[]), &options())?;
    for level in [WordsLevel::NotOpenYet, WordsLevel::CatchingUp, WordsLevel::Current] {
        assert_eq!(said(&quay, &mut answer, false, at(level, false))?, FIRST_FILLING, "{level:?}");
    }
    let behind = said(&quay, &mut answer, false, at(WordsLevel::Behind, false))?;
    assert_eq!(
        behind,
        format!("{FIRST_FILLING}; the search index is behind the store, and has not been level with it since the daemon started"),
        "that it is behind is said beside it"
    );
    Ok(())
}

#[test]
fn of_words_that_were_never_filled_whole_and_are_no_longer_kept_the_first_line_says_only_the_second() -> Tested {
    let quay = Quay::new()?;
    let mut answer = quay.answer("nets", &unbound(&[]), &options())?;
    for was_level in [false, true] {
        let failed = at(WordsLevel::Failed, was_level);
        let of_whole = said(&quay, &mut answer, true, failed)?;
        assert!(of_whole.starts_with("; the search index is no longer kept, and "), "{of_whole}");
        assert_eq!(said(&quay, &mut answer, false, failed)?, of_whole);
    }
    Ok(())
}

#[test]
fn the_first_line_counts_the_records_and_ties_that_could_not_be_read_beside_whatever_else_it_says() -> Tested {
    let quay = Quay::new()?;
    let mut answer = quay.answer("nets", &unbound(&[]), &options())?;
    let unreadable = |level, unreadable| WordsState { unreadable, ..at(level, false) };
    let one = "; 1 record or tie of the store could not be read for search";
    assert_eq!(said(&quay, &mut answer, true, unreadable(WordsLevel::Current, 1))?, one);
    let three = "; 3 records or ties of the store could not be read for search";
    assert_eq!(said(&quay, &mut answer, true, unreadable(WordsLevel::CatchingUp, 3))?, format!("{COMPARED}{three}"));
    assert_eq!(
        said(&quay, &mut answer, false, unreadable(WordsLevel::CatchingUp, 3))?,
        format!("{FIRST_FILLING}{three}")
    );

    answer.likeness_off = Some(LikenessOff::NoEmbedder);
    assert_eq!(
        said(&quay, &mut answer, true, unreadable(WordsLevel::Current, 3))?,
        format!("{three}{WORDS_ONLY}"),
        "before what it says of likeness"
    );
    Ok(())
}
