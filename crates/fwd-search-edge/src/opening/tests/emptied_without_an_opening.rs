//! Emptying the folder of an index without opening one in it.

use super::*;
use crate::made_up::everything_in;
use std::fs;
use std::io;

/// How many bytes the files in `folder` hold.
fn takes(folder: &Path) -> io::Result<usize> {
    Ok(everything_in(folder)?.values().map(Vec::len).sum())
}

#[test]
fn what_is_left_is_the_folder_with_its_mark_and_it_opens_afterwards() -> Result<(), Box<dyn Error>> {
    let folder = MadeUpFolder::new()?;
    opened_in(folder.path())?.filled.put(&tasks(0..300))?;
    assert!(takes(folder.path())? > 1_000_000, "or there is nothing to give back");
    // The second time there is nothing left to remove.
    for _ in 0..2 {
        empty_folder(folder.path())?;
        let left: io::Result<Vec<_>> =
            fs::read_dir(folder.path())?.map(|entry| entry.map(|entry| entry.file_name())).collect();
        assert_eq!(left?, ["fwd-search-edge.mark"]);
        assert!(takes(folder.path())? < 200);
    }
    let mut opened = opened_in(folder.path())?;
    assert_eq!(opened.filled.held()?, []);
    opened.filled.put(&tasks(0..3))?;
    Ok(())
}

#[test]
fn where_no_folder_stands_none_is_made_and_an_empty_one_stays_empty() -> Result<(), Box<dyn Error>> {
    let folder = MadeUpFolder::new()?;
    empty_folder(folder.path())?;
    assert!(!folder.path().exists());
    fs::create_dir(folder.path())?;
    empty_folder(folder.path())?;
    assert_eq!(fs::read_dir(folder.path())?.count(), 0);
    Ok(())
}

#[test]
fn a_folder_without_the_mark_is_refused_and_every_byte_stays() -> Result<(), Box<dyn Error>> {
    let folder = MadeUpFolder::new()?;
    fs::create_dir_all(folder.path().join("store"))?;
    fs::write(folder.path().join("store/theirs"), "kept")?;
    let before = everything_in(folder.path())?;
    let refused = empty_folder(folder.path());
    assert!(matches!(&refused, Err(OpeningError::NotItsFolder(path)) if path == folder.path()), "{refused:?}");
    assert_eq!(everything_in(folder.path())?, before);
    Ok(())
}

#[test]
fn a_folder_that_an_open_index_holds_is_refused_until_its_last_handle_is_gone() -> Result<(), Box<dyn Error>> {
    let folder = MadeUpFolder::new()?;
    let Opened { mut filled, asked } = opened_in(folder.path())?;
    filled.put(&tasks(0..3))?;
    drop(filled);
    let before = everything_in(folder.path())?;
    let refused = empty_folder(folder.path());
    assert!(matches!(&refused, Err(OpeningError::OpenElsewhere(path)) if path == folder.path()), "{refused:?}");
    assert!(everything_in(folder.path())? == before, "a file of the store is not as it was");
    drop(asked);
    empty_folder(folder.path())?;
    Ok(())
}
