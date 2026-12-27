//! A process that holds the daemon lock but that no command reaches is never taken for no daemon.
//! The daemon names itself in its lock. When its port file is gone, as macOS's temp cleaner left the
//! daemon of 2026-11-11, or before it listens, `fwd daemon status`, a command that gives up and
//! `fwd daemon stop` name the daemon by its pid, say why no command reaches it and give the `kill`
//! line that ends it; stop sends no signal and fails, and once that daemon has ended the next
//! command starts a fresh one. While a process is starting the daemon, and for as long after it took its
//! lock as a start may take, a command that gives up on it, the one that started it included, and one that
//! asks at once are told to ask again instead. A process that holds the lock naming no daemon there is
//! reported as such. The daemons a test ends are its own children, which nobody else reaps.

mod common;

use anyhow::{anyhow, Result};
use common::Scratch;
use fwd_core::daemon::{self, Autostart, LockHolder};
use fwd_core::project::{self, Paths};
use std::io::BufRead;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::{Output, Stdio};
use std::sync::mpsc::Receiver;
use std::time::Duration;

/// `fwd <args>` against the daemon of `paths`, in the checkout `repo`, with its output piped.
fn fwd(repo: &Path, paths: &Paths, args: &[&str]) -> tokio::process::Command {
    let mut command = tokio::process::Command::new(env!("CARGO_BIN_EXE_fwd"));
    command
        .args(args)
        .current_dir(repo)
        .env("FWD_RUNTIME_DIR", &paths.runtime_dir)
        .env("FWD_DATA_DIR", &paths.data_dir)
        .env_remove("FWD_HANDLE")
        .env_remove("FWD_PROJECT")
        .env_remove("FWD_AS")
        .env_remove("FWD_SCOPE")
        .env_remove("FWD_DAEMON_BIN")
        .env_remove("FWD_CLAUDE_SESSION")
        .env_remove("FWD_CLAUDE_AGENT")
        .env_remove("FWD_CLAUDE_APP_SESSION")
        .env_remove("CLAUDE_CODE_SESSION_ID")
        .env_remove("CLAUDE_CODE_HOST_SESSION_ID")
        .env_remove("RUST_LOG")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    command
}

/// What `command` prints and how it ends, where it ends within a minute. One that never gives up on a daemon
/// that does not listen is ended then, so that it fails its test rather than hold it for good.
async fn ended_within_a_minute(mut command: tokio::process::Command) -> Result<Output> {
    match tokio::time::timeout(Duration::from_secs(60), command.output()).await {
        Ok(output) => Ok(output?),
        Err(_) => Err(anyhow!("{:?} had not ended after a minute", command.as_std())),
    }
}

/// The commands that ask for the daemon at once, and neither start one nor wait for one.
const ASKING_AT_ONCE: [&[&str]; 3] = [&["daemon", "status"], &["daemon", "stop"], &["task", "list", "--no-autostart"]];

/// A launcher that spawns this build's daemon.
fn a_launcher() -> Autostart {
    Autostart::Spawn { daemon_bin: PathBuf::from(env!("CARGO_BIN_EXE_fwd")) }
}

/// A daemon this test started as its own child (`fwd daemon serve` on the folders of `paths`),
/// which nobody else reaps, so that its pid stays its own until the test has reaped it. Dropped,
/// it ends the daemon with SIGTERM unless it has exited, and reaps it, before the scratch folders
/// go: `fwd daemon stop`, which the scratch folder runs, cannot reach a daemon a test made
/// unreachable.
struct OwnDaemon {
    child: std::process::Child,
    /// Its log (standard error), read until it says it listens and then to its end on a thread.
    log: Option<std::io::Lines<std::io::BufReader<std::process::ChildStderr>>>,
}

impl OwnDaemon {
    fn start(paths: &Paths) -> Result<OwnDaemon> {
        let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_fwd"))
            .args(["daemon", "serve", "--runtime-dir"])
            .arg(&paths.runtime_dir)
            .arg("--data-dir")
            .arg(&paths.data_dir)
            .env_remove("RUST_LOG")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()?;
        let log = child.stderr.take().map(|stderr| std::io::BufReader::new(stderr).lines());
        Ok(OwnDaemon { child, log })
    }

