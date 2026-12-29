//! A conversion from end to end, with programs that stand in for the old build of fwd and for the judge: what it
//! leaves where it ends well, and that it leaves nothing where it does not.

use std::os::unix::fs::{symlink, PermissionsExt};
use std::panic::{catch_unwind, AssertUnwindSafe};

use super::*;
use crate::carry::c8df01cc::shapes::Id32;
use crate::files::folder::STORE_SIGNPOST;
use crate::fwd::commons::table::TABLE;
use crate::testing::converted::{tables, Converted, FIXTURE, UNMARKED};
use crate::testing::stand_in::StandIn;

/// A copy of a folder with what a run on it is given.
struct Asked {
    scratch: TempDir,
    given: Given,
    old_fwd: StandIn,
    judge: StandIn,
}

impl Asked {
    /// Of a run on a folder that is small, for what does not depend on what is in it.
    fn small(old_fwd: StandIn, judge: StandIn) -> Self {
        Self::on("unmarked", old_fwd, judge)
    }

    fn on(name: &str, old_fwd: StandIn, judge: StandIn) -> Self {
        let (scratch, from) = copy(name);
        let given = Given {
            from,
            to: scratch.path().join("new"),
            old_fwd: old_fwd.path(),
            old_fwd_limit: Duration::from_secs(120),
            judge: judge.path(),
            report: scratch.path().join("report"),
        };
        Self { scratch, given, old_fwd, judge }
    }

    fn convert(&self) -> Result<String, RunError> {
        convert(&self.given, Stop::NEVER)
    }

    /// Whether something whose name begins with `name` is in the folder that the run works in.
    fn is_there(&self, name: &str) -> bool {
        let there = fs::read_dir(self.scratch.path()).unwrap();
        there.map(|entry| entry.unwrap().file_name()).any(|there| there.to_str().unwrap().starts_with(name))
    }

    /// Asserts that a run left nothing but its report, with no store in that.
    fn assert_nothing_made(&self) {
        let there: BTreeSet<_> =
            fs::read_dir(self.scratch.path()).unwrap().map(|entry| entry.unwrap().path()).collect();
        assert_eq!(there, [self.given.from.clone(), self.given.report.clone()].into());
        for (path, bytes) in everything_in(&self.given.report) {
            assert!(!bytes.is_some_and(|bytes| bytes.starts_with(b"SQLite")), "{}", path.display());
            assert!(!path.to_str().unwrap().contains("store-0.10"), "{}", path.display());
        }
        assert!(self.old_fwd.calls().is_empty() || !self.old_fwd.daemon_runs());
    }
}

fn plain() -> [StandIn; 2] {
    [StandIn::for_the_old_build(), StandIn::for_the_judge()]
}

fn mode(path: &Path) -> u32 {
    fs::metadata(path).unwrap().permissions().mode() & 0o777
}

