//! The command, run as a person runs it.

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::symlink;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use tempfile::TempDir;

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_fwd-store-convert-0-10")).args(args).output().unwrap()
}

#[test]
fn version_is_printed_with_no_other_argument() {
    let run = run(&["--version"]);
    assert!(run.status.success());
    assert_eq!(
        String::from_utf8(run.stdout).unwrap(),
        concat!("fwd-store-convert-0-10 ", env!("CARGO_PKG_VERSION"), "\n")
    );
}

#[test]
fn survey_prints_what_becomes_of_a_folder_and_fails_with_the_reason_where_it_is_refused() {
    let fixtures = Path::new(FIXTURES);
    let scratch = TempDir::new().unwrap();
    let survey = |folder: &str, report: &str| {
        let (from, report) = (fixtures.join(folder), scratch.path().join(report));
        run(&["survey", "--from", from.to_str().unwrap(), "--report", report.to_str().unwrap()])
    };
    let read = survey("migrated", "of-migrated");
    assert!(read.status.success(), "{}", String::from_utf8_lossy(&read.stderr));
    let text = String::from_utf8(read.stdout).unwrap();
    assert!(
        text.starts_with("729 records, 928 events\n") && text.contains("what is carried and what is not"),
        "{text}"
    );
    assert!(scratch.path().join("of-migrated/record-map.tsv").is_file());

    for (folder, why) in [
        ("recipe", "recipe has no projects.toml, so it is not a fwd data folder"),
        ("unmigrated", "is of no kind that fwd writes, and 3 more such"),
    ] {
        let refused = survey(folder, folder);
        assert!(!refused.status.success());
        assert!(refused.stdout.is_empty());
        let reason = String::from_utf8(refused.stderr).unwrap();
        assert!(reason.contains(why), "{reason}");
    }
}

const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../fixtures/store-c8df01cc");
const STAND_INS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/stand-ins");

/// A run on a copy of `unmarked`, in a folder of its own with the two stand-ins, each in one of its own too.
struct ScratchRun {
    scratch: TempDir,
}

impl ScratchRun {
    fn new() -> Self {
        let scratch = TempDir::new().unwrap();
        let mut copy = Command::new("cp");
        copy.arg("-R").arg(format!("{FIXTURES}/unmarked")).arg(scratch.path().join("data"));
        assert!(copy.status().unwrap().success());
        for name in ["old-build", "judge"] {
            fs::create_dir(scratch.path().join(name)).unwrap();
            symlink(format!("{STAND_INS}/{name}.sh"), scratch.path().join(name).join("program")).unwrap();
        }
        Self { scratch }
    }

    fn at(&self, name: &str) -> PathBuf {
        self.scratch.path().join(name)
    }

    /// The command, which runs in that folder and is given everything by the paths from there.
    fn command(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_fwd-store-convert-0-10"));
        command.current_dir(self.scratch.path());
        command.args(["--from", "data", "--to", "new", "--report", "report"]);
        command.args(["--old-fwd", "old-build/program", "--judge", "judge/program"]);
        command
    }

    fn is_there(&self, name: &str) -> bool {
        let mut there = fs::read_dir(self.scratch.path()).unwrap();
        there.any(|entry| entry.unwrap().file_name().to_str().unwrap().starts_with(name))
    }
}

