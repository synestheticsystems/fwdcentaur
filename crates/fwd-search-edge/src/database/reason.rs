//! What an error of the database came from, read out of its words.
//!
//! The database keeps no error of the system as one: it writes it into a sentence of its own, often into several around
//! each other, and nearly all that leaves it is of one kind. The system's number stands in the sentence all the same,
//! and is the same whatever the words around it. So an error is told by that number, and by words in the one case in
//! which the database refuses by itself and asks no system. **No other place in this crate reads what the database
//! says.**

use fwd_core::search_contract::modules::vector_index::NotGiven;
use std::io;

/// How the sentence begins with which the database refuses to build its graph where the disk has less room free than
/// twice what it builds from takes. It works that out by itself before it writes anything (`optimize`), so the system
/// gives no error and there is no number. A test on a small volume has the database say it
/// (`opening/tests/on_a_small_volume.rs`).
const REFUSES_TO_BUILD: &str = "Not enough space available for optimization";

/// What stands before the number of an error of the system: in its sentence, and in its debug form, which the
/// database's log of operations passes on.
const BEFORE_A_NUMBER: [&str; 2] = ["(os error ", "Os { code: "];

/// What the system did not give, where an error of the database says so in `said`.
pub(crate) fn not_given(said: &str) -> Option<NotGiven> {
    if said.contains(REFUSES_TO_BUILD) {
        return Some(NotGiven::Room);
    }
    let not_given: Vec<NotGiven> = systems_errors(said).filter_map(|error| NotGiven::by(&error)).collect();
    // Where the database says one error within another, want of room is told before the rest.
    [NotGiven::Room, NotGiven::SomethingElse].into_iter().find(|one| not_given.contains(one))
}

/// The errors of the system whose numbers stand in `said`.
fn systems_errors(said: &str) -> impl Iterator<Item = io::Error> + '_ {
    let after_each = BEFORE_A_NUMBER.into_iter().flat_map(|before| said.split(before).skip(1));
    let number = |after: &str| after.split(|next: char| !next.is_ascii_digit()).next()?.parse().ok();
    after_each.filter_map(number).map(io::Error::from_raw_os_error)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each form in which the database passes an error of the system on, around the error of this number. What stands
    /// beside the error is the database's. The error itself is written by the standard library, as it is there.
    fn as_the_database_says_it(number: i32) -> [String; 3] {
        let error = || io::Error::from_raw_os_error(number);
        [
            // Of a write, and of a file that is opened to be written.
            format!(
                "Service runtime error: Failed to flush segment state: Service runtime error: IO Error: {}",
                error()
            ),
            // With the file's path after it.
            format!(
                "Service runtime error: Failed to save structure on disk with error: {} at path \"a/file\"",
                error()
            ),
            // Of the log of operations, when it is cut after a flush.
            format!(
                "Service runtime error: WAL ack failed: Can't truncate WAL: failed to write first-index file: {:?}",
                error()
            ),
        ]
    }

    #[test]
    fn an_error_of_the_system_is_told_by_its_number_whatever_stands_around_it() {
        // A disk that is full, a right that is not given, and a file that is gone.
        for (number, expected) in [(28, Some(NotGiven::Room)), (13, Some(NotGiven::SomethingElse)), (2, None)] {
            for said in as_the_database_says_it(number) {
                assert_eq!(not_given(&said), expected, "{said}");
            }
        }
    }

    #[test]
    fn the_databases_own_refusal_of_a_building_is_told_by_its_words() {
        let said =
            "Service runtime error: Not enough space available for optimization, needed: 9.17 MiB, available: 4.93 MiB";
        assert_eq!(not_given(said), Some(NotGiven::Room));
    }

    #[test]
    fn a_number_that_is_not_the_systems_tells_nothing() {
        for said in [
            "",
            "elements range 28..28 is out of bounds, file contains 28 elements",
            "a path with (os error in it",
            "Service runtime error: No version for point 28",
        ] {
            assert_eq!(not_given(said), None, "{said}");
        }
    }
}
