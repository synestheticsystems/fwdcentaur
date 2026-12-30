//! What the first line says of the words of the search index: whether they are level with the store, and since
//! when they are not.

use super::*;
use fwd_core::search_contract::words_state::{WhyNotLevel, WordsLevel, WordsState};

/// The words at `level`, last level with the store at noon or never since the daemon started.
fn at(level: WordsLevel, was_level: bool) -> WordsState {
    let last_level_ms = was_level.then_some(951_825_600_000);
    WordsState { level, reason: Some(WhyNotLevel::NoRoom), last_level_ms, unreadable: 0 }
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
    let start = "0 of 0 in Harbour, for a searcher whose session is not known in no scope";
    Ok(first.strip_prefix(start).ok_or("another start")?.to_owned())
}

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
fn the_first_line_counts_the_records_that_could_not_be_read_beside_whatever_else_it_says() -> Tested {
    let quay = Quay::new()?;
    let mut answer = quay.answer("nets", &unbound(&[]), &options())?;
    let unreadable = |level, unreadable| WordsState { unreadable, ..at(level, false) };
    let one = "; 1 record of the store could not be read for search";
    assert_eq!(said(&quay, &mut answer, true, unreadable(WordsLevel::Current, 1))?, one);
    let three = "; 3 records of the store could not be read for search";
    assert_eq!(said(&quay, &mut answer, true, unreadable(WordsLevel::CatchingUp, 3))?, format!("{COMPARED}{three}"));
    assert_eq!(
        said(&quay, &mut answer, false, unreadable(WordsLevel::CatchingUp, 3))?,
        format!("{FIRST_FILLING}{three}")
    );

    answer.likeness_off = Some(LikenessOff::NoEmbedder);
    assert_eq!(
        said(&quay, &mut answer, true, unreadable(WordsLevel::Current, 3))?,
        format!("; words only: likeness is off, since fwd was built without an embedding model{three}"),
        "after what it says of likeness"
    );
    Ok(())
}
