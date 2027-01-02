use super::*;
use crate::made_up::everything_in;
use crate::opening::WhoseDoing;
use std::collections::BTreeMap;
use std::error::Error;

fn taken(folder: &Path) -> Result<Folder, OpeningError> {
    Folder::emptied(folder)?.marked()
}

/// Whether a folder holds a mark that says this and nothing else, not even an empty folder.
fn holds_only_a_mark(folder: &Path, that_says: &[u8]) -> io::Result<bool> {
    let mark = BTreeMap::from([(folder.join(MARK), that_says.to_owned())]);
    Ok(everything_in(folder)? == mark && fs::read_dir(folder)?.count() == 1)
}

fn is_marked_and_empty(folder: &Path) -> io::Result<bool> {
    holds_only_a_mark(folder, MARK_SAYS.as_bytes())
}

#[test]
fn a_folder_that_is_not_there_or_is_empty_is_taken_and_marked() -> Result<(), Box<dyn Error>> {
    let place = tempfile::tempdir()?;
    let empty = place.path().join("empty");
    fs::create_dir(&empty)?;
    for path in [empty, place.path().join("not/there/yet")] {
        let folder = taken(&path)?;
        assert!(is_marked_and_empty(&path)?);
        assert_eq!(folder.path(), path);
    }
    Ok(())
}

#[test]
fn a_folder_with_its_mark_is_emptied_of_all_else_and_the_mark_stays_whatever_it_says() -> Result<(), Box<dyn Error>> {
    let cut_short = &MARK_SAYS.as_bytes()[..10];
    for mark in [MARK_SAYS.as_bytes(), cut_short, b"", &[0xff, 0xfe, 0x00], b"layout 2\nsomething new\n"] {
        let place = tempfile::tempdir()?;
        let path = place.path().join("index");
        drop(taken(&path)?);
        fs::write(path.join(MARK), mark)?;
        // The store, and what only a newer build would know.
        for folder in [STORE, "newer"] {
            fs::create_dir_all(path.join(folder).join("deeper"))?;
            fs::write(path.join(folder).join("deeper/a file"), "of an earlier run")?;
        }
        fs::write(path.join("another file"), "of a newer build")?;
        taken(&path)?;
        assert!(holds_only_a_mark(&path, mark)?, "{:?}", everything_in(&path)?);
    }
    Ok(())
}

/// Which of its entries a folder gives first is the system's to say, so what stops the emptying has one name after
/// another.
#[cfg(unix)]
#[test]
fn an_emptying_that_stops_half_way_leaves_the_mark_by_which_the_next_goes_on() -> Result<(), Box<dyn Error>> {
    use std::os::unix::fs::PermissionsExt;
    for stops_it in ["a", "b", "c", "d", "e", "f", "g", "h"] {
        let place = tempfile::tempdir()?;
        let path = place.path().join("index");
        drop(taken(&path)?);
        fs::create_dir(path.join(STORE))?;
        fs::write(path.join("a file"), "of an earlier run")?;
        let stops_it = path.join(stops_it);
        fs::create_dir(&stops_it)?;
        fs::write(stops_it.join("stays"), "since its folder cannot be changed")?;
        fs::set_permissions(&stops_it, fs::Permissions::from_mode(0o500))?;
        let stopped = taken(&path);
        fs::set_permissions(&stops_it, fs::Permissions::from_mode(0o700))?;
        assert!(matches!(stopped, Err(OpeningError::RefusedByTheSystem { .. })), "{stopped:?}");
        taken(&path)?;
        assert!(is_marked_and_empty(&path)?, "{:?}", everything_in(&path)?);
    }
    Ok(())
}

#[cfg(unix)]
#[test]
fn of_a_link_in_its_folder_the_link_is_removed_and_not_what_it_leads_to() -> Result<(), Box<dyn Error>> {
    let place = tempfile::tempdir()?;
    let (path, theirs) = (place.path().join("index"), place.path().join("theirs"));
    fs::create_dir(&theirs)?;
    fs::write(theirs.join("a file"), "kept")?;
    drop(taken(&path)?);
    std::os::unix::fs::symlink(&theirs, path.join(STORE))?;
    taken(&path)?;
    assert!(is_marked_and_empty(&path)?);
    assert_eq!(fs::read_to_string(theirs.join("a file"))?, "kept");
    Ok(())
}

#[test]
fn a_folder_that_holds_something_and_has_no_mark_is_refused_and_every_byte_stays() -> Result<(), Box<dyn Error>> {
    type Puts = fn(&Path) -> io::Result<()>;
    let held: [Puts; 5] = [
        |folder| fs::write(folder.join("a file"), "kept"),
        // What an opening that went on would empty.
        |folder| fs::create_dir(folder.join(STORE)).and_then(|()| fs::write(folder.join("store/theirs"), "kept")),
        |folder| fs::write(folder.join("mark"), MARK_SAYS),
        // On a disk that takes `A` and `a` for the same, the mark's path leads to this one.
        |folder| fs::write(folder.join(MARK.to_uppercase()), "kept"),
        // No file, and so not the mark.
        |folder| fs::create_dir(folder.join(MARK)).and_then(|()| fs::write(folder.join(MARK).join("a"), "kept")),
    ];
    for put in held {
        let place = tempfile::tempdir()?;
        let folder = place.path().join("folder");
        fs::create_dir(&folder)?;
        put(&folder)?;
        let before = everything_in(&folder)?;
        let refused = taken(&folder);
        assert!(matches!(&refused, Err(OpeningError::NotItsFolder(path)) if *path == folder), "{refused:?}");
        assert_eq!(everything_in(&folder)?, before);
    }
    Ok(())
}

