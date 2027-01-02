//! What an error of the database came from, read out of its words.
//!
//! The database keeps no error of the system as one: it writes it into a sentence of its own, often into several around
//! each other, and nearly all that leaves it is of one kind. The system's number stands in the sentence all the same, and
//! is the same whatever the words around it. So an error is told by that number, and by words in the one case in which the
//! database refuses by itself and asks no system. **No other place in this crate reads what the database says.**

use std::io;

/// What an error came from, as far as somebody can do something about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reason {
    /// There is no room on the disk, or less than the database asks for before it begins.
    NoRoom,
    /// The system refused something else: a right that this process does not have, a file more than it may open, a
    /// write to a disk that can only be read.
    TheSystem,
    /// Nothing that this module knows.
    Unknown,
}

/// How the sentence begins with which the database refuses to build its graph where the disk has less room free than twice
/// what it builds from takes. It works that out by itself before it writes anything (`optimize`), so the system gives no
/// error and there is no number.
const REFUSES_TO_BUILD: &str = "Not enough space available for optimization";

/// What stands before the number of an error of the system: in its sentence, and in its debug form, which the database's
/// log of operations passes on.
const BEFORE_A_NUMBER: [&str; 2] = ["(os error ", "Os { code: "];

/// The system's numbers for more open files than it gives to all and than it gives to one process, on Linux and on macOS
/// alike. The standard library has no name for either.
const TOO_MANY_OPEN_FILES: [i32; 2] = [23, 24];

impl Reason {
    /// What an error of the database came from that says `said`.
    ///
    /// After an error of a write the database refuses each later change of what it holds, and says the first error again
    /// with its number. So those are told as the first is.
    pub fn told_by(said: &str) -> Reason {
        if said.contains(REFUSES_TO_BUILD) {
            return Reason::NoRoom;
        }
        let reasons: Vec<Reason> = systems_errors(said).map(|error| Reason::of(&error)).collect();
        // Where the database says one error within another, want of room is told before the rest.
        let told = [Reason::NoRoom, Reason::TheSystem].into_iter().find(|reason| reasons.contains(reason));
        told.unwrap_or(Reason::Unknown)
    }

    /// What an error came from that this module met by itself.
    pub fn of(error: &io::Error) -> Reason {
        match error.kind() {
            // The disk is full, or what this user may have of it is.
            io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => Reason::NoRoom,
            io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem => Reason::TheSystem,
            _ if error.raw_os_error().is_some_and(|number| TOO_MANY_OPEN_FILES.contains(&number)) => Reason::TheSystem,
            // A file that is gone, or that the disk does not give back: then something is wrong with what the index
            // holds.
            _ => Reason::Unknown,
        }
    }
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

    const DISK_IS_FULL: i32 = 28;
    const QUOTA_IS_USED_UP: i32 = if cfg!(target_os = "macos") { 69 } else { 122 };
    /// To change a file that is another's, to open one, and to write on a disk that can only be read.
    const NO_RIGHT: [i32; 3] = [1, 13, 30];
    const TOO_MANY_FILES_ARE_OPEN: [i32; 2] = [23, 24];
    /// No such file, and a disk that gives an error when it is read.
    const NOT_THE_SYSTEMS: [i32; 2] = [2, 5];

    /// Each form in which the database passes an error of the system on, around the error of this number. What stands
    /// beside the error is the database's. The error itself is written by the standard library, as it is there.
    fn as_the_database_says_it(number: i32) -> [String; 4] {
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
            // Of each change of what it holds after an error of a write.
            format!(
                "Service runtime error: Not recovered from previous error: Service runtime error: IO Error: failed to \
                 open file `a/file`: {}",
                error()
            ),
        ]
    }

    #[test]
    fn an_error_of_the_system_is_told_by_its_number_whatever_stands_around_it() {
        for (numbers, reason) in [
            (&[DISK_IS_FULL, QUOTA_IS_USED_UP][..], Reason::NoRoom),
            (&NO_RIGHT, Reason::TheSystem),
            (&TOO_MANY_FILES_ARE_OPEN, Reason::TheSystem),
            (&NOT_THE_SYSTEMS, Reason::Unknown),
        ] {
            for said in numbers.iter().flat_map(|number| as_the_database_says_it(*number)) {
                assert_eq!(Reason::told_by(&said), reason, "{said}");
            }
        }
    }

    #[test]
    fn the_databases_own_refusal_of_a_building_is_told_by_its_words() {
        let said =
            "Service runtime error: Not enough space available for optimization, needed: 9.17 MiB, available: 4.93 MiB";
        assert_eq!(Reason::told_by(said), Reason::NoRoom);
    }

    #[test]
    fn a_number_that_is_not_the_systems_tells_nothing() {
        for said in [
            "",
            "elements range 28..28 is out of bounds, file contains 28 elements",
            "a path with (os error in it",
            "Service runtime error: No version for point 28",
        ] {
            assert_eq!(Reason::told_by(said), Reason::Unknown, "{said}");
        }
    }
}
