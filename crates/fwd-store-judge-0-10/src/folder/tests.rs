use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use super::{
    check_checkouts, check_unchanged, database_beside, DataFolder, FolderError, NEW_STORE, OLD_STORE, SIGNPOST,
};
use crate::comparison::JsonIds;
use crate::findings::{Check, Findings, Side};
use crate::raw_bytes::sha256;
use crate::store::{FileError, Id};
use crate::test_stores::carried::{fixture_folder, partner, OLD};
use crate::test_stores::pair_of_folders::{run_sql, PairOfFolders};

mod folders_and_permissions;

const CHECKOUTS: &str = "projects/6f1c2a90-3b5d-4c7e-8a21-0d9e4b7c5f13/checkouts.json";
const ANCHORS: &str = "projects/6f1c2a90-3b5d-4c7e-8a21-0d9e4b7c5f13/anchors.sqlite";
/// A database beside the anchors that no build of fwd makes.
const BESIDE_ANCHORS: &str = "projects/6f1c2a90-3b5d-4c7e-8a21-0d9e4b7c5f13/more.sqlite";
/// Names that a folder below `projects/` may have and no project's has: some other word, and a UUID with a character
/// too few, with one that is no hexadecimal digit, and with a hyphen out of its place.
const OF_NO_PROJECT: [&str; 4] = [
    "archive",
    "6f1c2a90-3b5d-4c7e-8a21-0d9e4b7c5f1",
    "6f1c2a90-3b5d-4c7e-8a21-0d9e4b7c5f1g",
    "6f1c2a903-b5d-4c7e-8a21-0d9e4b7c5f13",
];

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
    // Named as a project's anchors are, and in no project's folder.
    let of_no_project = "anchors.sqlite";
    for (folder, side, database) in [
        (&pair.old, Side::Old, OLD_STORE),
        (&pair.old, Side::Old, BESIDE_ANCHORS),
        (&pair.old, Side::Old, of_no_project),
        (&pair.new, Side::New, OLD_STORE),
        (&pair.new, Side::New, NEW_STORE),
        (&pair.new, Side::New, ANCHORS),
    ] {
        if !folder.join(database).exists() {
            fs::write(folder.join(database), "").unwrap();
        }
        for ending in ["-wal", "-shm", "-journal"] {
            let sidecar = folder.join(format!("{database}{ending}"));
            fs::write(&sidecar, "").unwrap();
            let refused = DataFolder::read(folder, side);
            assert!(
                matches!(refused, Err(FolderError::Store(FileError::NotClosed(found))) if found == sidecar),
                "{sidecar:?}"
            );
            fs::remove_file(&sidecar).unwrap();
        }
        assert!(DataFolder::read(folder, side).is_ok());
    }
}

#[test]
fn the_database_beside_a_file_is_known_by_the_bytes_of_its_name() {
    // Asked of the name alone, since not every file system takes one that is no text.
    assert_eq!(database_beside(OsStr::from_bytes(b"\xff-wal")), Some(OsStr::from_bytes(b"\xff")));
    assert_eq!(database_beside(OsStr::from_bytes(b"\xff-wal-")), None);
}

#[test]
fn an_old_folder_whose_anchors_were_not_closed_passes_and_none_of_their_files_is_in_the_new_one() {
    let pair = PairOfFolders::copied();
    for ending in ["-wal", "-shm", "-journal"] {
        fs::write(pair.old.join(format!("{ANCHORS}{ending}")), "what a killed command left").unwrap();
    }
    assert!(pair.old.join(ANCHORS).exists() && !pair.new.join(ANCHORS).exists());
    assert_eq!(pair.faults(), [].into());
}

#[test]
fn what_is_left_of_anchors_that_are_gone_passes_in_the_old_folder_and_is_a_fault_in_the_new_one() {
    for ending in ["-wal", "-shm", "-journal"] {
        let pair = PairOfFolders::copied();
        fs::remove_file(pair.old.join(ANCHORS)).unwrap();
        let left = format!("{ANCHORS}{ending}");
        fs::write(pair.old.join(&left), "what a killed command left").unwrap();
        assert_eq!(pair.faults(), [].into(), "{left}");
        fs::copy(pair.old.join(&left), pair.new.join(&left)).unwrap();
        assert_eq!(pair.faults(), [Check::FileAdded].into(), "{left}");
    }
}

