use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use tempfile::TempDir;

use super::{check, DataFolder, FolderError, NEW_STORE, OLD_STORE, SIGNPOST};
use crate::carried::{fixture_folder, partner, OLD};
use crate::comparison::JsonIds;
use crate::findings::{Check, Findings};
use crate::store::{FileError, Id};

const CHECKOUTS: &str = "projects/6f1c2a90-3b5d-4c7e-8a21-0d9e4b7c5f13/checkouts.json";
const ANCHORS: &str = "projects/6f1c2a90-3b5d-4c7e-8a21-0d9e4b7c5f13/anchors.sqlite";

/// The fixture's folder and one that it was carried over to, whose store nothing here opens.
struct Pair {
    _folder: TempDir,
    old: PathBuf,
    new: PathBuf,
}

impl Pair {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let (old, new) = (folder.path().join("old"), folder.path().join("new"));
        for copy in [&old, &new] {
            copy_folder(&fixture_folder("migrated"), copy);
        }
        fs::remove_file(new.join(ANCHORS)).unwrap();
        fs::write(new.join(OLD_STORE), [SIGNPOST, b"This store has moved.\n"].concat()).unwrap();
        fs::write(new.join(NEW_STORE), "a store").unwrap();
        let mut checkouts = fs::read_to_string(new.join(CHECKOUTS)).unwrap();
        for id in OLD.records.keys() {
            checkouts = checkouts.replace(&id.to_string(), &partner(*id).to_string());
        }
        fs::write(new.join(CHECKOUTS), checkouts).unwrap();
        Self { _folder: folder, old, new }
    }

    /// The checks that do not hold, where `partners` have what `is_carried` says of the old records.
    fn faults_where(&self, is_carried: impl Fn(Id) -> bool) -> BTreeSet<Check> {
        let carried = OLD.records.keys().filter(|id| is_carried(**id));
        let partners: BTreeMap<Id, Id> = carried.map(|id| (*id, partner(*id))).collect();
        let mut findings = Findings::default();
        let (old, new) = (DataFolder::read(&self.old).unwrap(), DataFolder::read(&self.new).unwrap());
        check(&old, &new, Some(&JsonIds::new(&OLD, &partners)), &mut findings).unwrap();
        findings.into_parts().0.into_iter().map(|finding| finding.check).collect()
    }

    fn faults(&self) -> BTreeSet<Check> {
        self.faults_where(|_| true)
    }
}

fn copy_folder(from: &Path, to: &Path) {
    fs::create_dir(to).unwrap();
    for entry in fs::read_dir(from).unwrap().map(Result::unwrap) {
        let to = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_folder(&entry.path(), &to);
        } else {
            fs::copy(entry.path(), to).unwrap();
        }
    }
}

#[test]
fn a_folder_with_every_file_as_it_must_be_has_no_fault_whatever_the_signpost_says_after_its_line() {
    let pair = Pair::new();
    assert_eq!(pair.faults(), [].into());
    fs::write(pair.new.join(OLD_STORE), [SIGNPOST, b"Something else."].concat()).unwrap();
    assert_eq!(pair.faults(), [].into());
}

#[test]
fn a_signpost_that_is_empty_or_wrong_or_not_there_is_a_fault() {
    let pair = Pair::new();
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
    let pair = Pair::new();
    for (folder, database) in
        [(&pair.old, OLD_STORE), (&pair.old, ANCHORS), (&pair.new, OLD_STORE), (&pair.new, NEW_STORE)]
    {
        for ending in ["-wal", "-shm", "-journal"] {
            let left = folder.join(format!("{database}{ending}"));
            fs::write(&left, "").unwrap();
            let refused = DataFolder::read(folder);
            assert!(matches!(refused, Err(FolderError::Store(FileError::NotClosed(found))) if found == left));
            fs::remove_file(&left).unwrap();
        }
        assert!(DataFolder::read(folder).is_ok());
    }
}

#[test]
fn a_folder_that_is_not_there_is_refused() {
    let pair = Pair::new();
    assert!(matches!(DataFolder::read(&pair.old.join("absent")), Err(FolderError::Absent(_))));
}

#[test]
fn a_file_that_is_changed_by_a_byte_or_gone_or_new_is_a_fault() {
    let change = |change: &dyn Fn(&Path)| {
        let pair = Pair::new();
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
    let pair = Pair::new();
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
    // The scope is a record that was not carried, and its id is left as it was.
    fs::write(pair.new.join(CHECKOUTS), &old).unwrap();
    assert_eq!(pair.faults_where(|id| !old.contains(&id.to_string())), [Check::NamesALeftRecord].into());
    fs::write(pair.old.join(CHECKOUTS), "[").unwrap();
    assert_eq!(pair.faults(), [Check::CheckoutsNotJson].into());
}

#[test]
fn what_is_neither_a_file_nor_a_folder_is_a_fault_in_either() {
    for folder in ["old", "new"] {
        let pair = Pair::new();
        let link = pair.old.with_file_name(folder).join("link");
        std::os::unix::fs::symlink("daemon.toml", link).unwrap();
        assert_eq!(pair.faults(), [Check::NeitherFileNorFolder].into(), "{folder}");
    }
}
