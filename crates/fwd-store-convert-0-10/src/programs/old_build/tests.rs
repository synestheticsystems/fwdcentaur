//! The check run on a folder of the fixture, with a program that stands in for the old build.

use std::fs::{self, Permissions};
use std::os::unix::fs::PermissionsExt;
use std::panic::{catch_unwind, AssertUnwindSafe};

use tempfile::TempDir;

use super::*;
use crate::testing::fixture::{self, everything_in, everything_inside};
use crate::testing::stand_in::StandIn;

const HARBOR: &str = "6f1c2a90-3b5d-4c7e-8a21-0d9e4b7c5f13";
const ORCHARD: &str = "b24e7d08-95a1-4f36-9c60-7e18d3a2f54b";

/// Longer than a call of the stand-in takes on a busy machine, for what is to be answered.
const PATIENT: Duration = Duration::from_secs(120);
/// For a daemon or a call that is not to answer or not to end. It is waited out, and is long enough on a busy machine
/// for the daemon to be started and to print something.
const UNANSWERED: Duration = Duration::from_secs(30);

/// Prints the answer that nothing was changed.
const NOTHING: &str = r#"echo '{"assigned": [], "renamed": [], "triage": null, "readdressed": [], "visitors": [],
    "scopes_cleared": [], "placed_in_recorded_scope": [], "intentions_moved": [], "repositories_moved": [],
    "roles_cleared": [], "members": [], "readers": []}'"#;

/// What a check of the folder `migrated` gave.
struct Checked {
    done: Result<(), OldBuildError>,
    told: String,
    stand_in: StandIn,
}

/// Checks the folder with `stand_in`. However that ends, the folder is as it was, nothing is beside it, and no
/// daemon runs.
fn checked(stand_in: StandIn, limit: Duration, stop: Stop) -> Checked {
    let (scratch, folder) = folder();
    let before = everything_in(scratch.path());
    let mut told = String::new();
    let old_build = OldBuild { program: stand_in.program(), limit };
    let projects = folder.projects().unwrap();
    let destination = scratch.path().join("new");
    let done = catch_unwind(AssertUnwindSafe(|| {
        old_build.require_nothing_to_migrate(&folder, &projects, &destination, &mut told, stop)
    }));
    assert!(everything_in(scratch.path()) == before, "something changed, or is left");
    assert!(!stand_in.daemon_runs());
    match done {
        Ok(done) => Checked { done, told, stand_in },
        Err(panic) => std::panic::resume_unwind(panic),
    }
}

fn folder() -> (TempDir, DataFolder) {
    let (scratch, data) = fixture::copy("migrated");
    let folder = DataFolder::open(&data).unwrap();
    (scratch, folder)
}

/// Asks `stand_in` for the projects of `folder` on a copy beside `destination`.
fn asked_of(folder: &DataFolder, stand_in: StandIn, destination: &Path) -> Result<(), OldBuildError> {
    let old_build = OldBuild { program: stand_in.program(), limit: PATIENT };
    let projects = folder.projects().unwrap();
    old_build.require_nothing_to_migrate(folder, &projects, destination, &mut String::new(), Stop::NEVER)
}

/// Of a stand-in that runs `script` first where it is asked what is left to migrate.
fn asked(script: &str) -> Checked {
    checked(StandIn::for_the_old_build().on("migrate", script), PATIENT, Stop::NEVER)
}

/// A copy of the folder `migrated` and the daemon of `stand_in` that answers on it, for a test that gives one call
/// less time than a daemon can need to start on a busy machine. The daemon is to be dropped before the copy, and that
/// before the folder it is in.
fn served(stand_in: &StandIn) -> (TempDir, ServedCopy, Running) {
    let (scratch, folder) = folder();
    let copy = ServedCopy::of(&folder, &scratch.path().join("new")).unwrap();
    let old_build = OldBuild { program: stand_in.program(), limit: PATIENT };
    let daemon = old_build.serve(&copy, &mut String::new(), Stop::NEVER).unwrap();
    (scratch, copy, daemon)
}

/// Whether the process whose id is written at `id` was waited for. Until then it takes a signal, though it has ended.
fn was_waited_for(id: &Path) -> bool {
    let id = fs::read_to_string(id).ok().and_then(|id| id.trim().parse().ok());
    // SAFETY: signal 0 is not sent: `kill` says whether it could be.
    id.is_some_and(|id| unsafe { libc::kill(id, 0) } != 0)
}