#[test]
fn a_file_named_as_a_projects_in_a_folder_that_is_no_projects_is_carried_like_any_other() {
    for name in OF_NO_PROJECT {
        let pair = PairOfFolders::copied();
        let of = |folder: &Path| folder.join("projects").join(name);
        for folder in [&pair.old, &pair.new] {
            fs::create_dir(of(folder)).unwrap();
        }
        fs::write(of(&pair.old).join("anchors.sqlite"), "what somebody kept").unwrap();
        assert_eq!(pair.faults(), [Check::FileMissing].into(), "{name}");
        fs::copy(of(&pair.old).join("anchors.sqlite"), of(&pair.new).join("anchors.sqlite")).unwrap();
        assert_eq!(pair.faults(), [].into(), "{name}");
        // Taken for a project's list, it would be a fault that this is no JSON.
        for folder in [&pair.old, &pair.new] {
            fs::write(of(folder).join("checkouts.json"), "a list that somebody kept").unwrap();
        }
        assert_eq!(pair.faults(), [].into(), "{name}");
        change_a_byte(&of(&pair.new).join("checkouts.json"));
        assert_eq!(pair.faults(), [Check::FileDiffers].into(), "{name}");
        let log = of(&pair.old).join("anchors.sqlite-wal");
        fs::write(&log, "").unwrap();
        let refused = DataFolder::read(&pair.old, Side::Old);
        assert!(matches!(refused, Err(FolderError::Store(FileError::NotClosed(found))) if found == log), "{name}");
    }
}

#[test]
fn a_projects_folder_is_known_by_its_name_in_capital_digits_too() {
    let pair = PairOfFolders::copied();
    let project = "projects/A3D5C0E2-71B4-4F6A-9C8E-5B2F10D7E943";
    for folder in [&pair.old, &pair.new] {
        fs::create_dir(folder.join(project)).unwrap();
    }
    fs::write(pair.old.join(project).join("anchors.sqlite"), "what fwd makes anew").unwrap();
    assert_eq!(pair.faults(), [].into());
}

#[test]
fn the_files_of_anchors_that_are_not_carried_are_counted() {
    let counted = |pair: &PairOfFolders| {
        let counts = pair.judged().to_string();
        let line = counts.lines().find(|line| line.ends_with("\told files of anchors, which are not carried"));
        line.map(|line| line.trim().split('\t').next().unwrap().to_owned())
    };
    let pair = PairOfFolders::copied();
    assert_eq!(counted(&pair).as_deref(), Some("1"));
    fs::write(pair.old.join(format!("{ANCHORS}-wal")), "what a killed command left").unwrap();
    assert_eq!(counted(&pair).as_deref(), Some("2"));
    for file in [ANCHORS.to_owned(), format!("{ANCHORS}-wal")] {
        fs::remove_file(pair.old.join(file)).unwrap();
    }
    assert_eq!(counted(&pair).as_deref(), Some("0"));
}

#[test]
fn a_folder_that_is_not_there_or_has_no_store_is_refused() {
    let pair = PairOfFolders::copied();
    assert!(matches!(DataFolder::read(&pair.old.join("absent"), Side::Old), Err(FolderError::Absent(_))));
    let refused = DataFolder::read(&pair.old, Side::New);
    let absent = pair.old.join(NEW_STORE);
    assert!(matches!(refused, Err(FolderError::Store(FileError::Absent(found))) if found == absent));
}

fn change_a_byte(file: &Path) {
    let mut bytes = fs::read(file).unwrap();
    bytes[0] ^= 1;
    fs::write(file, bytes).unwrap();
}

/// What the folders of a pair are refused with once `change` is made to them between the two looks.
fn refused_after(change: impl FnOnce(&PairOfFolders)) -> Option<FolderError> {
    let pair = PairOfFolders::copied();
    let (old, new) = pair.read();
    change(&pair);
    check_unchanged(&old, &new).err()
}

#[test]
fn a_folder_that_stayed_as_it_was_is_not_refused() {
    assert!(refused_after(|_| {}).is_none());
}

#[test]
fn a_store_that_was_written_since_it_was_read_is_refused() {
    let add = r#"INSERT INTO "_ankurah_meta" VALUES ('more', 'x')"#;
    for of in [PairOfFolders::old_store, PairOfFolders::new_store] {
        let refused = refused_after(|pair| run_sql(&of(pair), add));
        let Some(FolderError::Written(found)) = refused else { panic!("{refused:?}") };
        assert_eq!(found.file_name(), of(&PairOfFolders::copied()).file_name());
    }
}

#[test]
fn a_file_of_which_a_byte_was_changed_since_the_folder_was_read_is_refused_by_its_name() {
    for (folder, file) in [("old", "daemon.toml"), ("new", "daemon.toml"), ("new", CHECKOUTS), ("new", OLD_STORE)] {
        let refused = refused_after(|pair| change_a_byte(&pair.old.with_file_name(folder).join(file)));
        let Some(FolderError::Written(found)) = refused else { panic!("{folder}/{file}: {refused:?}") };
        assert!(found.ends_with(Path::new(folder).join(file)), "{found:?}");
    }
}

#[test]
fn anchors_of_the_old_folder_that_were_written_since_it_was_read_refuse_nothing() {
    assert!(refused_after(|pair| change_a_byte(&pair.old.join(ANCHORS))).is_none());
}