    /// Returns once the daemon's log says it listens, and reads the rest on a thread.
    fn until_listening(&mut self) -> Result<()> {
        let mut log = self.log.take().ok_or_else(|| anyhow!("the daemon's log was read already"))?;
        loop {
            match log.next().transpose()? {
                Some(line) if line.contains("daemon listening on") => break,
                Some(_) => {}
                None => return Err(anyhow!("the daemon ended before it listened")),
            }
        }
        std::thread::spawn(move || log.for_each(drop));
        Ok(())
    }

    fn pid(&self) -> u32 {
        self.child.id()
    }

    /// Ends the daemon with SIGTERM, as the printed `kill` line does, and reaps it.
    fn end(&mut self) -> Result<std::process::ExitStatus> {
        let pid = libc::pid_t::try_from(self.child.id())?;
        // SAFETY: kill has no memory preconditions; the pid is this test's unreaped child's.
        if unsafe { libc::kill(pid, libc::SIGTERM) } != 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        Ok(self.child.wait()?)
    }
}

impl Drop for OwnDaemon {
    fn drop(&mut self) {
        if let Ok(None) = self.child.try_wait() {
            let _ = self.end();
        }
    }
}

/// macOS's temp cleaner removed the port file of a daemon that went on serving (2026-11-11). With
/// its port file gone, the daemon is named, with the `kill` line that ends it, by `fwd daemon
/// status`, by a command without autostart at once and by `fwd daemon start` at the start
/// deadline; `fwd daemon stop` stops nothing and fails saying the same. Once it has ended, a fresh
/// daemon starts.
#[tokio::test]
async fn a_daemon_whose_port_file_is_gone_is_named_with_the_line_that_ends_it() -> Result<()> {
    let dir = Scratch::new()?;
    let paths = dir.paths("run", "data");
    let repo = dir.path().join("repo");
    std::fs::create_dir_all(&repo)?;
    project::init(&paths, &repo, project::InitOptions { name: Some("held"), ..Default::default() })?;
    let mut own = OwnDaemon::start(&paths)?;
    own.until_listening()?;
    let pf = daemon::status(&paths).await?.ok_or_else(|| anyhow!("the daemon does not answer"))?.pf;
    assert_eq!(pf.pid, own.pid());
    assert_eq!(
        daemon::lock_holder(&paths)?.map(|holder| (holder.pid, holder.listening_on)),
        Some((pf.pid, Some(pf.port))),
        "the daemon names itself in its lock, with the port it listens on"
    );

    std::fs::remove_file(paths.port_file())?;
    let named = format!(
        "no command reaches the daemon (pid {pid}), which holds the daemon lock: it has listened on port {port}, but its port file is gone; ending it lets the next command start a fresh daemon:\n  kill {pid}\n",
        pid = pf.pid,
        port = pf.port
    );
    let status = fwd(&repo, &paths, &["daemon", "status"]).output().await?;
    assert_eq!((status.status.code(), String::from_utf8(status.stderr)?), (Some(7), named.clone()));
    for args in [&["--no-autostart", "task", "list"][..], &["daemon", "start"]] {
        let out = fwd(&repo, &paths, args).output().await?;
        let stderr = String::from_utf8(out.stderr)?;
        assert!(stderr.contains(&format!("Error: {named}")), "fwd {args:?} said:\n{stderr}");
        assert!(!out.status.success(), "fwd {args:?} succeeded");
    }

    let stopped = fwd(&repo, &paths, &["daemon", "stop"]).output().await?;
    let stderr = String::from_utf8(stopped.stderr)?;
    assert_eq!(stopped.status.code(), Some(1), "fwd daemon stop said:\n{stderr}");
    assert_eq!(stderr, format!("Error: `fwd daemon stop` stopped nothing, as it sends no signal: {named}"));
    assert!(stopped.stdout.is_empty(), "fwd daemon stop printed {:?}", String::from_utf8_lossy(&stopped.stdout));
    assert_eq!(own.child.try_wait()?, None, "the daemon still runs: stop signalled nothing");

    own.end()?;
    let fresh = daemon::ensure_running(&paths, &a_launcher()).await?;
    assert_ne!(fresh.pf.pid, pf.pid, "a fresh daemon serves");
    assert!(daemon::stop(&paths).await?);
    Ok(())
}