/// What the old build is given decides on whose data it works.
#[test]
fn a_folder_is_converted_and_the_old_build_sees_no_folder_and_no_variable_of_the_caller() {
    let conversion = ScratchRun::new();
    let of_the_caller =
        ["FWD_DATA_DIR", "FWD_RUNTIME_DIR", "FWD_DEV_RUNNER_DIR", "HOME", "TMPDIR", "FWD_PROJECT", "FWD_AS"];
    let elsewhere = conversion.at("of-the-caller");
    let run = conversion.command().envs(of_the_caller.map(|name| (name, &elsewhere))).output().unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    let printed = String::from_utf8(run.stdout).unwrap();
    assert!(printed.starts_with("531 records, 561 events\n") && printed.ends_with("\nnew is made and judged\n"));
    assert!(conversion.at("new/store-0.10.sqlite").is_file() && !conversion.is_there("new."));
    assert!(!elsewhere.exists());

    let own = |name: &str| ["PWD", "OLDPWD", "SHLVL", "_"].contains(&name) || name.starts_with("__CF");
    for call in ["serve", "migrate", "stop"] {
        let environment = fs::read_to_string(conversion.at(&format!("old-build/environment-of-{call}"))).unwrap();
        assert!(!environment.contains("of-the-caller"), "{call}: {environment}");
        let variables = environment.lines().map(|line| line.split_once('=').unwrap());
        let variables: BTreeMap<&str, &str> = variables.filter(|(name, _)| !own(name)).collect();
        assert_eq!(variables["PATH"], "/usr/bin:/bin");
        let folders: Vec<&str> = variables.keys().copied().filter(|name| *name != "PATH").collect();
        assert_eq!(folders, ["FWD_DATA_DIR", "FWD_DEV_RUNNER_DIR", "FWD_RUNTIME_DIR", "HOME", "TMPDIR"], "{call}");
        let copy = conversion.scratch.path().canonicalize().unwrap().join("new.check-");
        for folder in folders {
            assert!(variables[folder].starts_with(copy.to_str().unwrap()), "{call}: {folder}={}", variables[folder]);
        }
    }
}

#[test]
fn each_signal_that_ends_a_program_ends_a_run_with_nothing_left() {
    assert_each_signal_ends_a_run(|command| command);
}

/// Of the thread that calls it, and of the program that this then becomes. It may be called between a fork and what
/// follows it.
fn block_every_signal() {
    // SAFETY: zeroes are a `sigset_t`.
    unsafe {
        let mut blocked = std::mem::zeroed();
        libc::sigfillset(&mut blocked);
        libc::pthread_sigmask(libc::SIG_BLOCK, &blocked, std::ptr::null_mut());
    }
}

/// A process can be started with a signal blocked, which then waits until it is let through.
#[test]
fn each_signal_ends_a_run_though_the_caller_had_it_blocked() {
    assert_each_signal_ends_a_run(|command| {
        // SAFETY: each call may be made between a fork and what follows it.
        unsafe {
            command.pre_exec(|| {
                block_every_signal();
                Ok(())
            })
        }
    });
}

/// Such a signal ends the process on the spot, with nothing said, where it is let through before it has a handler.
#[test]
fn each_signal_that_was_there_before_the_run_began_ends_it_as_a_later_one_does() {
    for signal in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP] {
        let conversion = ScratchRun::new();
        let mut command = conversion.command();
        // SAFETY: each call may be made between a fork and what follows it.
        unsafe {
            command.pre_exec(move || {
                // An ignored signal is dropped and never waits, and what the caller ignores is ignored here too: SIGINT
                // in a background job of a script, SIGHUP under `nohup`.
                libc::signal(signal, libc::SIG_DFL);
                block_every_signal();
                libc::kill(libc::getpid(), signal);
                Ok(())
            });
        }
        let run = command.output().unwrap();
        let said = String::from_utf8(run.stderr).unwrap();
        assert_eq!(
            (run.status.code(), said.as_str()),
            (Some(1), "error: data is not converted: the run was asked to end before it was done\n"),
            "signal {signal}"
        );
        assert!(!conversion.is_there("new"), "signal {signal}");
    }
}

/// Of a run whose command is `started` in some way.
fn assert_each_signal_ends_a_run(started: impl Fn(&mut Command) -> &mut Command) {
    for signal in ["INT", "TERM", "HUP"] {
        let conversion = ScratchRun::new();
        // The stand-in is started by the run itself, and would hang until the limit passes.
        fs::write(conversion.at("old-build/on-migrate"), format!("kill -{signal} $PPID; sleep 600")).unwrap();
        let run = started(conversion.command().args(["--old-fwd-timeout", "60"])).output().unwrap();
        let said = String::from_utf8(run.stderr).unwrap();
        assert_eq!((run.status.code(), run.stdout.is_empty()), (Some(1), true), "{signal}: {said}");
        assert_eq!(said, "error: data is not converted: the run was asked to end before it was done\n");
        assert!(!conversion.is_there("new"), "{signal}");
        let daemon = fs::read_to_string(conversion.at("old-build/daemon.pid")).unwrap();
        let runs = Command::new("kill").args(["-0", daemon.trim()]).output().unwrap();
        assert!(!runs.status.success(), "{signal}: the daemon runs still");
    }
}

