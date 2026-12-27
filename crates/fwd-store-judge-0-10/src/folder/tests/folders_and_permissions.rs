//! That the new folder has the old one's folders, and everything in it the permissions of what it comes of.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use super::{refused_after, ANCHORS, CHECKOUTS};
use crate::findings::Check;
use crate::folder::{FolderError, NEW_STORE, OLD_STORE};
use crate::test_stores::pair_of_folders::PairOfFolders;

/// The project's folder that holds the list of `CHECKOUTS`.
const A_PROJECT: &str = "projects/6f1c2a90-3b5d-4c7e-8a21-0d9e4b7c5f13";

/// Gives the group leave to read what it could not, or takes it away. Which of the two depends on how the fixture was
/// checked out, so the tests say of no mode what it is.
fn change_permissions(path: &Path) {
    let mode = fs::metadata(path).unwrap().permissions().mode();
    fs::set_permissions(path, fs::Permissions::from_mode(mode ^ 0o040)).unwrap();
}

#[test]
fn a_folder_that_only_one_of_the_two_has_is_a_fault_though_it_is_empty() {
    let made_in_the_old = |name: &str| {
        let pair = PairOfFolders::copied();
        fs::create_dir(pair.old.join(name)).unwrap();
        pair.faults()
    };
    let made_in_the_new = |name: &str| {
        let pair = PairOfFolders::copied();
        fs::create_dir(pair.new.join(name)).unwrap();
        pair.faults()
    };
    assert_eq!(made_in_the_old("projects/empty"), [Check::FolderMissing].into());
    assert_eq!(made_in_the_new("empty"), [Check::FolderAdded].into());
    assert_eq!(made_in_the_new(ANCHORS), [Check::FolderAdded].into(), "in the place of a file that is not carried");
}

#[test]
fn a_projects_folder_that_held_its_anchors_alone_is_carried_though_it_is_empty_then() {
    let pair = PairOfFolders::copied();
    for folder in [&pair.old, &pair.new] {
        fs::remove_file(folder.join(CHECKOUTS)).unwrap();
    }
    assert_eq!(pair.faults(), [].into());
    fs::remove_dir(pair.new.join(A_PROJECT)).unwrap();
    assert_eq!(pair.faults(), [Check::FolderMissing].into());
}

#[test]
fn what_does_not_have_the_permissions_of_what_it_comes_of_is_a_fault() {
    for path in ["daemon.toml", CHECKOUTS, OLD_STORE, NEW_STORE, A_PROJECT] {
        let pair = PairOfFolders::copied();
        change_permissions(&pair.new.join(path));
        assert_eq!(pair.faults(), [Check::PermissionsDiffer].into(), "{path}");
    }
}

#[test]
fn the_signpost_and_the_new_store_both_have_the_permissions_of_the_old_store() {
    let pair = PairOfFolders::copied();
    change_permissions(&pair.old_store());
    assert_eq!(pair.faults(), [Check::PermissionsDiffer].into());
    change_permissions(&pair.new_store());
    assert_eq!(pair.faults(), [Check::PermissionsDiffer].into());
    change_permissions(&pair.new.join(OLD_STORE));
    assert_eq!(pair.faults(), [].into());
}

#[test]
fn the_new_folder_itself_may_have_other_permissions_while_it_is_judged() {
    let pair = PairOfFolders::copied();
    change_permissions(&pair.new);
    assert_eq!(pair.faults(), [].into());
}

#[test]
fn a_folder_that_came_or_permissions_that_were_changed_since_the_folder_was_read_are_refused_by_name() {
    let refused = refused_after(|pair| fs::create_dir(pair.new.join("empty")).unwrap());
    assert!(matches!(&refused, Some(FolderError::CameOrWent(found)) if found.ends_with("empty")), "{refused:?}");
    for path in ["daemon.toml", A_PROJECT] {
        let refused = refused_after(|pair| change_permissions(&pair.new.join(path)));
        assert!(
            matches!(&refused, Some(FolderError::PermissionsChanged(found)) if found.ends_with(path)),
            "{refused:?}"
        );
    }
}