/// Asserts that the folder `name` becomes one with the store of `converted`, with the checkouts `file` that
/// `becomes` gives, and with every other file as it is.
fn assert_converted(name: &str, converted: &Converted, file: &str, becomes: impl FnOnce(&str) -> String) -> Asked {
    let [old_fwd, judge] = plain();
    let asked = Asked::on(name, old_fwd, judge);
    let Given { from, to, report, .. } = &asked.given;
    fs::set_permissions(from, fs::Permissions::from_mode(0o750)).unwrap();
    fs::set_permissions(from.join("store.sqlite"), fs::Permissions::from_mode(0o600)).unwrap();
    let before = everything_inside(from);
    let text = asked.convert().unwrap_or_else(|error| panic!("{error}"));
    assert!(everything_inside(from) == before, "the run changed the former folder");
    let there: BTreeSet<_> = fs::read_dir(asked.scratch.path()).unwrap().map(|entry| entry.unwrap().path()).collect();
    assert_eq!(there, [from.clone(), to.clone(), report.clone()].into());
    assert_eq!(files_of_the_run(report)[TEXT], text.as_bytes());

    let mut made = everything_inside(to);
    let store = made.remove(Path::new("store-0.10.sqlite")).flatten().expect("the new store");
    let mut expected = before;
    expected.retain(|path, _| !path.ends_with("anchors.sqlite"));
    expected.insert("store.sqlite".into(), Some(STORE_SIGNPOST.into()));
    let checkouts = expected.get_mut(Path::new(file)).and_then(Option::as_mut).unwrap();
    *checkouts = becomes(std::str::from_utf8(checkouts).unwrap()).into();
    assert_eq!(made.keys().collect::<Vec<_>>(), expected.keys().collect::<Vec<_>>());
    assert!(made == expected, "a file has other bytes");
    assert_eq!((mode(to), mode(&to.join("store-0.10.sqlite")), mode(&to.join("store.sqlite"))), (0o750, 0o600, 0o600));

    let new_store = to.join("store-0.10.sqlite");
    let in_the_store = tables(&new_store);
    assert_eq!(in_the_store["_ankurah_event"].1.len(), converted.conversion.expected.inventory.events());
    for (table, held) in &tables(&converted.store()) {
        assert!(in_the_store[table] == *held, "another run gave the table {table} other rows, or in another order");
    }

    assert_eq!(mode(report), 0o700);
    let report = files_of_the_run(report);
    let names: Vec<&str> = report.keys().map(String::as_str).collect();
    let expected = [
        "counts.tsv",
        "definitions.tsv",
        "event-map.tsv",
        "judge.txt",
        "not-carried.tsv",
        "old-build.txt",
        "record-map.tsv",
        "report.txt",
        "run.txt",
        "store-0.10.sqlite",
        "store-0.10.sqlite.sha256",
    ];
    assert_eq!(names, expected);
    assert!(report["definitions.tsv"] == TABLE.as_bytes(), "the judge is given another table");
    assert!(report["store-0.10.sqlite"] == store, "the copy is not the store");
    let sum = sha256_of(&new_store).unwrap();
    assert_eq!(report["store-0.10.sqlite.sha256"], format!("{sum}  store-0.10.sqlite\n").as_bytes());
    assert_tells_of_the_run(std::str::from_utf8(&report["run.txt"]).unwrap(), &asked.given);
    asked
}

/// The checksums are what ties a run to the build of each program and to the stores, and the times what a person
/// plans the next run by.
fn assert_tells_of_the_run(told: &str, given: &Given) {
    let (files, steps) = told.split_once("\n\n").expect("the files and the times");
    let used = [
        (std::env::current_exe().unwrap(), concat!("fwd-store-convert-0-10 ", env!("CARGO_PKG_VERSION"))),
        (given.old_fwd.clone(), "the old build of fwd, each call of which has 120 seconds"),
        (given.judge.clone(), "the judge"),
        (given.from.join("store.sqlite"), "store.sqlite, the former store"),
        (given.to.join("store-0.10.sqlite"), "store-0.10.sqlite, the new store"),
    ];
    let used = used.map(|(file, what)| format!("{}  {what}", sha256_of(&file).unwrap()));
    assert_eq!(files.lines().skip(1).collect::<Vec<_>>(), used);

    let steps = steps.lines().skip(1).map(|line| line.trim_start().split_once("  ").expect("a time and a step"));
    let steps: Vec<&str> = steps.map(|(took, step)| took.parse::<f64>().map(|_| step).unwrap()).collect();
    let expected = [
        "the former folder is read, and what it becomes is worked out",
        "the old build of fwd has nothing left to carry over in a copy of it",
        "the new store is written and read back, and the other files are beside it",
        "the judge passes the new folder",
        "the new store is copied into the report, and the former folder is as it was",
    ];
    assert_eq!(steps, expected);
}

/// The files of a report but for those in the judge's folder.
fn files_of_the_run(report: &Path) -> BTreeMap<String, Vec<u8>> {
    let entries = fs::read_dir(report).unwrap().map(Result::unwrap).filter(|entry| entry.path().is_file());
    entries.map(|entry| (entry.file_name().into_string().unwrap(), fs::read(entry.path()).unwrap())).collect()
}

#[test]
fn a_folder_becomes_one_with_the_new_store_and_every_file_in_its_place() {
    let scope = fixture::scope_with_a_checkout();
    let new = FIXTURE.new_id(&scope).to_base64();
    let checkouts = "projects/6f1c2a90-3b5d-4c7e-8a21-0d9e4b7c5f13/checkouts.json";
    let asked = assert_converted("migrated", &FIXTURE, checkouts, |text| {
        let becomes = text.replace(&format!("\"scope\": \"{scope}\""), &format!("\"scope\": \"{new}\""));
        assert_ne!(becomes, text);
        becomes
    });
    assert_eq!((asked.old_fwd.calls().len(), asked.judge.calls().len()), (4, 1));
}