/// It leads to the folder of an index that is open, or to one that is closed or empty, or nowhere.
#[cfg(unix)]
#[test]
fn a_link_in_the_place_of_the_folder_is_refused_and_what_it_leads_to_stays_as_it_is() -> Result<(), Box<dyn Error>> {
    let place = tempfile::tempdir()?;
    let [open, closed, empty, nowhere] = ["open", "closed", "empty", "nowhere"].map(|name| place.path().join(name));
    let is_open = taken(&open)?;
    drop(taken(&closed)?);
    fs::create_dir(&empty)?;
    for path in [&open, &closed] {
        fs::create_dir(path.join(STORE))?;
        fs::write(path.join(STORE).join("a file"), "kept")?;
    }
    let hold = || [&open, &closed, &empty].into_iter().map(|path| everything_in(path)).collect::<io::Result<Vec<_>>>();
    let before = hold()?;
    for leads_to in [&open, &closed, &empty, &nowhere] {
        let link = place.path().join("link");
        std::os::unix::fs::symlink(leads_to, &link)?;
        // With a slash at its end the system itself would follow it.
        for path in [link.clone(), link.join("")] {
            let refused = Folder::emptied(&path).and_then(Folder::marked);
            assert!(matches!(&refused, Err(OpeningError::NotItsFolder(path)) if *path == link), "{refused:?}");
        }
        assert_eq!(hold()?, before, "{}", leads_to.display());
        fs::remove_file(&link)?;
    }
    assert!(!nowhere.exists());
    drop(is_open);
    Ok(())
}

#[cfg(unix)]
#[test]
fn a_folder_has_one_lock_by_whichever_link_above_it_it_is_named() -> Result<(), Box<dyn Error>> {
    let place = tempfile::tempdir()?;
    let (above, link) = (place.path().join("above"), place.path().join("link"));
    fs::create_dir(&above)?;
    std::os::unix::fs::symlink(&above, &link)?;
    let first = taken(&link.join("index"))?;
    for path in [above.join("index"), link.join("index")] {
        let refused = taken(&path);
        assert!(matches!(refused, Err(OpeningError::OpenElsewhere(_))), "{refused:?}");
    }
    drop(first);
    taken(&above.join("index"))?;
    Ok(())
}

/// Its other name may be that of a file which somebody keeps.
#[test]
fn a_mark_that_stands_is_not_written_over() -> Result<(), Box<dyn Error>> {
    let place = tempfile::tempdir()?;
    let (path, theirs) = (place.path().join("index"), place.path().join("theirs"));
    fs::create_dir(&path)?;
    fs::write(&theirs, "kept")?;
    fs::hard_link(&theirs, path.join(MARK))?;
    taken(&path)?;
    assert_eq!(fs::read_to_string(&theirs)?, "kept");
    Ok(())
}

#[test]
fn a_folder_is_taken_once_at_a_time_and_a_refusal_leaves_it_as_it_is() -> Result<(), Box<dyn Error>> {
    let place = tempfile::tempdir()?;
    let path = place.path().join("index");
    let first = taken(&path)?;
    fs::create_dir(first.of_the_store())?;
    fs::write(first.of_the_store().join("a file"), "in use")?;
    let before = everything_in(&path)?;
    let refused = taken(&path);
    assert!(matches!(refused, Err(OpeningError::OpenElsewhere(_))), "{refused:?}");
    assert_eq!(everything_in(&path)?, before);
    drop(first);
    taken(&path)?;
    Ok(())
}

#[test]
fn a_path_that_is_a_file_or_names_no_folder_is_the_callers_mistake() -> Result<(), Box<dyn Error>> {
    let place = tempfile::tempdir()?;
    let file = place.path().join("a file");
    fs::write(&file, "kept")?;
    let refused = taken(&file).err().ok_or("a file was taken for a folder")?;
    assert!(matches!(refused, OpeningError::NotItsFolder(_)), "{refused:?}");
    assert_eq!((refused.whose_doing(), fs::read_to_string(&file)?), (WhoseDoing::TheCallers, "kept".to_owned()));
    let refused = taken(&place.path().join("..")).err().ok_or("a path without a name was taken")?;
    assert!(matches!(refused, OpeningError::NamesNoFolder(_)), "{refused:?}");
    assert_eq!(refused.whose_doing(), WhoseDoing::TheCallers);
    Ok(())
}

#[test]
fn what_keeps_the_folder_from_being_emptied_is_told_by_the_systems_number() {
    let number = io::Error::from_raw_os_error;
    for (cause, whose_doing, says) in [
        (number(28), WhoseDoing::TheSystems, "could not be emptied, since there is no room for it on the disk"),
        (number(30), WhoseDoing::TheSystems, "could not be emptied, since the system refused it"),
        (io::Error::other("nobody knows"), WhoseDoing::Unknown, "could not be emptied"),
    ] {
        let error = failed(Path::new("index"), "could not be emptied", cause);
        assert_eq!(
            (error.whose_doing(), error.to_string()),
            (whose_doing, format!("the vector index in index {says}"))
        );
    }
}