#[test]
fn a_build_that_changes_nothing_in_any_project_passes_the_folder_and_what_it_answered_is_told() {
    let Checked { done, told, stand_in } = asked("");
    done.unwrap();
    let calls = stand_in.calls();
    assert_eq!(calls.len(), 4, "{calls:?}");
    assert!(calls[0].starts_with("daemon serve --runtime-dir "), "{calls:?}");
    for (call, project) in calls[1..3].iter().zip([HARBOR, ORCHARD]) {
        assert_eq!(*call, format!("--project {project} --format json --no-autostart admin migrate"));
        assert!(told.contains(&format!("`fwd admin migrate` for project {project} ended with status 0")), "{told}");
    }
    assert_eq!(calls[3], "daemon stop");
    assert_eq!(told.matches("{\"assigned\": [], ").count(), 2);
    assert!(told.contains("`fwd daemon stop` ended with status 0"), "{told}");
}

#[test]
fn an_answer_that_is_not_nothing_changed_refuses_the_folder_and_names_the_project() {
    // Each is what the second project gives.
    let of_orchard = |script: &str| format!("case \"$*\" in *{ORCHARD}*) {script}; exit 0;; esac");
    let changed = NOTHING.replace("\"renamed\": []", "\"renamed\": [\"one\"]");
    for (script, expected, answer) in [
        (changed.as_str(), Unlike::Changed(vec!["renamed"]), "\"renamed\": [\"one\"]"),
        ("echo nothing to carry over", Unlike::NoObject, "nothing to carry over"),
        // It answers for a project less than there are.
        ("true", Unlike::NoObject, ""),
    ] {
        let Checked { done, told, stand_in } = asked(&of_orchard(script));
        let Err(OldBuildError::SomethingToMigrate { project, unlike }) = done else { panic!("{done:?}") };
        assert_eq!((project.as_str(), unlike), (ORCHARD, expected));
        assert!(told.contains(answer), "{told}");
        assert_eq!(stand_in.calls().len(), 3, "it is not asked again");
    }
}

#[test]
fn a_call_that_fails_refuses_the_folder_also_where_it_printed_an_answer() {
    for end in ["echo 'unrecognized subcommand' >&2; exit 2", "kill -KILL $$"] {
        let Checked { done, told, stand_in } = asked(&format!("{NOTHING}; {end}"));
        let Err(OldBuildError::Failed { project, status }) = done else { panic!("{done:?}") };
        assert_eq!((project.as_str(), status.success()), (HARBOR, false));
        assert_eq!(told.contains("it said:\nunrecognized subcommand"), end.contains("exit 2"), "{told}");
        assert_eq!(stand_in.calls().len(), 2, "it is not asked again");
    }
}

/// This is the call alone. The whole check is `a_call_that_hangs_refuses_the_folder_and_nothing_further_is_asked`.
#[test]
fn a_call_that_hangs_gives_no_answer_whether_or_not_it_printed_one() {
    for script in ["sleep 600".to_owned(), format!("{NOTHING}; sleep 600")] {
        let stand_in = StandIn::for_the_old_build().on("migrate", &script);
        let (_scratch, copy, _daemon) = served(&stand_in);
        let old_build = OldBuild { program: stand_in.program(), limit: Duration::from_secs(10) };
        let error = old_build.ask(HARBOR, &copy, &mut String::new(), Stop::NEVER).unwrap_err();
        assert!(matches!(&error, OldBuildError::NoAnswer { project, .. } if project == HARBOR), "{error:?}");
        assert!(error.to_string().ends_with(&format!("gave no answer for project {HARBOR} in 10 seconds")), "{error}");
        assert_eq!(stand_in.calls().len(), 2, "it is not asked again");
    }
}

#[test]
fn a_call_that_hangs_refuses_the_folder_and_nothing_further_is_asked() {
    let stand_in = StandIn::for_the_old_build().on("migrate", "sleep 600");
    let Checked { done, stand_in, .. } = checked(stand_in, UNANSWERED, Stop::NEVER);
    assert!(matches!(&done, Err(OldBuildError::NoAnswer { project, .. }) if project == HARBOR), "{done:?}");
    assert_eq!(stand_in.calls().len(), 2);
}