#[test]
fn a_folder_without_the_component_of_the_mark_is_converted_whole() {
    let checkouts = "projects/99cbe9a3-5687-46c1-a9db-477e26c43161/checkouts.json";
    assert_converted("unmarked", &UNMARKED, checkouts, |text| {
        let scope = Id32::from_base64("zoLHopT_oOj6V1D7_yjAkPSSHHDDUa-_ZWhfSO2B_70").unwrap();
        text.replace(&scope.to_base64(), &UNMARKED.new_id(&scope).to_base64())
    });
}

#[test]
fn a_store_that_is_refused_starts_no_program_and_leaves_a_report() {
    let [old_fwd, judge] = plain();
    let asked = Asked::on("unmigrated", old_fwd, judge);
    assert!(matches!(asked.convert(), Err(RunError::Refused(_))));
    asked.assert_nothing_made();
    assert_eq!(files_of_the_run(&asked.given.report).keys().collect::<Vec<_>>(), [REFUSALS, TEXT, "run.txt"]);
    assert!(asked.old_fwd.calls().is_empty() && asked.judge.calls().is_empty());
}

#[test]
fn a_folder_whose_index_of_projects_does_not_read_is_refused_and_its_report_says_so() {
    let [old_fwd, judge] = plain();
    let asked = Asked::small(old_fwd, judge);
    fs::write(asked.given.from.join("projects.toml"), "[[project").unwrap();
    let refused = asked.convert().unwrap_err();
    assert!(matches!(refused, RunError::Folder(FolderError::Index { .. })), "{refused:?}");
    asked.assert_nothing_made();
    assert_eq!(files_of(&asked.given.report)[REFUSALS], format!("{refused}\n"));
}

/// A command can register a project while the run begins. Were the index read first, that project would be in the
/// checksums and unknown to the run: the old build would not be asked for it, and nothing would say so. Which of
/// the two is read first shows by what a folder is refused for in which neither can be read.
#[test]
fn every_file_has_its_checksum_taken_before_the_index_of_projects_is_read() {
    let [old_fwd, judge] = plain();
    let asked = Asked::small(old_fwd, judge);
    let from = fs::canonicalize(&asked.given.from).unwrap();
    // The one sort of file that is not opened when the folder is looked at.
    let unreadable = from.join("projects/99cbe9a3-5687-46c1-a9db-477e26c43161/anchors.sqlite-wal");
    fs::write(&unreadable, "").unwrap();
    fs::set_permissions(&unreadable, fs::Permissions::from_mode(0o000)).unwrap();
    fs::write(from.join("projects.toml"), "[[project").unwrap();
    let refused = asked.convert().unwrap_err();
    assert!(matches!(&refused, RunError::Folder(FolderError::File(file)) if file.path == unreadable), "{refused:?}");
}

#[test]
fn a_folder_that_is_refused_as_it_is_opened_leaves_no_report() {
    let [old_fwd, judge] = plain();
    let asked = Asked::small(old_fwd, judge);
    let link = fs::canonicalize(&asked.given.from).unwrap().join("projects/link");
    symlink("daemon.toml", &link).unwrap();
    let refused = asked.convert().unwrap_err();
    assert!(matches!(&refused, RunError::Folder(FolderError::Special(met)) if *met == link), "{refused:?}");
    assert!(!asked.given.report.exists());
}

#[test]
fn a_folder_with_something_left_to_migrate_is_refused_with_the_answer_in_the_report() {
    let old_fwd = StandIn::for_the_old_build().on("migrate", "echo '{\"assigned\": [\"a title\"]}'; exit 0");
    let asked = Asked::small(old_fwd, StandIn::for_the_judge());
    let refused = asked.convert().unwrap_err();
    assert!(matches!(refused, RunError::OldBuild(OldBuildError::SomethingToMigrate { .. })), "{refused:?}");
    asked.assert_nothing_made();
    assert!(asked.judge.calls().is_empty());
    let report = files_of(&asked.given.report);
    assert_eq!(report[REFUSALS], format!("{refused}\n"));
    assert!(report["old-build.txt"].contains("{\"assigned\": [\"a title\"]}"), "{report:?}");
    assert!(!report[REFUSALS].contains("a title"));
}