#[test]
fn both_folders_are_looked_through_for_a_log_after_the_files_of_both_were_read_again() {
    let stores = [PairOfFolders::old_store, PairOfFolders::new_store];
    // Of two changes the one that is named is the one that was looked for first. A log that comes while the files of
    // either folder are read is seen only by a look that follows.
    for (written, logged) in stores.into_iter().flat_map(|written| stores.map(|logged| (written, logged))) {
        let refused = refused_after(|pair| {
            change_a_byte(&written(pair));
            fs::write(logged(pair).with_extension("sqlite-wal"), "").unwrap();
        });
        assert!(matches!(refused, Some(FolderError::Written(_))), "{refused:?}");
    }
}

#[test]
fn a_file_that_cannot_be_read_again_is_refused_by_its_name() {
    let refused = refused_after(|pair| {
        fs::remove_file(pair.new.join("daemon.toml")).unwrap();
        fs::create_dir(pair.new.join("daemon.toml")).unwrap();
    });
    let Some(FolderError::Unread { path, .. }) = refused else { panic!("{refused:?}") };
    assert!(path.ends_with("new/daemon.toml"), "{path:?}");
}

#[test]
fn a_file_that_came_or_went_since_the_folder_was_read_is_refused_by_its_name() {
    let refused = refused_after(|pair| fs::write(pair.old.join("daemon.lock"), "").unwrap());
    assert!(matches!(refused, Some(FolderError::CameOrWent(found)) if found.ends_with("daemon.lock")));
    let refused = refused_after(|pair| fs::remove_file(pair.new.join("daemon.toml")).unwrap());
    assert!(matches!(refused, Some(FolderError::CameOrWent(found)) if found.ends_with("daemon.toml")));
    let refused = refused_after(|pair| std::os::unix::fs::symlink("daemon.toml", pair.new.join("link")).unwrap());
    assert!(matches!(refused, Some(FolderError::CameOrWent(found)) if found.ends_with("link")));
}

#[test]
fn a_log_beside_a_store_that_was_not_there_when_the_folder_was_read_is_refused() {
    let refused = refused_after(|pair| fs::write(pair.old.join("store.sqlite-wal"), "").unwrap());
    let Some(FolderError::Store(FileError::NotClosed(found))) = refused else { panic!("{refused:?}") };
    assert!(found.ends_with("store.sqlite-wal"));
}

#[test]
fn a_file_that_is_changed_by_a_byte_or_gone_or_new_is_a_fault() {
    let change = |change: &dyn Fn(&Path)| {
        let pair = PairOfFolders::copied();
        change(&pair.new);
        pair.faults()
    };
    let changed = change(&|new| change_a_byte(&new.join("projects.toml")));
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
        (right.replace("false", "true"), Check::ValueDiffers),
        (right.replace("main", "other"), Check::ValueDiffers),
        // The list with its one checkout twice.
        (format!("[{0},{0}]", &right[1..right.len() - 1]), Check::ValueDiffers),
        (right.replace(']', ""), Check::CheckoutsNotJson),
    ] {
        fs::write(pair.new.join(CHECKOUTS), text).unwrap();
        assert_eq!(pair.faults(), [check].into());
    }
    fs::write(pair.old.join(CHECKOUTS), "[").unwrap();
    assert_eq!(pair.faults(), [Check::CheckoutsNotJson].into());
}

#[test]
fn a_list_of_checkouts_that_gives_a_key_twice_is_a_fault_in_either_folder_though_the_last_is_right() {
    for of in ["old", "new"] {
        let pair = PairOfFolders::copied();
        let path = pair.old.with_file_name(of).join(CHECKOUTS);
        let list = fs::read_to_string(&path).unwrap();
        let twice = list.replace(r#""branch":"#, r#""branch": "other", "branch":"#);
        assert_ne!(twice, list);
        fs::write(&path, twice).unwrap();
        assert_eq!(pair.faults(), [Check::CheckoutsNotJson].into(), "{of}");
    }
}

#[test]
fn a_list_of_checkouts_that_names_a_record_which_is_not_carried_is_a_fault_though_its_id_is_as_it_was() {
    let list = fs::read_to_string(fixture_folder("migrated").join(CHECKOUTS)).unwrap();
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

#[test]
fn a_store_that_is_a_link_is_judged_and_the_link_is_a_fault() {
    for of in [PairOfFolders::old_store, PairOfFolders::new_store] {
        let pair = PairOfFolders::copied();
        let elsewhere = pair.old.with_file_name("elsewhere.sqlite");
        fs::rename(of(&pair), &elsewhere).unwrap();
        std::os::unix::fs::symlink(&elsewhere, of(&pair)).unwrap();
        assert_eq!(pair.faults(), [Check::NeitherFileNorFolder].into());
        // The report says what the store's SHA-256 was, and the last look asks whether it still is.
        let (old, new) = pair.read();
        let expected = [pair.old_store(), pair.new_store()].map(|store| sha256::of_file(&store).unwrap());
        assert_eq!([old.store_sha256(), new.store_sha256()], expected);
    }
}
