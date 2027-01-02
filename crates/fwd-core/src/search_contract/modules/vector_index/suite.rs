//! One suite of tests for every vector index: what the contract asks of it, told by its calls alone.
//!
//! A crate that has a vector index lends each scenario one that is new and empty, so a scenario knows nothing of
//! folders, of handles or of how an index is opened. The crate writes a function that lends, or two, and one
//! line, which gives it a test of its own for each scenario, by the scenario's name:
//!
//! ```text
//! fn filled(made_by: &Fingerprint, scenario: &mut dyn FnMut(&mut dyn FillVectorIndex)) { … }
//! fn asked(made_by: &Fingerprint, scenario: &mut dyn FnMut(&mut dyn FillVectorIndex, &dyn NearestVectors)) { … }
//! fwd_core::vector_index_suite!(filling: filled, asking: asked);
//! ```
//!
//! Either half can be run by itself, with `filling: filled` or `asking: asked` alone. What only keeps vectors, and
//! may not be asked for the nearest, runs the filling half. A crate that runs the suite for two indexes writes
//! each line in a module of its own.
//!
//! These things of the contract it cannot ask, and each module tests or counts them itself:
//!
//! - how an index is opened, since that is no call of the contract, and so neither what becomes of an older
//!   layout nor of another model's vectors;
//! - that one process fills it;
//! - what stays after it is closed;
//! - that no search sees what a call which failed left half done;
//! - that a vector which cannot be read is told from one that is not held;
//! - how many vectors a search compared;
//! - how many of the true nearest a walk finds in a set of 256 or more.
//!
//! It is behind the feature `test-support`, which a crate turns on for its tests alone.

pub mod asking;
pub mod filling;

use super::{FillVectorIndex, NearestVectors, RecordVector, VectorFacts, VectorIndexError};
use crate::search_contract::bounds::SearchedKind;
use crate::search_contract::modules::embedded_text::TextHash;
use crate::search_contract::modules::embedder::Fingerprint;
use crate::search_contract::modules::vector::Vector;
use std::error::Error;

/// What a crate gives the filling half: it makes an index that is new and empty for this fingerprint, and lends
/// it, once.
pub type LendsFilled<'a> = &'a dyn Fn(&Fingerprint, &mut dyn FnMut(&mut dyn FillVectorIndex));

/// The same for the asking half: the index as it is filled, and as it is asked.
pub type LendsAsked<'a> = &'a dyn Fn(&Fingerprint, &mut dyn FnMut(&mut dyn FillVectorIndex, &dyn NearestVectors));

/// What a scenario comes to. Where the index does not do what the contract says it panics, and an error is one
/// that the index gave where none is due.
pub type Checked = Result<(), Box<dyn Error>>;

/// Writes a test for each scenario of the suite, which runs it on the index that is lent
/// (`search_contract::modules::vector_index::suite`). This is the one list of the scenarios, so one that is added here
/// runs in every crate that has the line.
#[macro_export]
macro_rules! vector_index_suite {
    (@each $half:ident of $lends:path: $($scenario:ident,)+) => {
        $(
            #[test]
            fn $scenario() -> $crate::search_contract::modules::vector_index::suite::Checked {
                $crate::search_contract::modules::vector_index::suite::$half::$scenario(&$lends)
            }
        )+
    };
    (filling: $filled:path, asking: $asked:path) => {
        $crate::vector_index_suite!(filling: $filled);
        $crate::vector_index_suite!(asking: $asked);
    };
    (filling: $filled:path) => {
        $crate::vector_index_suite!(@each filling of $filled:
            a_new_one_holds_nothing_and_says_whose_vectors_it_is_for,
            what_is_put_is_held_with_its_facts_whether_or_not_it_has_a_vector,
            a_record_that_is_put_again_is_held_once_as_it_was_put_last,
            a_change_of_facts_leaves_the_hash_and_does_nothing_for_a_record_that_is_not_held,
            what_is_taken_out_is_held_no_more_and_a_record_that_is_not_held_is_passed_over,
            a_long_list_is_put_in_one_call_and_taken_out_in_one_call,
            it_may_be_prepared_while_it_is_empty_and_again_with_nothing_written_between,
        );
    };
    (asking: $asked:path) => {
        $crate::vector_index_suite!(@each asking of $asked:
            the_nearest_of_a_set_that_is_compared_whole_come_in_their_true_order,
            a_record_without_a_vector_is_in_no_list_and_is_not_counted_in_reach,
            no_more_come_than_were_asked_for,
            what_is_left_out_does_not_come_and_the_ranks_have_no_gap,
            a_change_of_facts_moves_a_record_into_reach_and_out_of_it_at_once,
            what_is_taken_out_is_found_no_more_at_once,
            a_record_that_is_put_again_is_found_once_and_by_its_new_vector,
            the_vectors_of_another_model_are_not_compared_with_its_own,
            the_vector_of_a_record_is_the_one_that_was_put,
            the_numbers_that_are_read_back_are_those_that_were_put_to_the_last_bit,
            what_was_just_put_is_found_or_its_state_and_an_ask_give_one_reason_why_not,
            of_a_large_set_every_candidate_is_within_the_bounds_and_the_set_is_counted_exactly,
        );
    };
}

