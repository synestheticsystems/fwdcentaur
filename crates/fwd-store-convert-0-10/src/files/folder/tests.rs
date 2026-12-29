mod by_fwd;

use std::os::unix::fs::{symlink, PermissionsExt};

use rusqlite::Connection;
use tempfile::TempDir;

use super::*;
use crate::testing::fixture;

/// Opens a copy of the fixture's folder once `alter` has changed it. The folder's path is given with
/// links resolved, as a refusal names what it met.
fn opened_after(alter: impl FnOnce(&Path)) -> (TempDir, PathBuf, Result<DataFolder, FolderError>) {
    let (scratch, data) = fixture::copy("migrated");
    let data = fs::canonicalize(data).unwrap();
    alter(&data);
    let opened = DataFolder::open(&data);
    (scratch, data, opened)
}

fn copy_store(data: &Path, to: &Path) {
    fs::copy(data.join("store.sqlite"), to).unwrap();
}

macro_rules! assert_refused {
    ($alter:expr, $case:ident at $inside:expr) => {{
        let (_scratch, data, opened) = opened_after($alter);
        let met = data.join($inside);
        assert!(matches!(&opened, Err(FolderError::$case(path)) if *path == met), "{opened:?}");
    }};
}

#[test]
fn a_folder_with_a_former_store_alone_is_opened() {
    let (_scratch, data, opened) = opened_after(|_| {});
    assert_eq!(opened.unwrap().store(), data.join("store.sqlite"));
}

#[test]
fn a_folder_without_projects_toml_is_no_data_folder() {
    assert_refused!(|data| fs::remove_file(data.join("projects.toml")).unwrap(), NotDataFolder at "");
}

#[test]
fn a_folder_without_a_former_store_is_refused_whether_or_not_it_holds_a_new_one() {
    assert_refused!(|data| fs::remove_file(data.join("store.sqlite")).unwrap(), NoStore at "store.sqlite");
    let moved = |data: &Path| fs::rename(data.join("store.sqlite"), data.join("store-0.10.sqlite")).unwrap();
    assert_refused!(moved, NoStore at "store.sqlite");
}

#[test]
fn a_folder_whose_store_sqlite_is_no_database_is_refused_whether_or_not_it_holds_a_new_store() {
    let signpost = "fwd store: store-0.10.sqlite\nThis folder's store is in another file.\n";
    // A signpost, a foreign file, an empty one, and one shorter than a database's first bytes.
    for text in [signpost, "nothing of fwd's, and longer than a header", "", "SQLite"] {
        assert_refused!(|data: &Path| fs::write(data.join("store.sqlite"), text).unwrap(), NoDatabase at "store.sqlite");
        let converted = |data: &Path| {
            fs::rename(data.join("store.sqlite"), data.join("store-0.10.sqlite")).unwrap();
            fs::write(data.join("store.sqlite"), text).unwrap();
        };
        assert_refused!(converted, NoDatabase at "store.sqlite");
    }
}

#[test]
fn a_folder_with_a_former_store_and_a_new_one_is_refused_with_both_named() {
    // Whatever stands under the new store's name, a link that leads nowhere among it.
    let empty = |_: &Path, new: &Path| fs::write(new, "").unwrap();
    let link = |_: &Path, new: &Path| symlink("nowhere", new).unwrap();
    for make in [&copy_store as &dyn Fn(&Path, &Path), &empty, &link] {
        let (_scratch, data, opened) = opened_after(|data| make(data, &data.join("store-0.10.sqlite")));
        let both = (data.join("store.sqlite"), data.join("store-0.10.sqlite"));
        assert!(
            matches!(&opened, Err(FolderError::BothStores { old, new }) if (old, new) == (&both.0, &both.1)),
            "{opened:?}"
        );
    }
}

#[test]
fn a_folder_with_a_file_that_sqlite_keeps_beside_an_open_database_is_refused() {
    let of_harbor = |name: &str| format!("projects/6f1c2a90-3b5d-4c7e-8a21-0d9e4b7c5f13/{name}");
    let beside = ["store.sqlite-wal", "store.sqlite-shm", "store.sqlite-journal", "store-0.10.sqlite-wal"];
    // The last ones have the name of what is beside a project's cache, where no project has its cache.
    let elsewhere = ["project.sqlite-wal", "checkouts.sqlite-shm", "kept/anchors.sqlite-wal"].map(of_harbor);
    let in_no_projects = ["projects/archive/anchors.sqlite-wal", "projects/anchors.sqlite-wal", "anchors.sqlite-wal"];
    let elsewhere = elsewhere.iter().map(String::as_str).chain(in_no_projects);
    for beside in beside.into_iter().chain(elsewhere) {
        let write = |data: &Path| {
            fs::create_dir_all(data.join(beside).parent().unwrap()).unwrap();
            fs::write(data.join(beside), "").unwrap();
        };
        assert_refused!(write, Busy at beside);
    }
}