#[test]
fn no_project_is_asked_for_before_the_daemon_answers_and_none_where_it_does_not() {
    let slow = "sleep 1";
    let Checked { done, stand_in, .. } = checked(StandIn::for_the_old_build().on("serve", slow), PATIENT, Stop::NEVER);
    done.unwrap();
    assert_eq!(stand_in.calls().len(), 4);

    let silent = "echo opening; sleep 600";
    let Checked { done, told, stand_in } =
        checked(StandIn::for_the_old_build().on("serve", silent), UNANSWERED, Stop::NEVER);
    assert!(matches!(done, Err(OldBuildError::DaemonSilent(UNANSWERED))), "{done:?}");
    assert!(told.contains("the daemon printed:\nopening"), "{told}");
    assert_eq!(stand_in.calls().len(), 1);

    let ends = "echo 'no store' >&2; exit 1";
    let Checked { done, told, stand_in } =
        checked(StandIn::for_the_old_build().on("serve", ends), PATIENT, Stop::NEVER);
    assert!(matches!(done, Err(OldBuildError::DaemonEnded(status)) if status.code() == Some(1)), "{done:?}");
    assert!(told.contains("the daemon said:\nno store"), "{told}");
    assert_eq!(stand_in.calls().len(), 1);
}

#[test]
fn whether_the_daemon_ended_is_told_by_its_process_and_not_by_what_the_stop_answers() {
    let slowly = "(sleep 1; : > \"$FWD_RUNTIME_DIR/stop\") & echo 'it has not exited within 10s' >&2; exit 1";
    let Checked { done, told, .. } = checked(StandIn::for_the_old_build().on("stop", slowly), PATIENT, Stop::NEVER);
    done.unwrap();
    assert!(told.contains("`fwd daemon stop` ended with status 1\nit said:\nit has not exited within 10s"), "{told}");

    // This is the stop alone. The whole check is `a_daemon_that_outlives_the_stop_refuses_the_folder`.
    let stand_in = StandIn::for_the_old_build().on("stop", "echo stopped; exit 0");
    let (_scratch, copy, daemon) = served(&stand_in);
    let old_build = OldBuild { program: stand_in.program(), limit: Duration::from_secs(10) };
    let mut told = String::new();
    let error = old_build.stop(daemon, &copy, &mut told, Stop::NEVER).unwrap_err();
    assert!(matches!(error, OldBuildError::DaemonStays(_)), "{error:?}");
    assert!(error.to_string().ends_with("did not end in 10 seconds after it was asked to"), "{error}");
    assert!(told.contains("`fwd daemon stop` printed:\nstopped"), "{told}");
    assert!(!stand_in.daemon_runs());
}

#[test]
fn a_daemon_that_outlives_the_stop_refuses_the_folder() {
    let stand_in = StandIn::for_the_old_build().on("stop", "echo stopped; exit 0");
    let Checked { done, .. } = checked(stand_in, UNANSWERED, Stop::NEVER);
    assert!(matches!(done, Err(OldBuildError::DaemonStays(UNANSWERED))), "{done:?}");
}

#[test]
fn a_run_that_is_to_end_does_not_wait_for_a_call_that_hangs() {
    let hangs = "touch \"$here/asked\"; sleep 600";
    for call in ["serve", "migrate", "stop"] {
        let stand_in = StandIn::for_the_old_build().on(call, hangs);
        let is_asked = stand_in.path().with_file_name("asked");
        let Checked { done, .. } = checked(stand_in, PATIENT, Stop::when(&|| is_asked.exists()));
        assert!(matches!(done, Err(OldBuildError::Waiting(Waiting::Stopped(_)))), "{call}: {done:?}");
    }

    // The daemon has ended, and what asked it to does not.
    let stand_in = StandIn::for_the_old_build().on("stop", ": > \"$FWD_RUNTIME_DIR/stop\"; sleep 600");
    let daemon = stand_in.path().with_file_name("daemon.pid");
    let Checked { done, .. } = checked(stand_in, PATIENT, Stop::when(&|| was_waited_for(&daemon)));
    assert!(matches!(done, Err(OldBuildError::Waiting(Waiting::Stopped(_)))), "{done:?}");
}

#[test]
fn a_panic_leaves_neither_the_copy_nor_its_daemon() {
    let stand_in = StandIn::for_the_old_build().on("migrate", "touch \"$here/asked\"; sleep 600");
    let is_asked = stand_in.path().with_file_name("asked");
    let panics = || match is_asked.exists() {
        true => panic!("the run fails"),
        false => false,
    };
    // That something is left is a panic too, with other words.
    let panic = catch_unwind(AssertUnwindSafe(|| checked(stand_in, PATIENT, Stop::when(&panics)))).err().unwrap();
    assert_eq!(panic.downcast_ref::<&str>(), Some(&"the run fails"));
}