#[test]
fn a_folder_that_the_judge_does_not_pass_is_not_left() {
    let asked = Asked::small(StandIn::for_the_old_build(), StandIn::for_the_judge().on("judge", "status=1"));
    let refused = asked.convert().unwrap_err();
    assert!(matches!(refused, RunError::Judge(JudgeError::Status(_))), "{refused:?}");
    asked.assert_nothing_made();
    assert_eq!(files_of_the_run(&asked.given.report)[REFUSALS], format!("{refused}\n").as_bytes());
}

#[test]
fn a_former_folder_that_changes_while_the_run_works_refuses_it_after_the_judge_has_passed() {
    let is_opened = StandIn::for_the_judge().on("judge", ": > \"$old/store.sqlite-wal\"");
    let asked = Asked::small(StandIn::for_the_old_build(), is_opened);
    assert!(matches!(asked.convert(), Err(RunError::Folder(FolderError::Busy(_)))));
    asked.assert_nothing_made();

    let is_written = StandIn::for_the_judge().on("judge", "echo '# more' >> \"$old/identity.toml\"");
    let asked = Asked::small(StandIn::for_the_old_build(), is_written);
    let refused = asked.convert();
    assert!(matches!(&refused, Err(RunError::Folder(FolderError::Changed(file))) if file.ends_with("identity.toml")));
    asked.assert_nothing_made();
}