/// A command that is ended while it works on the cache leaves them, and no daemon folds them in.
#[test]
fn what_sqlite_keeps_beside_the_cache_of_a_projects_anchors_refuses_no_folder_and_goes_where_the_cache_goes() {
    let (_scratch, beside, folder) = data_folder();
    let data = folder.path();
    let cache = "projects/6f1c2a90-3b5d-4c7e-8a21-0d9e4b7c5f13/anchors.sqlite";
    let open = Connection::open(data.join(cache)).unwrap();
    open.pragma_update(None, "journal_mode", "WAL").unwrap();
    open.execute_batch("CREATE TABLE more (a)").unwrap();
    fs::write(data.join(format!("{cache}-journal")), "").unwrap();
    let there = everything_of_a_cache_in(data);
    assert_eq!(there.len(), 4, "the cache and what is beside it: {there:?}");

    let folder = DataFolder::open(data).unwrap();
    folder.require_unchanged(&folder.checksums().unwrap()).unwrap();
    let [new, served] = ["new", "served"].map(|name| beside.join(name));
    fs::create_dir(&new).unwrap();
    folder.carry_beside_the_store(&new, &BTreeMap::new()).unwrap();
    assert_eq!(everything_of_a_cache_in(&new), Vec::<PathBuf>::new());
    folder.copy_to_be_served(&served).unwrap();
    assert_eq!(everything_of_a_cache_in(&served), there);
}

fn everything_of_a_cache_in(folder: &Path) -> Vec<PathBuf> {
    let inside = fixture::everything_inside(folder).into_keys();
    inside.filter(|path| path.file_name().unwrap().to_str().unwrap().starts_with("anchors.sqlite")).collect()
}

#[test]
fn a_folder_that_holds_a_projects_own_store_is_refused() {
    for project in ["6f1c2a90-3b5d-4c7e-8a21-0d9e4b7c5f13", "0A4E7C52-91BD-4F36-A8C0-5D2E6B1F9A73"] {
        let own = &format!("projects/{project}/project.sqlite");
        let kept = |data: &Path| {
            fs::create_dir_all(data.join(own).parent().unwrap()).unwrap();
            copy_store(data, &data.join(own));
        };
        assert_refused!(kept, ProjectStore at own);
    }
}

#[test]
fn a_folder_that_holds_an_ankurah_store_anywhere_else_is_refused() {
    for stray in ["store.sqlite.before", "projects/kept.sqlite", "projects/archive/project.sqlite"] {
        let kept = |data: &Path| {
            fs::create_dir_all(data.join(stray).parent().unwrap()).unwrap();
            copy_store(data, &data.join(stray));
        };
        assert_refused!(kept, StrayStore at stray);
    }
}

#[test]
fn a_folder_that_holds_a_link_is_refused_even_where_it_is_the_store() {
    assert_refused!(|data: &Path| symlink("daemon.toml", data.join("projects/link")).unwrap(), Special at "projects/link");
    let linked = |data: &Path| {
        fs::rename(data.join("store.sqlite"), data.parent().unwrap().join("elsewhere")).unwrap();
        symlink("../elsewhere", data.join("store.sqlite")).unwrap();
    };
    assert_refused!(linked, Special at "store.sqlite");
}

// ---- The folders a run makes ----

/// A folder that is converted, and the resolved path of the scratch folder it is in.
fn data_folder() -> (TempDir, PathBuf, DataFolder) {
    let (scratch, data, opened) = opened_after(|_| {});
    let beside = data.parent().unwrap().to_owned();
    (scratch, beside, opened.unwrap())
}

#[test]
fn a_destination_and_a_report_that_are_not_there_are_taken_beside_the_folder() {
    let (_scratch, beside, folder) = data_folder();
    let made = folder.new_beside(&beside.join("converted"), &[]).unwrap();
    assert_eq!(made, beside.join("converted"));
    assert_eq!(folder.new_beside(&beside.join("report"), &[&made]).unwrap(), beside.join("report"));
    // One that begins with the folder's name is not inside it.
    assert!(folder.new_beside(&beside.join("data.new"), &[]).is_ok());
}

#[test]
fn a_destination_or_a_report_that_is_there_is_refused() {
    let (_scratch, beside, folder) = data_folder();
    let destination = beside.join("converted");
    let report = beside.join("report");
    fs::create_dir(&report).unwrap();
    let refused = folder.new_beside(&report, &[&destination]);
    assert!(matches!(&refused, Err(FolderError::Exists(path)) if *path == report), "{refused:?}");
    symlink("nowhere", &destination).unwrap();
    let refused = folder.new_beside(&destination, &[]);
    assert!(matches!(&refused, Err(FolderError::Exists(path)) if *path == destination), "{refused:?}");
    assert!(matches!(folder.new_beside(&beside.join(".."), &[]), Err(FolderError::Exists(_))));
}