/// The two projects of the made-up records.
const HERE: &str = "project-a";
const ELSEWHERE: &str = "project-b";

/// How many numbers a made-up vector has.
const NUMBERS: usize = 8;

/// The fingerprint that every scenario has its index made for.
fn made_by() -> Fingerprint {
    Fingerprint::of_model("made-up", "1", NUMBERS)
}

/// The vector that stands `steps` away from the one at 0 steps. The more steps it is, up to a thousand, the less
/// alike the two are.
fn steps_away(steps: u16) -> Result<Vector, Box<dyn Error>> {
    let (across, along) = (f32::from(steps) * 0.0025).sin_cos();
    let numbers = (0..NUMBERS).map(|place| if place % 2 == 0 { along } else { across });
    Ok(Vector::of(numbers.collect())?.ok_or("numbers that are not all nothing give a vector")?)
}

/// A record as it is put, whose vector is `steps` away, with a hash that is this record's own for these steps.
fn row(record: &str, project: &str, kind: SearchedKind, steps: u16) -> Result<RecordVector, Box<dyn Error>> {
    Ok(RecordVector { vector: Some(steps_away(steps)?), ..without_a_vector(record, project, kind, steps) })
}

/// A record whose text gives no vector, as it is put. `text` tells its hash from that of another text.
fn without_a_vector(record: &str, project: &str, kind: SearchedKind, text: u16) -> RecordVector {
    let mut hash = [7; 32];
    hash[..2].copy_from_slice(&text.to_be_bytes());
    let (record, project) = (record.to_owned(), project.to_owned());
    RecordVector { facts: VectorFacts { record, text_hash: TextHash(hash), project, kind }, vector: None }
}

/// Everything that `index` holds, by id.
fn held(index: &dyn FillVectorIndex) -> Result<Vec<VectorFacts>, VectorIndexError> {
    let mut held = index.held()?;
    held.sort_by(|a, b| a.record.cmp(&b.record));
    Ok(held)
}

/// Runs a scenario of the filling half on the index that `lends` makes, and fails when it lends none: a crate
/// that lends none would pass the suite with no index at all.
fn on_the_filled(
    lends: LendsFilled<'_>,
    mut scenario: impl FnMut(&Fingerprint, &mut dyn FillVectorIndex) -> Checked,
) -> Checked {
    let (made_by, mut checked) = (made_by(), None);
    lends(&made_by, &mut |index| lent_once(&mut checked, scenario(&made_by, index)));
    checked.expect(NONE_LENT)
}

/// The same for the asking half.
fn on_the_asked(
    lends: LendsAsked<'_>,
    mut scenario: impl FnMut(&Fingerprint, &mut dyn FillVectorIndex, &dyn NearestVectors) -> Checked,
) -> Checked {
    let (made_by, mut checked) = (made_by(), None);
    lends(&made_by, &mut |index, asks| lent_once(&mut checked, scenario(&made_by, index, asks)));
    checked.expect(NONE_LENT)
}

const NONE_LENT: &str = "no vector index was lent, so nothing was checked";

/// Keeps what a scenario came to. A second index would hide what came of the first.
fn lent_once(checked: &mut Option<Checked>, came_to: Checked) {
    assert!(checked.replace(came_to).is_none(), "one vector index is lent for each scenario");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[should_panic(expected = "no vector index was lent")]
    fn the_filling_half_fails_where_no_index_is_lent() {
        let _ = on_the_filled(&|_, _| {}, |_, _| Ok(()));
    }

    #[test]
    #[should_panic(expected = "no vector index was lent")]
    fn the_asking_half_fails_where_no_index_is_lent() {
        let _ = on_the_asked(&|_, _| {}, |_, _, _| Ok(()));
    }

    #[test]
    #[should_panic(expected = "one vector index is lent for each scenario")]
    fn a_scenario_fails_where_a_second_index_is_lent() {
        let mut checked = None;
        lent_once(&mut checked, Ok(()));
        lent_once(&mut checked, Ok(()));
    }

    #[test]
    fn the_more_steps_a_made_up_vector_is_away_the_less_alike_it_is() -> Checked {
        let from = steps_away(0)?;
        let likeness: Vec<f32> =
            (0..1_000).map(|steps| Ok(steps_away(steps)?.likeness(&from))).collect::<Result<_, Box<dyn Error>>>()?;
        assert!(likeness.windows(2).all(|pair| pair[0] > pair[1]));
        Ok(())
    }
}
