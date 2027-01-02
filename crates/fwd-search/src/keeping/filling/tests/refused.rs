//! What becomes of the vector of an older text once the model has refused the newer one: nothing would ever put it
//! right, so it goes, but only while the record waits with the very text that was refused.

use super::*;
use crate::made_up_modules::Written;

const OF_ITS_FIRST_TEXT: &str = "Seven lanterns were lit";

/// How a refusal comes to the filling.
#[derive(Debug, Clone, Copy)]
enum RefusedBy {
    /// The model gives no numbers for the text, and the batch has it among its refused.
    TheBatch,
    /// The model stops at the text though it is alone in its batch, so whoever runs the model says that it is
    /// refused.
    WhoeverRunsTheModel,
}

/// A comment that has the vector of its first text, and whose second text the model refuses, while `meanwhile` is
/// handed in.
fn refuse_the_second_text<'indexes>(
    indexes: &'indexes Indexes,
    by: RefusedBy,
    meanwhile: Option<VersionedRecord<'_>>,
) -> Result<Filling<&'indexes ComparesAll>, Box<dyn std::error::Error>> {
    let mut embedder = CountsWords::new("counts");
    let mut filling = indexes.filling()?;
    embed(&mut filling, &mut embedder, &[made_up::comment("comment-a", OF_ITS_FIRST_TEXT)])?;
    match by {
        RefusedBy::TheBatch => embedder.no_numbers_for = Some("dark"),
        RefusedBy::WhoeverRunsTheModel => embedder.fails_at = Some("dark"),
    }
    let dark = changed(made_up::comment("comment-a", "Seven lanterns were dark"), b"2");
    let embedded = filling.batch(&[dark])?.embed(&mut embedder);
    if let Some(edited) = meanwhile {
        filling.hand_in(&edited)?;
    }
    assert_eq!(indexes.vectors.records(), [held("comment-a")], "it stands while the second waits");
    match (by, embedded) {
        (RefusedBy::TheBatch, Ok(made)) => {
            assert_eq!(made.refused.len(), 1);
            filling.put(made)?;
        }
        (RefusedBy::WhoeverRunsTheModel, Err(FillingError::Embedding(why))) => {
            let text_hash = dark.embedded_text().hash();
            filling.refuse(&RefusedRecord { record: "comment-a".to_owned(), text_hash, why })?;
        }
        (by, embedded) => panic!("{by:?}: {embedded:?}"),
    }
    Ok(filling)
}

#[test]
fn the_vector_of_the_text_before_goes_with_the_refusal_of_the_one_that_waits() -> Tested {
    for by in [RefusedBy::TheBatch, RefusedBy::WhoeverRunsTheModel] {
        let indexes = Indexes::new()?;
        let mut filling = refuse_the_second_text(&indexes, by, None)?;
        assert_eq!(indexes.vectors.records(), [], "{by:?}");
        assert_eq!(waits(&mut filling), ["comment-a"], "{by:?}");
        assert_eq!(indexes.near_lanterns(PROJECT)?, NONE, "{by:?}: and the vector index can be asked");
    }
    Ok(())
}

#[test]
fn the_vector_of_a_text_that_was_changed_back_before_the_refusal_came_stands() -> Tested {
    for by in [RefusedBy::TheBatch, RefusedBy::WhoeverRunsTheModel] {
        let indexes = Indexes::new()?;
        let back = changed(made_up::comment("comment-a", OF_ITS_FIRST_TEXT), b"3");
        let mut filling = refuse_the_second_text(&indexes, by, Some(back))?;
        assert_eq!(indexes.vectors.records(), [held("comment-a")], "{by:?}");
        assert_eq!(waits(&mut filling), NONE, "{by:?}");
    }
    Ok(())
}

#[test]
fn a_vector_stands_while_its_record_waits_with_a_newer_text_than_the_one_that_was_refused() -> Tested {
    for by in [RefusedBy::TheBatch, RefusedBy::WhoeverRunsTheModel] {
        let indexes = Indexes::new()?;
        let newest = changed(made_up::comment("comment-a", "Eight lanterns were lit"), b"3");
        let mut filling = refuse_the_second_text(&indexes, by, Some(newest))?;
        assert_eq!(indexes.vectors.records(), [held("comment-a")], "{by:?}");
        assert_eq!(waits(&mut filling), ["comment-a"], "{by:?}");
    }
    Ok(())
}

#[test]
fn what_a_batch_refused_is_taken_out_before_the_vector_index_is_prepared() -> Tested {
    let indexes = Indexes::new()?;
    let mut embedder = CountsWords::new("counts");
    let mut filling = indexes.filling()?;
    embed(&mut filling, &mut embedder, &[made_up::comment("comment-a", OF_ITS_FIRST_TEXT)])?;
    embedder.no_numbers_for = Some("dark");
    let dark = changed(made_up::comment("comment-a", "Seven lanterns were dark"), b"2");
    let made = filling.batch(&[dark, made_up::task("task-b", "Mend the sails")])?.embed(&mut embedder)?;
    indexes.vectors.written.take();
    filling.put(made)?;
    let (put, taken_out) = (vec!["task-b".to_owned()], vec!["comment-a".to_owned()]);
    assert_eq!(indexes.vectors.written.take(), [Written::Put(put), Written::TookOut(taken_out), Written::Prepared]);
    Ok(())
}
