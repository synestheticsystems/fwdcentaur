//! What the system really refuses, as the database meets it while an index is open.

use super::*;
use crate::made_up::everything_in;
use fwd_core::search_contract::modules::vector_index::VectorIndexError;
use std::env;
use std::fs::{self, File, Permissions};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Names the folder to the other process.
const FOLDER: &str = "FWD_TEST_FOLDER_FOR_A_VECTOR_INDEX";

/// More than the test's program and an index need, and few enough to be used up at once.
const OPEN_FILES: usize = 256;

fn is_refused<T>(came_to: Result<T, impl Into<VectorIndexError>>, number: &str) -> Result<(), Box<dyn Error>> {
    match came_to.map_err(Into::into) {
        Err(VectorIndexError::RefusedByTheSystem { cause, .. }) if cause.to_string().contains(number) => Ok(()),
        Err(other) => Err(format!("it was not refused, but came to {other:?}").into()),
        Ok(_) => Err("nothing was refused".into()),
    }
}

/// An index that is due to be built.
fn with_three_hundred_tasks(folder: &Path) -> Result<Opened, Box<dyn Error>> {
    let mut opened = opened_in(folder)?;
    opened.filled.put(&tasks(0..300))?;
    Ok(opened)
}

/// Gives the folders of a store these rights, and leaves its files as they are.
fn give_the_rights(folder: &Path, mode: u32) -> std::io::Result<()> {
    fs::set_permissions(folder, Permissions::from_mode(mode))?;
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        if path.is_dir() {
            give_the_rights(&path, mode)?;
        }
    }
    Ok(())
}

#[test]
fn a_building_without_the_right_to_write_is_refused_and_another_index_is_built_once_it_has_it(
) -> Result<(), Box<dyn Error>> {
    let folder = MadeUpFolder::new()?;
    let mut filled = with_three_hundred_tasks(folder.path())?.filled;
    give_the_rights(folder.path(), 0o500)?;
    let came_to = filled.prepare();
    give_the_rights(folder.path(), 0o700)?;
    is_refused(came_to, "(os error 13)")?;
    drop(filled);
    with_three_hundred_tasks(folder.path())?.filled.prepare()?;
    Ok(())
}

/// As many files as this process may still open.
fn all_open_files() -> Vec<File> {
    std::iter::from_fn(|| File::open("/dev/null").ok()).take(OPEN_FILES).collect()
}

#[test]
#[ignore = "is run by the test beside it, in a process of its own that may open few files"]
fn finds_too_many_files_open() -> Result<(), Box<dyn Error>> {
    let folder = PathBuf::from(env::var(FOLDER)?);
    let mut opened = with_three_hundred_tasks(&folder)?;
    let all = all_open_files();
    assert!(all.len() < OPEN_FILES, "this process may open more");
    is_refused(opened.filled.prepare(), "(os error 24)")?;
    drop(all);
    drop(opened);
    with_three_hundred_tasks(&folder)?.filled.prepare()?;

    let before = everything_in(&folder)?;
    let all = all_open_files();
    let came_to = opened_in(&folder);
    drop(all);
    assert!(matches!(&came_to, Err(error) if error.whose_doing() == WhoseDoing::TheSystems));
    let cause = came_to.err().and_then(|error| error.source().map(|cause| cause.to_string()));
    assert!(cause.is_some_and(|cause| cause.contains("(os error 24)")));
    assert!(everything_in(&folder)? == before, "a file of the store is not as it was");
    println!("both were refused");
    Ok(())
}

/// The system counts the open files of a process, so this is one of its own, which a shell starts with a lower limit.
#[test]
fn a_building_and_an_opening_that_find_too_many_files_open_are_refused() -> Result<(), Box<dyn Error>> {
    let folder = MadeUpFolder::new()?;
    let in_this_program = module_path!().split_once("::").ok_or("a path within the crate")?.1;
    let its_test = format!("{in_this_program}::finds_too_many_files_open");
    let other = Command::new("sh")
        .args(["-c", &format!("ulimit -n {OPEN_FILES} && exec \"$0\" \"$@\"")])
        .arg(env::current_exe()?)
        .args(["--exact", &its_test, "--ignored", "--nocapture"])
        .env(FOLDER, folder.path())
        .output()?;
    let said = String::from_utf8_lossy(&other.stdout);
    let complains = String::from_utf8_lossy(&other.stderr);
    assert!(other.status.success() && said.contains("both were refused"), "{said}{complains}");
    Ok(())
}
