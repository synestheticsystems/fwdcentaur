//! That an opening which fails costs no folder: what stands in it then, and that it opens once nothing is in the way.

use super::*;
use crate::made_up::everything_in;
use std::fs;
use std::path::Path;

/// The folder of an index that holds three tasks and is closed.
fn filled_and_closed() -> Result<MadeUpFolder, Box<dyn Error>> {
    let folder = MadeUpFolder::new()?;
    opened_in(folder.path())?.filled.put(&tasks(0..3))?;
    Ok(folder)
}

fn refused(folder: &Path) -> Result<OpeningError, Box<dyn Error>> {
    Ok(opened_in(folder).err().ok_or("it opened")?)
}

fn opens(folder: &Path) -> Result<(), Box<dyn Error>> {
    let mut opened = opened_in(folder)?;
    opened.filled.put(&tasks(0..3))?;
    assert_eq!(opened.filled.held()?.len(), 3);
    Ok(())
}

#[cfg(unix)]
#[test]
fn a_folder_that_this_process_has_no_right_to_stays_as_it_is() -> Result<(), Box<dyn Error>> {
    use std::os::unix::fs::PermissionsExt;
    let folder = filled_and_closed()?;
    let before = everything_in(folder.path())?;
    let has_the_rights = |mode| fs::set_permissions(folder.path(), fs::Permissions::from_mode(mode));
    // It may read what is there and change nothing, or read the names alone and not look at the mark, or not even that.
    for mode in [0o500, 0o400, 0o000] {
        has_the_rights(mode)?;
        let error = refused(folder.path());
        has_the_rights(0o700)?;
        let error = error?;
        assert!(matches!(error, OpeningError::RefusedByTheSystem { .. }), "{error:?}");
        assert_eq!(error.whose_doing(), WhoseDoing::TheSystems);
        assert!(everything_in(folder.path())? == before, "{mode:o}: a file of the store is not as it was");
    }
    opens(folder.path())
}

#[test]
fn a_folder_that_is_open_already_stays_as_it_is() -> Result<(), Box<dyn Error>> {
    let folder = MadeUpFolder::new()?;
    let mut opened = opened_in(folder.path())?;
    opened.filled.put(&tasks(0..3))?;
    let before = everything_in(folder.path())?;
    let error = refused(folder.path())?;
    assert!(matches!(error, OpeningError::OpenElsewhere(_)), "{error:?}");
    assert_eq!(error.whose_doing(), WhoseDoing::TheCallers);
    assert!(everything_in(folder.path())? == before, "a file of the store is not as it was");
    drop(opened);
    opens(folder.path())
}

/// The folder holds its mark alone as the store is made, and the new store besides as that indexes its facts.
#[cfg(debug_assertions)]
#[test]
fn a_folder_whose_store_could_not_be_made_opens_the_next_time() -> Result<(), Box<dyn Error>> {
    use crate::database::staged::{at_next, Call, Happens, Place};
    use fwd_core::search_contract::modules::vector_index::VectorIndexError;
    let (failed, no_room, refused_by_the_system) =
        ("", ", since there is no room for it on the disk", ", since the system refused it");
    for (happens, whose_doing, says_why) in [
        (Happens::Fails, WhoseDoing::Unknown, failed),
        (Happens::Panics, WhoseDoing::Unknown, failed),
        (Happens::FindsNoRoom, WhoseDoing::TheSystems, no_room),
        (Happens::HasNoRight, WhoseDoing::TheSystems, refused_by_the_system),
    ] {
        let folder = filled_and_closed()?;
        for call in [Call::Make, Call::IndexFacts] {
            at_next(folder.path(), Place::Before(call), happens);
            let error = refused(folder.path())?;
            assert_eq!(error.whose_doing(), whose_doing, "{happens:?} at {call:?}: {error:?}");
            let error = VectorIndexError::from(error);
            let is_the_case_it_says = match &error {
                VectorIndexError::NoRoom { .. } => says_why == no_room,
                VectorIndexError::RefusedByTheSystem { .. } => says_why == refused_by_the_system,
                _ => says_why == failed,
            };
            assert!(is_the_case_it_says, "{happens:?} at {call:?}: {error:?}");
            assert_eq!(error.to_string(), format!("the vector index could not be made{says_why}"));
            opens(folder.path())?;
        }
    }
    Ok(())
}
