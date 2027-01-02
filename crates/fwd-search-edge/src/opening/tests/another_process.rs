//! A second process that opens the folder of an index which is open in this one.
//!
//! It is this test's own program, started once more for one test of it alone, which ends by itself.

use super::*;
use crate::database::staged::{hold_at_next, Place};
use crate::made_up::everything_in;
use fwd_core::search_contract::modules::vector_index::NearestVectors;
use std::env;
use std::process::Command;

/// Names the folder to the other process.
const FOLDER: &str = "FWD_TEST_FOLDER_OF_AN_OPEN_VECTOR_INDEX";

const REFUSED: &str = "the other process was refused";

#[test]
#[ignore = "is run by the test beside it, in a process of its own"]
fn is_refused_a_folder_that_is_open() -> Result<(), Box<dyn Error>> {
    let folder = std::path::PathBuf::from(env::var(FOLDER)?);
    match opened_in(&folder) {
        Err(OpeningError::OpenElsewhere(path)) if path == folder => {}
        Err(other) => return Err(other.into()),
        Ok(_) => return Err("it opened a folder that is open".into()),
    }
    let refused = empty_folder(&folder);
    assert!(matches!(refused, Err(OpeningError::OpenElsewhere(_))), "{refused:?}");
    println!("{REFUSED}");
    Ok(())
}

#[test]
fn a_second_process_is_refused_during_a_building_and_every_file_stays_as_it_is() -> Result<(), Box<dyn Error>> {
    let folder = MadeUpFolder::new()?;
    let Opened { mut filled, asked } = opened_in(folder.path())?;
    filled.put(&tasks(0..300))?;
    std::thread::scope(|threads| -> Result<(), Box<dyn Error>> {
        let hold = hold_at_next(folder.path(), Place::Built);
        let building = threads.spawn(|| filled.prepare());
        assert!(hold.is_reached_within(std::time::Duration::from_secs(60)));
        let before = everything_in(folder.path())?;

        let in_this_program = module_path!().split_once("::").ok_or("a path within the crate")?.1;
        let its_test = format!("{in_this_program}::is_refused_a_folder_that_is_open");
        let mut other = Command::new(env::current_exe()?);
        let other = other.args(["--exact", &its_test, "--ignored", "--nocapture"]).env(FOLDER, folder.path());
        let other = other.output()?;
        let said = String::from_utf8_lossy(&other.stdout);
        assert!(other.status.success() && said.contains(REFUSED), "{said}{}", String::from_utf8_lossy(&other.stderr));

        // Compared by whether they are the same, since a store says nothing when printed.
        assert!(everything_in(folder.path())? == before, "a file of the store is not as it was");
        drop(hold);
        building.join().map_err(|_| "a building does not panic")??;
        Ok(())
    })?;
    assert_eq!((asked.state()?.not_ready, filled.held()?.len()), (None, 300));
    Ok(())
}