/// A process that holds the daemon lock and names no daemon there, as a daemon of an earlier build
/// does, is not taken for no daemon: `fwd daemon status` says so and exits 7, and `fwd daemon stop`
/// stops nothing and fails saying so, rather than that no daemon was running, and so does a command
/// run with `--no-autostart`. This test's process plays that daemon, holding the lock with no record
/// in it, which the commands it runs find held.
#[tokio::test]
async fn a_process_that_holds_the_lock_naming_no_daemon_is_not_taken_for_none() -> Result<()> {
    let dir = Scratch::new()?;
    let paths = dir.paths("run", "data");
    let repo = dir.path().join("repo");
    std::fs::create_dir_all(&repo)?;
    project::init(&paths, &repo, project::InitOptions { name: Some("unnamed"), ..Default::default() })?;
    let _held = daemon::try_lock(&paths.lifetime_lock())?.ok_or_else(|| anyhow!("the daemon lock is held"))?;
    let unnamed = "a process holds the daemon lock but names no daemon there that runs: a daemon of an earlier build of fwd, one that has only just taken the lock or cannot name itself, or `fwd admin restore`; `pgrep -fl 'fwd daemon serve'` lists the daemons that run";

    let status = fwd(&repo, &paths, &["daemon", "status"]).output().await?;
    assert_eq!((status.status.code(), String::from_utf8(status.stderr)?), (Some(7), format!("{unnamed}\n")));
    let stopped = fwd(&repo, &paths, &["daemon", "stop"]).output().await?;
    let stderr = String::from_utf8(stopped.stderr)?;
    assert_eq!(stopped.status.code(), Some(1), "fwd daemon stop said:\n{stderr}");
    assert_eq!(stderr, format!("Error: `fwd daemon stop` stopped nothing: {unnamed}\n"));
    let listed = fwd(&repo, &paths, &["--no-autostart", "task", "list"]).output().await?;
    assert_eq!((listed.status.code(), String::from_utf8(listed.stderr)?), (Some(1), format!("Error: {unnamed}\n")));
    Ok(())
}

/// While another command holds the bootstrap lock, starting the daemon or looking for it, and no
/// record names a daemon, `fwd daemon status` says so at once and exits 7, and `fwd daemon stop` and
/// a command run with `--no-autostart` fail saying so, rather than that no daemon runs.
#[tokio::test]
async fn another_command_holding_the_bootstrap_lock_is_reported_as_such() -> Result<()> {
    let dir = Scratch::new()?;
    let paths = dir.paths("run", "data");
    let repo = dir.path().join("repo");
    std::fs::create_dir_all(&repo)?;
    project::init(&paths, &repo, project::InitOptions { name: Some("busy"), ..Default::default() })?;
    std::fs::File::create(paths.lifetime_lock())?;
    let _bootstrap = daemon::try_lock(&paths.bootstrap_lock())?.ok_or_else(|| anyhow!("the bootstrap lock is held"))?;
    let busy = "another fwd command is starting the daemon, or looking for it as this one is; ask again";

    let status = fwd(&repo, &paths, &["daemon", "status"]).output().await?;
    assert_eq!((status.status.code(), String::from_utf8(status.stderr)?), (Some(7), format!("{busy}\n")));
    let stopped = fwd(&repo, &paths, &["daemon", "stop"]).output().await?;
    let stderr = String::from_utf8(stopped.stderr)?;
    assert_eq!(
        (stopped.status.code(), stderr),
        (Some(1), format!("Error: `fwd daemon stop` stopped nothing: {busy}\n"))
    );
    let listed = fwd(&repo, &paths, &["--no-autostart", "task", "list"]).output().await?;
    assert_eq!(
        (listed.status.code(), String::from_utf8(listed.stderr)?),
        (Some(1), format!("Error: no daemon answers yet and autostart is off: {busy}\n"))
    );
    Ok(())
}

/// Makes the settings file of `paths` a pipe, which holds the next daemon there before it listens, with the
/// daemon lock in its hands, for as long as the file received here is open: the test holds the pipe open for
/// writing and never writes. The file comes only once the daemon has opened the pipe to read, and is waited
/// for on a thread of its own, so that a daemon that fails before it reads its settings fails the test
/// rather than leave it waiting on the pipe.
fn settings_that_hold_the_daemon(paths: &Paths) -> Result<Receiver<std::io::Result<std::fs::File>>> {
    paths.ensure()?;
    let settings = paths.daemon_config_path();
    let pipe = std::ffi::CString::new(settings.as_os_str().as_bytes())?;
    // SAFETY: `pipe` is a path ended by a NUL, which mkfifo only reads.
    if unsafe { libc::mkfifo(pipe.as_ptr(), 0o600) } != 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    let (opened, held_open) = std::sync::mpsc::channel();
    std::thread::spawn(move || opened.send(std::fs::OpenOptions::new().write(true).open(settings)));
    Ok(held_open)
}