/// A run in which every file made in the report's folder, from where the stand-in runs `script`, can be neither renamed
/// nor removed, with what the run said as it failed. macOS alone lets a folder's owner rule that.
#[cfg(target_os = "macos")]
fn run_whose_files_stay_from(script: &str) -> (ScratchRun, String) {
    let conversion = ScratchRun::new();
    let rule = "/bin/chmod +a 'everyone deny delete,file_inherit,only_inherit' \"$here/../report\"";
    fs::write(conversion.at(script), rule).unwrap();
    let run = conversion.command().output().unwrap();
    // So that the scratch folder can be removed.
    let mut without_rules = Command::new("/bin/chmod");
    assert!(without_rules.args(["-R", "-N"]).arg(conversion.at("report")).status().unwrap().success());

    let said = String::from_utf8(run.stderr).unwrap();
    assert_eq!(run.status.code(), Some(1), "{said}");
    (conversion, said)
}

#[cfg(target_os = "macos")]
fn assert_left_behind_and_named((conversion, said): &(ScratchRun, String), name: &str) {
    assert!(conversion.at(&format!("report/{name}")).is_file(), "{name}: {said}");
    let left = format!("report/{name} is left behind, and can be removed: ");
    assert_eq!(said.lines().filter(|line| line.contains(&left)).count(), 1, "{name}: {said}");
}

#[cfg(target_os = "macos")]
#[test]
fn a_draft_of_the_report_that_cannot_be_removed_is_named() {
    let run = run_whose_files_stay_from("old-build/on-stop");
    for name in ["old-build.txt.draft", "refusals.txt.draft", "run.txt.draft"] {
        assert_left_behind_and_named(&run, name);
    }
}

/// The copy is made once the judge has passed the new store, and the run then fails at the account of itself, whose
/// draft cannot get its name.
#[cfg(target_os = "macos")]
#[test]
fn a_copy_of_the_new_store_that_cannot_be_removed_is_named() {
    let run = run_whose_files_stay_from("judge/on-judge");
    for name in ["store-0.10.sqlite", "store-0.10.sqlite.sha256"] {
        assert_left_behind_and_named(&run, name);
    }
}

/// It can hang for good, and a daemon of it can need a minute on a busy machine.
#[test]
fn a_call_of_the_old_build_can_take_300_seconds_or_as_long_as_the_command_is_told() {
    let conversion = ScratchRun::new();
    let told_of_it = || {
        let run = fs::read_to_string(conversion.at("report/run.txt")).unwrap();
        run.lines().find(|line| line.contains("the old build of fwd")).unwrap().to_owned()
    };
    fs::write(conversion.at("old-build/on-serve"), "exit 1").unwrap();
    assert!(!conversion.command().output().unwrap().status.success());
    assert!(told_of_it().ends_with(", each call of which has 300 seconds"));

    fs::remove_dir_all(conversion.at("report")).unwrap();
    fs::write(conversion.at("old-build/on-serve"), "sleep 600").unwrap();
    let run = conversion.command().args(["--old-fwd-timeout", "1"]).output().unwrap();
    let said = String::from_utf8(run.stderr).unwrap();
    assert!(
        !run.status.success() && said.ends_with(" did not answer on the copy of the folder in 1 seconds\n"),
        "{said}"
    );
    assert!(told_of_it().ends_with(", each call of which has 1 seconds"));
    assert!(!conversion.is_there("new"));
}

#[test]
fn a_conversion_is_not_begun_without_the_old_build_or_the_judge() {
    let conversion = ScratchRun::new();
    for (without, needed) in [(7, "--old-fwd <PROGRAM>"), (9, "--judge <PROGRAM>")] {
        let mut args: Vec<_> = conversion.command().get_args().map(ToOwned::to_owned).collect();
        args.drain(without - 1..=without);
        let mut command = Command::new(env!("CARGO_BIN_EXE_fwd-store-convert-0-10"));
        let run = command.current_dir(conversion.scratch.path()).args(args).output().unwrap();
        let said = String::from_utf8(run.stderr).unwrap();
        assert!(!run.status.success() && said.contains(needed), "{said}");
        assert!(!conversion.is_there("report"));
    }
}