/// A daemon that is ended at once may not have said yet that it was started. So the program is gone by then, and to
/// start it would fail.
#[test]
fn a_run_that_is_to_end_by_the_time_the_folder_is_copied_starts_no_daemon() {
    let (scratch, folder) = folder();
    let before = everything_in(scratch.path());
    let stand_in = StandIn::for_the_old_build();
    let old_build = OldBuild { program: stand_in.program(), limit: PATIENT };
    fs::remove_file(stand_in.path()).unwrap();
    let projects = folder.projects().unwrap();
    let copy = scratch.path().join(format!("new.check-{}", std::process::id()));
    let is_copied = || copy.exists();
    let (destination, mut told) = (scratch.path().join("new"), String::new());
    let done =
        old_build.require_nothing_to_migrate(&folder, &projects, &destination, &mut told, Stop::when(&is_copied));
    assert!(matches!(done, Err(OldBuildError::Waiting(Waiting::Stopped(_)))), "{done:?}");
    assert!(everything_in(scratch.path()) == before, "something changed, or is left");
}

/// The call that is waited for last has removed the program, so to start the next one would fail: that of the second
/// project, and after that the one that asks the daemon to end.
#[test]
fn a_run_that_is_to_end_by_the_time_a_call_was_waited_for_starts_no_other() {
    for (nth, project) in [HARBOR, ORCHARD].into_iter().enumerate() {
        let last = format!("case \"$*\" in *{project}*) rm \"$here/program\"; echo $$ > \"$here/last\";; esac");
        let stand_in = StandIn::for_the_old_build().on("migrate", &last);
        let last = stand_in.path().with_file_name("last");
        let Checked { done, stand_in, .. } = checked(stand_in, PATIENT, Stop::when(&|| was_waited_for(&last)));
        assert!(matches!(done, Err(OldBuildError::Waiting(Waiting::Stopped(_)))), "{project}: {done:?}");
        assert_eq!(stand_in.calls().len(), nth + 2);
    }
}

/// The copy has the permissions of the folder, and holds all that its store does.
#[test]
fn nothing_of_the_copy_is_left_where_the_folder_holds_one_that_nobody_may_write_into() {
    let (scratch, folder) = folder();
    let kept = folder.path().join("kept");
    fs::create_dir(&kept).unwrap();
    fs::write(kept.join("a file"), "").unwrap();
    fs::set_permissions(&kept, Permissions::from_mode(0o555)).unwrap();
    let before = everything_in(scratch.path());
    let done = asked_of(&folder, StandIn::for_the_old_build(), &scratch.path().join("new"));
    let after = everything_in(scratch.path());
    fs::set_permissions(&kept, Permissions::from_mode(0o755)).unwrap();
    done.unwrap();
    assert!(after == before, "something of the copy is left");
}

#[test]
fn a_copy_that_cannot_be_removed_refuses_the_folder_though_nothing_was_left_to_migrate() {
    let (_scratch, folder) = folder();
    let beside = TempDir::new().unwrap();
    let nobody_may_write = "chmod 500 \"$FWD_DATA_DIR/../..\"";
    let stand_in = StandIn::for_the_old_build().on("stop", nobody_may_write);
    let done = asked_of(&folder, stand_in, &beside.path().join("new"));
    fs::set_permissions(beside.path(), Permissions::from_mode(0o700)).unwrap();
    let Err(OldBuildError::Folder(FolderError::LeftBehind { path, .. })) = &done else { panic!("{done:?}") };
    assert!(path.exists() && path.starts_with(beside.path()), "{}", path.display());
}

/// The port that the settings name is that of the daemon that served the folder, and a page or a command that
/// waits for that one would write into the copy.
#[test]
fn the_daemon_of_the_copy_is_not_told_of_the_port_or_the_network() {
    let script = "cp -R \"$FWD_DATA_DIR\" \"$here/served\"";
    let (_scratch, folder) = folder();
    let Checked { done, stand_in, .. } =
        checked(StandIn::for_the_old_build().on("serve", script), PATIENT, Stop::NEVER);
    done.unwrap();
    let served = stand_in.path().with_file_name("served");
    let mut expected = everything_inside(folder.path());
    assert!(expected.remove(Path::new("daemon.toml")).is_some());
    assert!(everything_inside(&served) == expected);
}