#[test]
fn a_destination_or_a_report_inside_or_around_another_folder_of_the_run_is_refused() {
    let (_scratch, beside, folder) = data_folder();
    let (data, destination) = (beside.join("data"), beside.join("converted"));
    symlink(data.join("projects"), beside.join("way-in")).unwrap();
    let overlap = |made: &Path, others: &[&Path]| match folder.new_beside(made, others) {
        Err(FolderError::Overlap { relation, other, .. }) => (relation, other),
        taken => panic!("{}: {taken:?}", made.display()),
    };
    assert_eq!(overlap(&data.join("new"), &[]), ("inside", data.clone()));
    assert_eq!(overlap(&beside.join("way-in/new"), &[]), ("inside", data.clone()));
    assert_eq!(overlap(&beside, &[]), ("around", data.clone()));
    assert_eq!(overlap(&data, &[]), ("the same folder as", data));
    assert_eq!(overlap(&destination, &[&destination]), ("the same folder as", destination.clone()));
    let inside = destination.join("report");
    assert!(matches!(folder.new_beside(&inside, &[&destination]), Err(FolderError::File(_))), "no folder to be in yet");
}

// ---- What is read of a folder, and whether it stays as it was ----

#[test]
fn the_projects_of_a_folder_are_those_that_its_index_lists() {
    let (_scratch, _, folder) = data_folder();
    let projects = ["6f1c2a90-3b5d-4c7e-8a21-0d9e4b7c5f13", "b24e7d08-95a1-4f36-9c60-7e18d3a2f54b"];
    assert_eq!(folder.projects().unwrap(), projects);
    for no_index in ["[[project]]\nname = \"harbor\"\n", "[[project"] {
        fs::write(folder.path().join("projects.toml"), no_index).unwrap();
        assert!(matches!(folder.projects(), Err(FolderError::Index { .. })), "{no_index}");
    }
}

#[test]
fn a_folder_is_not_as_it_was_once_a_file_changes_or_comes_or_goes_or_a_database_is_opened() {
    let (_scratch, _, folder) = data_folder();
    let data = folder.path().to_owned();
    let before = folder.checksums().unwrap();
    assert_eq!(before.of_the_store(), "82ddff776e872875039e76f7af97354a7555e94f81166a7e8ad552d19c066775");
    folder.require_unchanged(&before).unwrap();

    let changed = |path: &str| match folder.require_unchanged(&before) {
        Err(FolderError::Changed(met)) => assert_eq!(met, data.join(path)),
        other => panic!("{path}: {other:?}"),
    };
    let identity = fs::read(data.join("identity.toml")).unwrap();
    fs::write(data.join("identity.toml"), "handle = \"teal\"\n").unwrap();
    changed("identity.toml");
    fs::remove_file(data.join("identity.toml")).unwrap();
    changed("identity.toml");
    fs::write(data.join("identity.toml"), identity).unwrap();
    fs::write(data.join("projects/new"), "").unwrap();
    changed("projects/new");
    fs::remove_file(data.join("projects/new")).unwrap();
    folder.require_unchanged(&before).unwrap();

    fs::write(data.join("store.sqlite-wal"), "").unwrap();
    let opened = folder.require_unchanged(&before);
    assert!(matches!(&opened, Err(FolderError::Busy(met)) if *met == data.join("store.sqlite-wal")), "{opened:?}");
}

#[test]
fn a_folder_that_a_daemon_serves_is_refused_before_its_files_are_read_again() {
    let (_scratch, _, folder) = data_folder();
    let before = folder.checksums().unwrap();
    let log = folder.path().join("store.sqlite-wal");
    fs::write(&log, "").unwrap();
    let opened = folder.require_same(&before, || panic!("they are read"));
    assert!(matches!(&opened, Err(FolderError::Busy(met)) if *met == log), "{opened:?}");
}

