//! A search whose ask for what is like its query is not answered, or not by what it can take.

use super::*;
use fwd_core::search_contract::likeness::LeaningRecord;
use fwd_core::search_contract::modules::embedder::EmbedError;

#[test]
fn a_search_whose_likeness_is_off_answers_by_words_and_says_so() -> Tested {
    let mut indexes = Indexes::with(&LANTERNS_AND)?;
    let options = no_dial();
    let absent = search_by(&indexes.index, "sail", &unbound(&[]), &options, |_| Err(LikenessOff::NoEmbedder))?;
    assert_eq!(records(&absent.lines), ["work-sail", "lantern-sail"]);
    assert_eq!(absent.likeness_off, Some(LikenessOff::NoEmbedder));

    indexes.embedder.gives_next = Some(Err(EmbedError::new("the model stopped")));
    let failed = indexes.search("sail", &unbound(&[]), &options)?;
    assert_eq!(records(&failed.lines), ["work-sail", "lantern-sail"]);
    assert_eq!(failed.likeness_off, Some(LikenessOff::EmbedderFailed));

    let on = indexes.search("sail", &unbound(&[]), &options)?;
    assert!(on.likeness_off.is_none());
    assert!(on.lines.len() > 2);
    Ok(())
}

/// Sees that `answer` is what words alone give, off for the reason `why`.
fn assert_by_words_alone(answer: &Answer, why: LikenessOff) {
    assert_eq!(answer.likeness_off, Some(why));
    assert_eq!(records(&answer.lines), ["work-sail", "lantern-sail"], "{why:?}");
    for line in &answer.lines {
        let by_likeness = line.placing.as_ref().map(|by| (by.plain, by.leaning));
        assert_eq!((by_likeness, &line.near), (Some((None, None)), &None), "{why:?}");
    }
    assert_eq!(answer.asked.leaned_toward, [""; 0], "{why:?}");
    let counts = (answer.waiting, answer.plain_short_by, answer.leaning_short_by);
    assert_eq!(counts, (None, 0, 0), "{why:?}");
}

#[test]
fn an_answer_by_words_alone_has_nothing_that_likeness_would_have_told_it() -> Tested {
    let indexes = Indexes::with(&LANTERNS_AND)?;
    let active = [holds("work-rope")];
    for why in [LikenessOff::NoEmbedder, LikenessOff::VectorIndexFailed, LikenessOff::DaemonGone] {
        let answer = search_by(&indexes.index, "sail", &with_active(&active), &no_dial(), |_| Err(why))?;
        assert_by_words_alone(&answer, why);
    }
    Ok(())
}

#[test]
fn a_reply_that_does_not_fit_its_ask_is_not_taken() -> Tested {
    let indexes = Indexes::with(&LANTERNS_AND)?;
    let active = [holds("work-rope")];
    let ids = |records: &[&str]| records.iter().map(|record| record.to_string()).collect::<Vec<_>>();
    let fits = NearestRecords {
        plain: ids(&["lantern-sail", "oil"]),
        leaning: vec![LeaningRecord { record: "lantern-rope".into(), nearest_to: Some("work-rope".into()) }],
        leaned_toward: ids(&["work-rope"]),
        waiting: Some(3),
        plain_short_by: 1,
        leaning_short_by: 1,
    };
    let search =
        |reply: NearestRecords| search_by(&indexes.index, "sail", &with_active(&active), &no_dial(), |_| Ok(reply));
    assert_eq!(search(fits.clone())?.likeness_off, None);
    for does_not_fit in [
        NearestRecords { plain: vec!["oil".into(); 51], plain_short_by: 0, ..fits.clone() },
        NearestRecords { plain_short_by: 49, ..fits.clone() },
        NearestRecords { leaning_short_by: 50, ..fits.clone() },
        NearestRecords { leaned_toward: ids(&["work-rope", "oil"]), ..fits.clone() },
        NearestRecords { leaned_toward: Vec::new(), ..fits.clone() },
    ] {
        assert_by_words_alone(&search(does_not_fit)?, LikenessOff::NotUnderstood);
    }
    Ok(())
}