/// How far a run is, by what it has made, with how many of its steps are done then.
type Point = (&'static str, usize, fn(&Asked) -> bool);

const POINTS: [Point; 5] = [
    ("the store is read", 0, |asked| asked.is_there("report")),
    ("the old build is asked", 1, |asked| !asked.old_fwd.calls().is_empty()),
    ("the store is written", 2, |asked| asked.is_there("new.partial-")),
    ("the judge judges", 3, |asked| asked.given.report.join("judge").exists()),
    ("the store is copied", 5, |asked| asked.given.report.join("store-0.10.sqlite").exists()),
];

#[test]
fn a_run_that_is_asked_to_end_at_any_step_does_not_go_on_to_the_next_and_leaves_nothing() {
    for (point, done, is_reached) in POINTS {
        // It judges for longer than a run that is asked to end waits for it.
        let judge = StandIn::for_the_judge().on("judge", "sleep 5");
        let asked = Asked::small(StandIn::for_the_old_build(), judge);
        let stopped = convert(&asked.given, Stop::when(&|| is_reached(&asked))).unwrap_err().to_string();
        assert_eq!(stopped, "the run was asked to end before it was done", "{point}");
        asked.assert_nothing_made();
        let report = files_of_the_run(&asked.given.report);
        assert_eq!(report[REFUSALS], format!("{stopped}\n").as_bytes(), "{point}");
        let run = std::str::from_utf8(&report["run.txt"]).unwrap();
        let (_, steps) = run.split_once("\nhow long each step took, in seconds:\n").unwrap();
        assert_eq!(steps.lines().count(), done, "{point}: {steps}");
    }
}

#[test]
fn a_run_that_is_asked_to_end_while_the_store_is_read_does_not_go_on_to_work_out_what_it_becomes() {
    let [old_fwd, judge] = plain();
    // A store that would be refused as soon as that is worked out, so that the refusal would tell of it.
    let asked = Asked::on("unmigrated", old_fwd, judge);
    let is_read = || asked.given.report.join(TEXT).exists();
    let stopped = convert(&asked.given, Stop::when(&is_read)).unwrap_err().to_string();
    assert_eq!(stopped, "the run was asked to end before it was done");
    asked.assert_nothing_made();
    let report = files_of(&asked.given.report);
    assert_eq!(report.keys().collect::<Vec<_>>(), [REFUSALS, TEXT, "run.txt"]);
}

#[test]
fn a_run_that_is_asked_to_end_while_it_works_out_what_the_store_becomes_does_not_go_on_to_the_old_build() {
    let [old_fwd, judge] = plain();
    let asked = Asked::small(old_fwd, judge);
    let is_worked_out = || asked.given.report.join("record-map.tsv").exists();
    let stopped = convert(&asked.given, Stop::when(&is_worked_out)).unwrap_err().to_string();
    assert_eq!(stopped, "the run was asked to end before it was done");
    asked.assert_nothing_made();
    let report = files_of(&asked.given.report);
    assert!(!report.contains_key("old-build.txt"), "{:?}", report.keys());
}

/// The folder gets its permissions right before its name, after everything else is done.
#[test]
fn a_run_that_is_asked_to_end_right_before_the_folder_gets_its_name_does_not_end_well() {
    let [old_fwd, judge] = plain();
    let asked = Asked::small(old_fwd, judge);
    fs::set_permissions(&asked.given.from, fs::Permissions::from_mode(0o750)).unwrap();
    let unnamed = asked.scratch.path().join(format!("new.partial-{}", std::process::id()));
    let has_its_permissions = || unnamed.exists() && mode(&unnamed) == 0o750;
    let stopped = convert(&asked.given, Stop::when(&has_its_permissions)).unwrap_err().to_string();
    assert_eq!(stopped, "the run was asked to end before it was done");
    asked.assert_nothing_made();
    assert_eq!(files_of_the_run(&asked.given.report)[REFUSALS], format!("{stopped}\n").as_bytes());
}

#[test]
fn a_panic_leaves_nothing() {
    for (point, _, is_reached) in [POINTS[1], POINTS[2], POINTS[4]] {
        let [old_fwd, judge] = plain();
        let asked = Asked::small(old_fwd, judge);
        let panics = || match is_reached(&asked) {
            true => panic!("the run fails"),
            false => false,
        };
        let run = catch_unwind(AssertUnwindSafe(|| convert(&asked.given, Stop::when(&panics))));
        assert!(run.is_err(), "{point}");
        asked.assert_nothing_made();
    }
}

#[test]
fn a_run_that_is_asked_to_end_once_the_folder_has_its_name_has_ended_well() {
    let [old_fwd, judge] = plain();
    let asked = Asked::small(old_fwd, judge);
    let Given { to, report, .. } = &asked.given;
    convert(&asked.given, Stop::when(&|| to.exists())).unwrap_or_else(|error| panic!("{error}"));
    assert!(to.join("store-0.10.sqlite").is_file());
    let files = files_of_the_run(report);
    assert!(files.contains_key("store-0.10.sqlite") && files.contains_key("run.txt") && !files.contains_key(REFUSALS));
}

#[test]
fn a_folder_to_make_that_is_there_or_overlaps_another_is_refused_before_anything_is_made() {
    let [old_fwd, judge] = plain();
    let asked = Asked::small(old_fwd, judge);
    let Given { from, to, .. } = &asked.given;
    let there = asked.scratch.path().join("there");
    fs::create_dir(&there).unwrap();
    let before = everything_in(asked.scratch.path());
    let refused = |to: &Path, report: &Path| {
        let given = Given { to: to.to_owned(), report: report.to_owned(), ..asked.given.clone() };
        let error = convert(&given, Stop::NEVER).unwrap_err();
        assert!(everything_in(asked.scratch.path()) == before, "{error}");
        let RunError::Folder(error) = error else { panic!("{error:?}") };
        error
    };
    let report = asked.given.report.as_path();
    assert!(matches!(refused(&there, report), FolderError::Exists(_)));
    assert!(matches!(refused(to, &there), FolderError::Exists(_)));
    for overlapping in [from.join("in"), from.clone(), asked.scratch.path().to_owned()] {
        assert!(matches!(refused(&overlapping, report), FolderError::Overlap { .. }));
        assert!(matches!(refused(to, &overlapping), FolderError::Overlap { .. }));
    }
    assert!(matches!(refused(to, to), FolderError::Overlap { .. }));
    let given = Given { judge: asked.scratch.path().join("no judge"), ..asked.given.clone() };
    assert!(
        matches!(convert(&given, Stop::NEVER), Err(RunError::Program(ProgramError::File(file))) if file.path == given.judge)
    );
    assert!(everything_in(asked.scratch.path()) == before);
    assert!(asked.old_fwd.calls().is_empty());
}