/// It takes a while to read every file, and a daemon can be started meanwhile.
#[test]
fn a_folder_is_looked_through_again_once_its_files_were_read_again() {
    let (_scratch, _, folder) = data_folder();
    let data = folder.path();
    let before = folder.checksums().unwrap();
    let after_reading = |happens: &dyn Fn()| {
        folder.require_same(&before, || {
            let read = folder.checksums();
            happens();
            read
        })
    };
    after_reading(&|| {}).unwrap();

    let log = data.join("store.sqlite-wal");
    let opened = after_reading(&|| fs::write(&log, "").unwrap());
    assert!(matches!(&opened, Err(FolderError::Busy(met)) if *met == log), "{opened:?}");
    fs::remove_file(&log).unwrap();

    let come = data.join("projects/new");
    let changed = after_reading(&|| fs::write(&come, "").unwrap());
    assert!(matches!(&changed, Err(FolderError::Changed(met)) if *met == come), "{changed:?}");
    fs::remove_file(&come).unwrap();

    let gone = data.join("identity.toml");
    let changed = after_reading(&|| fs::remove_file(&gone).unwrap());
    assert!(matches!(&changed, Err(FolderError::Changed(met)) if *met == gone), "{changed:?}");
}

// ---- What becomes of its files ----

fn mode(path: &Path) -> u32 {
    fs::metadata(path).unwrap().permissions().mode() & 0o777
}

#[test]
fn a_new_folder_has_every_file_but_the_caches_and_the_store_with_its_permissions() {
    let (_scratch, beside, folder) = data_folder();
    let of_harbor = Path::new("projects/6f1c2a90-3b5d-4c7e-8a21-0d9e4b7c5f13");
    let checkouts = of_harbor.join("checkouts.json");
    let data = folder.path();
    fs::write(data.join("daemon.log"), b"\xff no text\n").unwrap();
    fs::create_dir(data.join("empty")).unwrap();
    // The name of the cache elsewhere than in a project's folder, where it is no cache.
    fs::write(data.join("anchors.sqlite"), "kept").unwrap();
    let modes = [("store.sqlite", 0o600), ("identity.toml", 0o440), ("projects", 0o500), ("empty", 0o711)];
    let modes = modes.map(|(name, mode)| (PathBuf::from(name), mode)).into_iter().chain([(checkouts.clone(), 0o640)]);
    let modes: Vec<_> = modes.collect();
    for (path, mode) in &modes {
        fs::set_permissions(data.join(path), fs::Permissions::from_mode(*mode)).unwrap();
    }

    let new = beside.join("new");
    fs::create_dir(&new).unwrap();
    folder.carry_beside_the_store(&new, &[(checkouts.clone(), "[]".to_owned())].into()).unwrap();
    for (path, expected) in &modes {
        assert_eq!(mode(&new.join(path)), *expected, "{}", path.display());
    }
    let mut expected = fixture::everything_inside(data);
    expected.remove(&of_harbor.join("anchors.sqlite")).expect("a cache that is left behind");
    expected.insert(checkouts, Some(b"[]".into()));
    expected.insert("store.sqlite".into(), Some(STORE_SIGNPOST.into()));
    assert!(fixture::everything_inside(&new) == expected);
    assert_eq!(expected[Path::new("daemon.log")].as_deref(), Some(&b"\xff no text\n"[..]));
    // The scratch folder cannot be removed with what nobody may write into.
    for folder in [data, &new] {
        fs::set_permissions(folder.join("projects"), fs::Permissions::from_mode(0o700)).unwrap();
    }
}

/// A person can have put a database there by a name that means something in a project's folder alone.
#[test]
fn a_file_with_the_name_of_a_projects_is_carried_as_it_is_from_a_folder_that_is_no_projects() {
    let no_projects = [
        "archive",
        "6f1c2a90-3b5d-4c7e-8a21-0d9e4b7c5f13.before",
        "6f1c2a903b5d4c7e8a210d9e4b7c5f13",
        "6f1c2a90-3b5d-4c7e-8a21-0d9e4b7c5g13",
    ];
    for name in no_projects {
        let (_scratch, beside, folder) = data_folder();
        let of_it = Path::new("projects").join(name);
        let kept = folder.path().join(&of_it);
        fs::create_dir(&kept).unwrap();
        for file in ["anchors.sqlite", "checkouts.json"] {
            fs::write(kept.join(file), "kept").unwrap();
        }
        assert!(!folder.checkouts().unwrap().contains_key(&of_it.join("checkouts.json")), "{name}");
        let new = beside.join("new");
        fs::create_dir(&new).unwrap();
        folder.carry_beside_the_store(&new, &BTreeMap::new()).unwrap();
        for file in ["anchors.sqlite", "checkouts.json"] {
            assert_eq!(fs::read(new.join(&of_it).join(file)).ok().as_deref(), Some(&b"kept"[..]), "{name}/{file}");
        }
    }
}

/// Another program reads the line, so it is written out here byte for byte.
#[test]
fn the_signpost_begins_with_the_line_by_which_fwd_knows_it() {
    let (line, rest) = STORE_SIGNPOST.split_at(29);
    assert_eq!(line.as_bytes(), b"fwd store: store-0.10.sqlite\n");
    assert!(line.ends_with(&format!(" {NEW_STORE}\n")) && rest.ends_with(".\n"));
}
