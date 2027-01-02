//! What a process leaves in the folder that was killed while it opened an index there.
//!
//! It is this test's own program, started once more for one test of it alone, and killed where the opening stands.

use super::*;
use crate::database::staged::{hold_at_next, Call, Place};
use crate::made_up::LONG_ENOUGH;
use std::env;
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Command, Stdio};

/// Names to the other process the folder that it opens, and the call to the database before which it stops.
const FOLDER: &str = "FWD_TEST_FOLDER_OF_AN_OPENING_THAT_IS_KILLED";
const STOPS_BEFORE: &str = "FWD_TEST_WHERE_AN_OPENING_IS_KILLED";

const STANDS: &str = "the opening stands";

const PLACES: [Call; 2] = [Call::Make, Call::IndexFacts];

#[test]
#[ignore = "is run by the test beside it, in a process that it kills"]
fn stands_in_an_opening_until_it_is_killed() -> Result<(), Box<dyn Error>> {
    let folder = PathBuf::from(env::var(FOLDER)?);
    let place: usize = env::var(STOPS_BEFORE)?.parse()?;
    let hold = hold_at_next(&folder, Place::Before(PLACES[place]));
    std::thread::scope(|threads| {
        threads.spawn(|| opened_in(&folder).map(drop));
        assert!(hold.is_reached_within(LONG_ENOUGH));
        println!("{STANDS}");
        std::thread::sleep(LONG_ENOUGH);
        drop(hold);
    });
    Err("nobody killed it".into())
}

#[test]
fn a_folder_in_which_an_opening_was_killed_opens_again() -> Result<(), Box<dyn Error>> {
    let in_this_program = module_path!().split_once("::").ok_or("a path within the crate")?.1;
    let its_test = format!("{in_this_program}::stands_in_an_opening_until_it_is_killed");
    for (place, stops_before) in PLACES.iter().enumerate() {
        // No folder stands there yet, so nothing in it is of an earlier opening, not even its mark.
        let folder = MadeUpFolder::new()?;
        let mut other = Command::new(env::current_exe()?)
            .args(["--exact", &its_test, "--ignored", "--nocapture"])
            .env(FOLDER, folder.path())
            .env(STOPS_BEFORE, place.to_string())
            .stdout(Stdio::piped())
            .spawn()?;
        let says = other.stdout.take().ok_or("its output is read here")?;
        let it_stands = BufReader::new(says).lines().map_while(Result::ok).any(|line| line.contains(STANDS));
        let is_refused = matches!(opened_in(folder.path()), Err(OpeningError::OpenElsewhere(_)));
        other.kill()?;
        other.wait()?;
        assert!(it_stands && is_refused, "it was to stand before {stops_before:?}");

        let mut opened = opened_in(folder.path())?;
        assert_eq!(opened.filled.held()?, [], "killed before {stops_before:?}");
        opened.filled.put(&tasks(0..3))?;
    }
    Ok(())
}
