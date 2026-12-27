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
    change_bits(path, 0o040);
}

fn change_bits(path: &Path, bits: u32) {
    let mode = fs::metadata(path).unwrap().permissions().mode();
    fs::set_permissions(path, fs::Permissions::from_mode(mode ^ bits)).unwrap();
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
fn a_folder_from_which_everybody_may_delete_only_what_is_theirs_is_a_fault_where_the_old_one_is_none() {
    let pair = PairOfFolders::copied();
    // The sticky bit, which stands above those of the user, the group and the others.
    change_bits(&pair.new.join(A_PROJECT), 0o1000);
    assert_eq!(pair.faults(), [Check::PermissionsDiffer].into());
}

#[test]
fn the_signpost_and_the_new_store_both_have_the_permissions_of_the_old_store() {
    // Each of the two is once the only one that still has what the old store had.
    for (first, second) in [(OLD_STORE, NEW_STORE), (NEW_STORE, OLD_STORE)] {
        let pair = PairOfFolders::copied();
        change_permissions(&pair.old_store());
        change_permissions(&pair.new.join(first));
        assert_eq!(pair.faults(), [Check::PermissionsDiffer].into(), "{second}");
        change_permissions(&pair.new.join(second));
        assert_eq!(pair.faults(), [].into());
    }
}

#[test]
fn the_new_folder_itself_may_have_other_permissions_while_it_is_judged() {
    let pair = PairOfFolders::copied();
    change_permissions(&pair.new);
    assert_eq!(pair.faults(), [].into());
}

#[test]
fn what_came_or_went_or_was_given_other_permissions_since_the_folder_was_read_is_refused_by_its_name() {
    let refused = refused_after(|pair| fs::create_dir(pair.new.join("empty")).unwrap());
    assert!(matches!(&refused, Some(FolderError::CameOrWent(found)) if found.ends_with("empty")), "{refused:?}");
    // No SHA-256 is taken of this file, so the listing alone can tell that it went.
    let refused = refused_after(|pair| fs::remove_file(pair.old.join(ANCHORS)).unwrap());
    assert!(matches!(&refused, Some(FolderError::CameOrWent(found)) if found.ends_with(ANCHORS)), "{refused:?}");
    for path in ["daemon.toml", A_PROJECT] {
        let refused = refused_after(|pair| change_permissions(&pair.new.join(path)));
        assert!(
            matches!(&refused, Some(FolderError::PermissionsChanged(found)) if found.ends_with(path)),
            "{refused:?}"
        );
    }
}