/// A daemon of the test's own on `paths` that waits before it listens, holding the daemon lock, for as long
/// as the file beside it is open.
fn stuck_before_it_listens(paths: &Paths) -> Result<(OwnDaemon, std::fs::File)> {
    let held_open = settings_that_hold_the_daemon(paths)?;
    let stuck = OwnDaemon::start(paths)?;
    Ok((stuck, held_open.recv_timeout(Duration::from_secs(60))??))
}

/// Writes the record in the daemon lock of `paths` anew, as that of a daemon that took the lock at `taken_at`.
fn has_held_the_lock_since(paths: &Paths, taken_at: i64) -> Result<()> {
    let holder = daemon::lock_holder(paths)?.ok_or_else(|| anyhow!("the lock names no daemon"))?;
    let lock = std::fs::OpenOptions::new().write(true).open(paths.lifetime_lock())?;
    LockHolder { taken_at: Some(taken_at), ..holder }.write(&lock)
}

/// A daemon stuck before it listens is named, once it has held the lock for longer than a start takes, as
/// one that has not begun to listen: it names itself in the lock before it reads its settings. Ended with
/// SIGTERM, as the printed line does, it lets the next command start a fresh daemon that answers.
#[tokio::test]
async fn a_daemon_stuck_before_it_listens_is_named_and_once_ended_replaced() -> Result<()> {
    let dir = Scratch::new()?;
    let paths = dir.paths("run", "data");
    let (mut stuck, held_open) = stuck_before_it_listens(&paths)?;

    has_held_the_lock_since(&paths, 0)?;
    let pid = stuck.pid();
    let status = fwd(dir.path(), &paths, &["daemon", "status"]).output().await?;
    assert_eq!(
        (status.status.code(), String::from_utf8(status.stderr)?),
        (Some(7), format!("no command reaches the daemon (pid {pid}), which holds the daemon lock: it has not begun to listen: it is still opening its projects, or stuck before it listens; ending it lets the next command start a fresh daemon:\n  kill {pid}\n"))
    );

    stuck.end()?;
    drop(held_open);
    std::fs::remove_file(paths.daemon_config_path())?;
    let fresh = daemon::ensure_running(&paths, &a_launcher()).await?;
    assert_ne!(fresh.pf.pid, pid, "a fresh daemon serves");
    assert!(daemon::stop(&paths).await?);
    Ok(())
}

/// While a process that starts a daemon holds the bootstrap lock, and the daemon has not begun to listen,
/// as one that opens a large store has not for longer than a command waits, a command that gives up on the
/// lock says to ask again. It does not name the daemon, whose starting is in hand, nor print the line that
/// would end it, though this one has held its own lock for longer than a start takes.
#[tokio::test]
async fn a_command_that_gives_up_on_a_daemon_another_process_is_starting_is_told_to_ask_again() -> Result<()> {
    let dir = Scratch::new()?;
    let paths = dir.paths("run", "data");
    let checkout = dir.path().join("app");
    std::fs::create_dir(&checkout)?;
    project::init(&paths, &checkout, Default::default())?;
    let _bootstrap = daemon::try_lock(&paths.bootstrap_lock())?.ok_or_else(|| anyhow!("the bootstrap lock is held"))?;
    let (_starting, _held_open) = stuck_before_it_listens(&paths)?;
    has_held_the_lock_since(&paths, 0)?;
    let listed = ended_within_a_minute(fwd(&checkout, &paths, &["task", "list"])).await?;
    let said = String::from_utf8(listed.stderr)?;
    assert!(!listed.status.success() && said.contains("ask again"), "{said}");
    assert!(!said.contains("kill"), "{said}");
    Ok(())
}

