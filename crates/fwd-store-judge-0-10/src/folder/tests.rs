use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use super::{check_checkouts, DataFolder, FolderError, NEW_STORE, OLD_STORE, SIGNPOST};
use crate::comparison::JsonIds;
use crate::findings::{Check, Findings};
use crate::store::{FileError, Id};
use crate::test_stores::carried::{fixture_folder, partner, OLD};
use crate::test_stores::pair_of_folders::PairOfFolders;

const CHECKOUTS: &str = "projects/6f1c2a90-3b5d-4c7e-8a21-0d9e4b7c5f13/checkouts.json";
const ANCHORS: &str = "projects/6f1c2a90-3b5d-4c7e-8a21-0d9e4b7c5f13/anchors.sqlite";

#[test]
fn a_folder_passes_whatever_the_signpost_says_after_its_line() {
    let pair = PairOfFolders::copied();
    fs::write(pair.new.join(OLD_STORE), [SIGNPOST, b"Something else."].concat()).unwrap();
    assert_eq!(pair.faults(), [].into());
}

#[test]
fn a_signpost_that_is_empty_or_wrong_or_not_there_is_a_fault() {
    let pair = PairOfFolders::copied();
    let without_its_line_feed = &SIGNPOST[..SIGNPOST.len() - 1];
    for text in [b"".as_slice(), b"fwd store: store-0.11.sqlite\n", without_its_line_feed] {
        fs::write(pair.new.join(OLD_STORE), text).unwrap();
        assert_eq!(pair.faults(), [Check::SignpostMissing].into(), "{text:?}");
    }
    fs::remove_file(pair.new.join(OLD_STORE)).unwrap();
    assert_eq!(pair.faults(), [Check::SignpostMissing].into());
}

#[test]
fn a_folder_with_a_database_that_was_not_closed_is_refused() {
    let pair = PairOfFolders::copied();
    for (folder, database) in
        [(&pair.old, OLD_STORE), (&pair.old, ANCHORS), (&pair.new, OLD_STORE), (&pair.new, NEW_STORE)]
    {
        for ending in ["-wal", "-shm", "-journal"] {
            let sidecar = folder.join(format!("{database}{ending}"));
            fs::write(&sidecar, "").unwrap();
            let refused = DataFolder::read(folder);
            assert!(matches!(refused, Err(FolderError::Store(FileError::NotClosed(found))) if found == sidecar));
            fs::remove_file(&sidecar).unwrap();
        }
        assert!(DataFolder::read(folder).is_ok());
    }
}

#[test]
fn a_folder_that_is_not_there_is_refused() {
    let pair = PairOfFolders::copied();
    assert!(matches!(DataFolder::read(&pair.old.join("absent")), Err(FolderError::Absent(_))));
}

#[test]
fn a_file_that_is_changed_by_a_byte_or_gone_or_new_is_a_fault() {
    let change = |change: &dyn Fn(&Path)| {
        let pair = PairOfFolders::copied();
        change(&pair.new);
        pair.faults()
    };
    let changed = change(&|new| {
        let mut bytes = fs::read(new.join("projects.toml")).unwrap();
        bytes[0] ^= 1;
        fs::write(new.join("projects.toml"), bytes).unwrap();
    });
    assert_eq!(changed, [Check::FileDiffers].into());
    assert_eq!(change(&|new| fs::remove_file(new.join("daemon.toml")).unwrap()), [Check::FileMissing].into());
    assert_eq!(change(&|new| fs::remove_file(new.join(CHECKOUTS)).unwrap()), [Check::FileMissing].into());
    assert_eq!(change(&|new| fs::write(new.join("projects/more"), "").unwrap()), [Check::FileAdded].into());
    let kept = change(&|new| {
        fs::copy(fixture_folder("migrated").join(ANCHORS), new.join(ANCHORS)).unwrap();
    });
    assert_eq!(kept, [Check::FileAdded].into(), "what the anchors were resolved to, by their old ids");
}

#[test]
fn a_list_of_checkouts_with_an_old_id_or_another_value_or_that_is_no_json_is_a_fault() {
    let pair = PairOfFolders::copied();
    let right = fs::read_to_string(pair.new.join(CHECKOUTS)).unwrap();
    let old = fs::read_to_string(pair.old.join(CHECKOUTS)).unwrap();
    for (text, check) in [
        (old.clone(), Check::JsonIdDiffers),
        (right.replace("main", "other"), Check::ValueDiffers),
        (right.replace(']', ""), Check::CheckoutsNotJson),
    ] {
        fs::write(pair.new.join(CHECKOUTS), text).unwrap();
        assert_eq!(pair.faults(), [check].into());
    }
    fs::write(pair.old.join(CHECKOUTS), "[").unwrap();
    assert_eq!(pair.faults(), [Check::CheckoutsNotJson].into());
}

#[test]
fn a_list_of_checkouts_that_names_a_record_which_is_not_carried_is_a_fault_though_its_id_is_as_it_was() {
    let folder = DataFolder::read(&fixture_folder("migrated")).unwrap();
    let list = fs::read_to_string(folder.path_of(CHECKOUTS)).unwrap();
    let carried = OLD.records.keys().filter(|id| !list.contains(&id.to_string()));
    let partners: BTreeMap<Id, Id> = carried.map(|id| (*id, partner(*id))).collect();
    let mut findings = Findings::default();
    let bytes = list.as_bytes();
    check_checkouts(Path::new(CHECKOUTS), bytes, bytes, Some(&JsonIds::new(&OLD, &partners)), &mut findings);
    let found: Vec<Check> = findings.into_parts().0.into_iter().map(|finding| finding.check).collect();
    assert_eq!(found, [Check::NamesARecordNotCarried]);
}

#[test]
fn what_is_neither_a_file_nor_a_folder_is_a_fault_in_either() {
    for folder in ["old", "new"] {
        let pair = PairOfFolders::copied();
        let link = pair.old.with_file_name(folder).join("link");
        std::os::unix::fs::symlink("daemon.toml", link).unwrap();
        assert_eq!(pair.faults(), [Check::NeitherFileNorFolder].into(), "{folder}");
    }
}