/// A command that starts the daemon itself and reaches its deadline before the daemon has begun to listen
/// says to ask again and where the log is. The commands run after it, when nobody holds the bootstrap lock
/// any more, are told to ask again too. None prints a line that would end the daemon, which then opens its
/// projects and answers the next command. The daemon is let go before anything is asserted, so that a
/// failure too leaves one that the scratch folder can stop.
#[tokio::test]
async fn a_command_whose_own_daemon_is_still_starting_is_told_to_ask_again() -> Result<()> {
    let dir = Scratch::new()?;
    let paths = dir.paths("run", "data");
    let checkout = dir.path().join("app");
    std::fs::create_dir(&checkout)?;
    project::init(&paths, &checkout, Default::default())?;
    let held_open = settings_that_hold_the_daemon(&paths)?;
    let listed = ended_within_a_minute(fwd(&checkout, &paths, &["task", "list"])).await;
    let mut asked_after = Vec::new();
    for args in ASKING_AT_ONCE {
        asked_after.push((args, ended_within_a_minute(fwd(&checkout, &paths, args)).await));
    }
    let started = daemon::lock_holder(&paths)?.map(|holder| (holder.pid, holder.listening_on));
    let held_open = held_open.recv_timeout(Duration::from_secs(60))??;
    std::fs::remove_file(paths.daemon_config_path())?;
    drop(held_open);
    let answering = daemon::ensure_running(&paths, &a_launcher()).await?;

    let listed = listed?;
    let said = String::from_utf8(listed.stderr)?;
    assert_eq!(
        (listed.status.code(), said),
        (
            Some(1),
            format!(
                "Error: a daemon is starting and does not answer yet; ask again, or see {}\n",
                paths.log_path().display()
            )
        )
    );
    for (args, out) in asked_after {
        let out = out?;
        let said = String::from_utf8(out.stderr)?;
        assert!(
            !out.status.success() && said.ends_with("a daemon is starting and does not answer yet; ask again\n"),
            "fwd {args:?}: {said}"
        );
    }
    assert_eq!(started, Some((answering.pf.pid, None)), "the daemon the command started is the one that answers");
    Ok(())
}

/// A daemon that has not begun to listen is named, with the line that ends it, only once it has held the
/// daemon lock for longer than a start takes and nobody is starting it. Until then a command that asks at
/// once and one that waits its whole deadline for the daemon, which it did not start, say to ask again and
/// print no such line. So do `fwd daemon status`, `fwd daemon stop` and a command run with `--no-autostart`,
/// however long the daemon has held the lock, while a process holds the bootstrap lock, as one that starts a
/// daemon does until the daemon answers.
#[tokio::test]
async fn a_daemon_that_has_not_begun_to_listen_is_named_only_once_it_is_no_longer_starting() -> Result<()> {
    let dir = Scratch::new()?;
    let paths = dir.paths("run", "data");
    let checkout = dir.path().join("app");
    std::fs::create_dir(&checkout)?;
    project::init(&paths, &checkout, Default::default())?;
    let (stuck, _held_open) = stuck_before_it_listens(&paths)?;
    let waits: &[&str] = &["task", "list"];
    let says = async |args: &[&str]| {
        let out = ended_within_a_minute(fwd(&checkout, &paths, args)).await?;
        let said = String::from_utf8(out.stderr)?;
        assert!(!out.status.success(), "fwd {args:?}: {said}");
        Ok::<_, anyhow::Error>(said)
    };

    for args in ASKING_AT_ONCE.into_iter().chain([waits]) {
        let said = says(args).await?;
        assert!(
            said.contains("a daemon is starting and does not answer yet; ask again") && !said.contains("kill"),
            "it has only just taken the lock, fwd {args:?}: {said}"
        );
    }

    has_held_the_lock_since(&paths, 0)?;
    let ends_it = format!("it has not begun to listen: it is still opening its projects, or stuck before it listens; ending it lets the next command start a fresh daemon:\n  kill {}\n", stuck.pid());
    for args in ASKING_AT_ONCE.into_iter().chain([waits]) {
        let said = says(args).await?;
        assert!(said.ends_with(&ends_it), "nobody is starting it, fwd {args:?}: {said}");
    }

    let _bootstrap = daemon::try_lock(&paths.bootstrap_lock())?.ok_or_else(|| anyhow!("the bootstrap lock is held"))?;
    for args in ASKING_AT_ONCE {
        let said = says(args).await?;
        assert!(
            said.contains("another fwd command is starting the daemon") && !said.contains("kill"),
            "another process is starting it, fwd {args:?}: {said}"
        );
    }
    Ok(())
}
