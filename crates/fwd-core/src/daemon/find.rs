//! What this runtime directory's daemon is, for a command that asks: one that answers; one that is
//! starting; one that holds the lifetime lock and that no command reaches, named by its record
//! ([`super::holder`]); a process that holds the lock and names no daemon there; another command busy
//! starting the daemon or looking for it; or none. `fwd daemon status`, `fwd daemon stop`, a command run
//! with `--no-autostart` and a launcher at its deadline all classify here, so that none of them says
//! that no daemon runs while a process holds the lock, and a `kill` line is printed only for a
//! process just verified, behind a probe that has just failed.

use super::holder::{lock_holder, LockHolder};
use super::{probe, try_lock, Probe, Running, Unanswered};
use crate::now_ms;
use crate::project::Paths;
use anyhow::Result;
use std::fs::File;
use std::time::Duration;

/// How long after it took the lifetime lock a daemon that has not begun to listen counts as starting, and
/// so is not named with the line that ends it; after that it counts as stuck. A first start on a large
/// store has taken eleven seconds, and one beside builds that share the processors takes several times as
/// long as one alone: the bound is that of a command's wait for its node ([`super::READY_TIMEOUT`]), which
/// the same load stretches.
const STARTING_FOR: Duration = Duration::from_secs(60);

/// This runtime directory's daemon, as [`find`] finds it.
#[derive(Debug)]
pub enum Found {
    /// A daemon answers as the port file names it.
    Answering(Running),
    /// The lifetime lock names a daemon that took it lately and has not begun to listen.
    Starting,
    /// The lifetime lock names the daemon that holds it, which no command reaches.
    Unreached(NotAnswering),
    /// A process holds the lifetime lock and names no daemon there that runs.
    Unnamed,
    /// Another command holds the bootstrap lock, starting the daemon or looking for it, and no daemon
    /// that has listened holds the lifetime lock.
    Busy,
    /// No process holds the lifetime lock: no daemon runs.
    Absent,
}

/// Finds this runtime directory's daemon, without waiting and without starting one. Whether a
/// process that no record names holds the lifetime lock only the lock tells, by being taken for a
/// moment, so that is asked only under the bootstrap lock ([`classify`]); while another command
/// holds that, the answer is [`Found::Busy`]. So it is of a daemon that has not begun to listen, which
/// whoever holds the bootstrap lock may be starting, on a large store for a while: to name it would hand
/// the line that ends it to every command that asks meanwhile. For the same reason one is
/// [`Found::Starting`], once nobody holds the bootstrap lock, until it has held the lifetime lock for
/// [`STARTING_FOR`]: the command that started it may have given up waiting for it.
pub async fn find(paths: &Paths) -> Result<Found> {
    let unanswered = match probe(paths).await? {
        Probe::Answering(running) => return Ok(Found::Answering(running)),
        Probe::Unanswered(unanswered) => unanswered,
    };
    match recorded(paths, &unanswered).await? {
        Some(Recorded::Answering(running)) => return Ok(Found::Answering(running)),
        Some(Recorded::Unreached(daemon)) if daemon.why != Unreached::NotListening => {
            return Ok(Found::Unreached(daemon))
        }
        Some(Recorded::Starting | Recorded::Unreached(_)) | None => {}
    }
    // A lifetime lock that was never created was never held; nothing in fwd removes it.
    if !paths.lifetime_lock().exists() {
        return Ok(Found::Absent);
    }
    let Some(bootstrap) = try_lock(&paths.bootstrap_lock())? else { return Ok(Found::Busy) };
    let unanswered = match probe(paths).await? {
        Probe::Answering(running) => return Ok(Found::Answering(running)),
        Probe::Unanswered(unanswered) => unanswered,
    };
    Ok(match classify(paths, &bootstrap, &unanswered).await? {
        LockHeld::Named(Recorded::Answering(running)) => Found::Answering(running),
        LockHeld::Named(Recorded::Starting) => Found::Starting,
        LockHeld::Named(Recorded::Unreached(daemon)) => Found::Unreached(daemon),
        LockHeld::Unnamed => Found::Unnamed,
        LockHeld::Free => Found::Absent,
    })
}

/// Who holds the lifetime lock, as [`classify`] tells.
#[derive(Debug)]
pub(super) enum LockHeld {
    /// The daemon its record names, verified.
    Named(Recorded),
    /// A process that names no daemon there.
    Unnamed,
    /// No process.
    Free,
}

/// Who holds the lifetime lock, for a caller that holds the bootstrap lock (`_bootstrap`, the
/// proof) and whose probe has just found no daemon answering (`unanswered`): the daemon the lock's
/// record names, verified, or else whoever the lock itself says, tried once. Trying it takes it for
/// a moment, and a daemon starting in that moment would find it held and exit; launchers spawn only
/// under the bootstrap lock, so under it none is starting.
pub(super) async fn classify(paths: &Paths, _bootstrap: &File, unanswered: &Unanswered) -> Result<LockHeld> {
    if let Some(daemon) = recorded(paths, unanswered).await? {
        return Ok(LockHeld::Named(daemon));
    }
    Ok(match try_lock(&paths.lifetime_lock())? {
        Some(_) => LockHeld::Free,
        None => LockHeld::Unnamed,
    })
}

/// The daemon the lifetime lock's record names, verified ([`recorded`]).
#[derive(Debug)]
pub(super) enum Recorded {
    /// It answers now, though it did not answer the caller's probe.
    Answering(Running),
    /// It has not begun to listen, and took the lock less than [`STARTING_FOR`] ago.
    Starting,
    /// No command reaches it.
    Unreached(NotAnswering),
}

/// The daemon the lifetime lock's record names, verified, for a caller whose probe has just found no
/// daemon answering (`unanswered`); `None` when the record names no daemon that runs ([`lock_holder`]).
pub(super) async fn recorded(paths: &Paths, unanswered: &Unanswered) -> Result<Option<Recorded>> {
    let Some(holder) = lock_holder(paths)? else { return Ok(None) };
    let mut why = Unreached::of(&holder, unanswered);
    if why == Unreached::NotListening && holder.took_the_lock_within(STARTING_FOR, now_ms()) {
        return Ok(Some(Recorded::Starting));
    }
    // The caller's probe is older than the record, and any other reason than this one means that it asked
    // some other daemon or none, so this one may have begun to listen in between. It writes its port file
    // before its record: a probe made now finds one that listens, which would otherwise be named with the
    // line that ends it.
    if !matches!(why, Unreached::NoValidAnswer { .. }) {
        why = match probe(paths).await? {
            Probe::Answering(running) => return Ok(Some(Recorded::Answering(running))),
            Probe::Unanswered(unanswered) => Unreached::of(&holder, &unanswered),
        };
        if !holder.runs()? {
            return Ok(None);
        }
    }
    Ok(Some(Recorded::Unreached(NotAnswering { holder, why })))
}

/// A daemon that holds the daemon lock, by its record, and that no command reaches.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("no command reaches the daemon (pid {pid}), which holds the daemon lock: {why}; ending it lets the next command start a fresh daemon:\n  kill {pid}", pid = .holder.pid)]
pub struct NotAnswering {
    pub holder: LockHolder,
    pub why: Unreached,
}

/// Why no command reaches the daemon that holds the daemon lock, as the probe found it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unreached {
    /// It has not begun to listen, and is not known to have taken the lock lately ([`Recorded::Starting`]): it
    /// is still opening its projects, or stuck before it listens.
    NotListening,
    /// It has listened on `port`, and its port file is missing.
    PortFileMissing { port: u16 },
    /// It has listened on `port`, and the port file names another process.
    PortFileNamesAnother { port: u16, other_pid: u32, other_port: u16 },
    /// Its port file names it, on `port`, and the probe there failed for `why`.
    NoValidAnswer { port: u16, why: String },
}

impl Unreached {
    /// Why no command reaches `holder`, by what a probe that failed found. The port file counts as the
    /// holder's when it names the holder's pid and, once the holder has recorded its port, that port.
    fn of(holder: &LockHolder, unanswered: &Unanswered) -> Unreached {
        match (unanswered, holder.listening_on) {
            (Unanswered::Failed { pf, why }, recorded)
                if pf.pid == holder.pid && recorded.is_none_or(|port| port == pf.port) =>
            {
                Unreached::NoValidAnswer { port: pf.port, why: why.clone() }
            }
            (_, None) => Unreached::NotListening,
            (Unanswered::NoPortFile, Some(port)) => Unreached::PortFileMissing { port },
            (Unanswered::Failed { pf, .. }, Some(port)) => {
                Unreached::PortFileNamesAnother { port, other_pid: pf.pid, other_port: pf.port }
            }
        }
    }
}

impl std::fmt::Display for Unreached {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Unreached::NotListening => {
                f.write_str("it has not begun to listen: it is still opening its projects, or stuck before it listens")
            }
            Unreached::PortFileMissing { port } => write!(f, "it has listened on port {port}, but its port file is gone"),
            Unreached::PortFileNamesAnother { port, other_pid, other_port } => write!(
                f,
                "it has listened on port {port}, but the port file now names another process, pid {other_pid}, port {other_port}"
            ),
            Unreached::NoValidAnswer { port, why } => {
                write!(f, "it gives no valid answer on port {port}, which its port file names: {why}")
            }
        }
    }
}

/// A process holds the daemon lock and names no daemon there that runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("a process holds the daemon lock but names no daemon there that runs: a daemon of an earlier build of fwd, one that has only just taken the lock or cannot name itself, or `fwd admin restore`; `pgrep -fl 'fwd daemon serve'` lists the daemons that run")]
pub struct Unnamed;

/// A daemon holds the daemon lock and has not begun to listen, and a start may still take that long.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("a daemon is starting and does not answer yet; ask again")]
pub struct Starting;

/// Another command holds the bootstrap lock.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("another fwd command is starting the daemon, or looking for it as this one is; ask again")]
pub struct Busy;

/// Why `fwd daemon stop` stopped nothing although a daemon or a process holds the daemon lock: it
/// stops only a daemon that answers and takes the stop, and sends no signal.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum StoppedNothing {
    /// A daemon that is starting, which takes no stop before it listens.
    #[error("`fwd daemon stop` stopped nothing: {0}")]
    Starting(Starting),
    /// The daemon the lock names, which no command reaches.
    #[error("`fwd daemon stop` stopped nothing, as it sends no signal: {0}")]
    Unreached(NotAnswering),
    /// A process that names no daemon there.
    #[error("`fwd daemon stop` stopped nothing: {0}")]
    Unnamed(Unnamed),
    /// Another command busy starting the daemon or looking for it.
    #[error("`fwd daemon stop` stopped nothing: {0}")]
    Busy(Busy),
    /// A daemon that answers but did not take the stop.
    #[error(
        "`fwd daemon stop` stopped nothing: the daemon (pid {pid}) answers on port {port} but did not take the stop"
    )]
    DidNotTakeTheStop { pid: u32, port: u16 },
}

impl StoppedNothing {
    /// What `fwd daemon stop` reports for `found`: `Ok(false)` when no daemon runs.
    pub(super) fn for_found(found: Found) -> Result<bool> {
        Err(match found {
            Found::Absent => return Ok(false),
            Found::Answering(running) => {
                StoppedNothing::DidNotTakeTheStop { pid: running.pf.pid, port: running.pf.port }
            }
            Found::Starting => StoppedNothing::Starting(Starting),
            Found::Unreached(daemon) => StoppedNothing::Unreached(daemon),
            Found::Unnamed => StoppedNothing::Unnamed(Unnamed),
            Found::Busy => StoppedNothing::Busy(Busy),
        }
        .into())
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::daemon::holder::tests::{ended_pid, paths, record_of};
    use crate::daemon::{write_port_file, Bind, PortFile};
    use std::time::Instant;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    fn port_file(pid: u32, port: u16) -> PortFile {
        PortFile { port, pid, instance_id: "a-daemon".into(), started: 0, bind: Bind::Loopback }
    }

    /// What [`find`] finds where nobody holds the bootstrap lock, for a test that asks more than once. Each
    /// ask takes that lock and lets it go, and a child another test is spawning, which starts with a copy of
    /// this process's open files, can hold it for a moment longer: the next ask then says that another
    /// command is busy, and is made again.
    async fn found_with_no_start_in_hand(paths: &Paths) -> Found {
        let asked = Instant::now();
        loop {
            match find(paths).await.expect("found") {
                Found::Busy if asked.elapsed() < Duration::from_secs(10) => {
                    tokio::time::sleep(Duration::from_millis(5)).await
                }
                Found::Busy => panic!("the bootstrap lock stayed held for ten seconds, by no part of this test"),
                found => return found,
            }
        }
    }

    /// One reason for each state of the record and of what the probe found, each saying what was
    /// observed.
    #[test]
    fn the_reason_says_what_the_probe_found() {
        let this = LockHolder::this_process().expect("this process").expect("named");
        let failed = |pf: PortFile| Unanswered::Failed { pf, why: "nothing is listening on port 4242".into() };
        assert_eq!(Unreached::of(&this, &Unanswered::NoPortFile), Unreached::NotListening);

        let listening = LockHolder { listening_on: Some(4242), ..this };
        assert_eq!(Unreached::of(&listening, &Unanswered::NoPortFile), Unreached::PortFileMissing { port: 4242 });
        let other = ended_pid();
        assert_eq!(
            Unreached::of(&listening, &failed(port_file(other, 4343))),
            Unreached::PortFileNamesAnother { port: 4242, other_pid: other, other_port: 4343 }
        );
        assert_eq!(
            Unreached::of(&listening, &failed(port_file(this.pid, 4343))),
            Unreached::PortFileNamesAnother { port: 4242, other_pid: this.pid, other_port: 4343 },
            "a port file with this pid but another port than the record's is not this daemon's"
        );
        let why = Unreached::of(&listening, &failed(port_file(this.pid, 4242)));
        assert_eq!(
            NotAnswering { holder: listening, why }.to_string(),
            format!(
                "no command reaches the daemon (pid {pid}), which holds the daemon lock: it gives no valid answer on port 4242, which its port file names: nothing is listening on port 4242; ending it lets the next command start a fresh daemon:\n  kill {pid}",
                pid = this.pid
            )
        );
    }

    /// A daemon on a port of its own that answers the probe as `pid`, for as long as the test's runtime runs,
    /// and the port file that names it.
    async fn answering_daemon(pid: u32) -> PortFile {
        answering_daemon_that_adds(pid, serde_json::json!({})).await
    }

    /// [`answering_daemon`], one whose health has the fields of `added` too.
    pub(in crate::daemon) async fn answering_daemon_that_adds(pid: u32, added: serde_json::Value) -> PortFile {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("a port");
        let pf = port_file(pid, listener.local_addr().expect("its address").port());
        let mut health = serde_json::json!({ "pid": pid, "instance_id": pf.instance_id });
        let added = added.as_object().expect("fields").clone();
        health.as_object_mut().expect("fields").extend(added);
        let health = health.to_string();
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let mut request = [0; 1024];
                let read = stream.read(&mut request).await.expect("a request");
                let body = if request[..read].starts_with(b"GET /health ") { &health } else { "[]" };
                let answer = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}", body.len());
                stream.write_all(answer.as_bytes()).await.expect("answered");
            }
        });
        pf
    }

    /// A daemon of another build answers all the same, whatever its health says of search, and whatever else is
    /// in it that no build knows. What it says of search is told apart: nothing, what this build cannot read,
    /// and how it stands.
    #[tokio::test]
    async fn a_daemon_answers_whatever_its_health_says_of_search_and_whatever_else_it_says() {
        use crate::search_contract::health::search_health::{SearchHealth, SearchSaid, TableLevel, TableState};
        use crate::search_contract::health::words_state::{WordsLevel, WordsState};
        use serde_json::json;

        let words = WordsState { level: WordsLevel::CatchingUp, reason: None, last_level_ms: None, unreadable: 0 };
        let vectors = TableState { level: TableLevel::Open, reason: None };
        let stands = SearchHealth { words, vectors, embedder: None, vector_index: None };
        let stands_written = json!({
            "words": {"level": "catching_up", "reason": null, "last_level_ms": null, "unreadable": 0},
            "vectors": {"level": "open", "reason": null},
        });
        for (added, search) in [
            (json!({}), SearchSaid::NoField),
            (json!({"asked_of_no_build": {"by": 1}}), SearchSaid::NoField),
            (json!({"search": null}), SearchSaid::NotUnderstood),
            (json!({"search": {"words": {"level": "asleep"}}}), SearchSaid::NotUnderstood),
            (json!({"search": stands_written, "asked_of_no_build": 1}), SearchSaid::Stands(stands)),
        ] {
            let dir = tempfile::tempdir().expect("a temp dir");
            let paths = paths(dir.path());
            let pf = answering_daemon_that_adds(std::process::id(), added.clone()).await;
            write_port_file(&paths.port_file(), &pf).expect("written");
            match find(&paths).await.expect("found") {
                Found::Answering(running) => assert_eq!((running.pf, running.search), (pf, search), "{added}"),
                other => panic!("a daemon answers with {added}: {other:?}"),
            }
        }
    }

    /// A daemon that began to listen after the caller's probe, and before its record was read, is found
    /// answering, whether that probe found no port file or one that an earlier daemon left: it is not
    /// named with the line that ends it.
    #[tokio::test]
    async fn a_daemon_that_began_to_listen_after_the_probe_is_found_answering() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let paths = paths(dir.path());
        let bootstrap = try_lock(&paths.bootstrap_lock()).expect("the bootstrap lock").expect("free");
        let lock = try_lock(&paths.lifetime_lock()).expect("the lock").expect("free");
        let this = LockHolder::this_process().expect("this process").expect("named");
        let pf = answering_daemon(this.pid).await;
        write_port_file(&paths.port_file(), &pf).expect("written");
        LockHolder { listening_on: Some(pf.port), ..this }.write(&lock).expect("written");

        let left_behind =
            Unanswered::Failed { pf: port_file(ended_pid(), 4343), why: "nothing is listening on port 4343".into() };
        for earlier in [Unanswered::NoPortFile, left_behind] {
            match classify(&paths, &bootstrap, &earlier).await.expect("classified") {
                LockHeld::Named(Recorded::Answering(running)) => assert_eq!(running.pf, pf),
                other => panic!("found {other:?} where the probe had found {earlier:?}"),
            }
        }
    }

    /// This process as a daemon that has just taken the lifetime lock and does not listen yet, beside the port
    /// file an earlier daemon left. It begins to listen during one probe of the port that file names: the
    /// first for which `begins`, given how many have come with it, gives how long that probe is then held.
    /// Its port file, as it stands from then on.
    pub(in crate::daemon) async fn begins_to_listen_during_a_probe(
        paths: &Paths,
        mut begins: impl FnMut(usize) -> Option<Duration> + Send + 'static,
    ) -> PortFile {
        let lock = try_lock(&paths.lifetime_lock()).expect("the lock").expect("free");
        let this = LockHolder::this_process().expect("this process").expect("named");
        this.write(&lock).expect("written");
        let left_behind = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("a port");
        let port = left_behind.local_addr().expect("its address").port();
        write_port_file(&paths.port_file(), &port_file(ended_pid(), port)).expect("written");
        let pf = answering_daemon(this.pid).await;
        let (port_path, listening) = (paths.port_file(), pf.clone());
        tokio::spawn(async move {
            let mut probes = 0;
            loop {
                let _connection = left_behind.accept().await.expect("a probe");
                probes += 1;
                if let Some(held_for) = begins(probes) {
                    tokio::time::sleep(held_for).await;
                    write_port_file(&port_path, &listening).expect("written");
                    LockHolder { listening_on: Some(listening.port), ..this }.write(&lock).expect("written");
                }
            }
        });
        pf
    }

    /// A daemon that begins to listen while [`find`] looks for it is found answering: during the probe it
    /// makes first, or during the one it makes under the bootstrap lock.
    #[tokio::test]
    async fn a_daemon_that_begins_to_listen_while_it_is_looked_for_is_found_answering() {
        for during in [1, 2] {
            let dir = tempfile::tempdir().expect("a temp dir");
            let paths = paths(dir.path());
            let pf =
                begins_to_listen_during_a_probe(&paths, move |probes| (probes == during).then_some(Duration::ZERO))
                    .await;
            match found_with_no_start_in_hand(&paths).await {
                Found::Answering(running) => assert_eq!(running.pf, pf),
                other => panic!("found {other:?} where it began to listen during probe {during}"),
            }
        }
    }

    /// A daemon that ends while it is asked once more is named to no one: its pid may be another process's by
    /// the time the line that ends it is run.
    #[tokio::test]
    async fn a_daemon_that_ends_while_it_is_asked_once_more_is_not_named() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let paths = paths(dir.path());
        let lock = try_lock(&paths.lifetime_lock()).expect("the lock").expect("free");
        let mut ending = std::process::Command::new("sleep").arg("60").spawn().expect("a child");
        let holder = LockHolder { listening_on: Some(4242), ..record_of(ending.id()) };
        holder.write(&lock).expect("written");
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("a port");
        let port = listener.local_addr().expect("its address").port();
        write_port_file(&paths.port_file(), &port_file(ended_pid(), port)).expect("written");
        let asked = tokio::spawn(async move {
            let _connection = listener.accept().await.expect("the probe asks");
            ending.kill().expect("ended");
            ending.wait().expect("the child exits");
        });

        let found = recorded(&paths, &Unanswered::NoPortFile).await.expect("the record");
        let asked = tokio::time::timeout(Duration::from_secs(10), asked).await;
        asked.expect("it is asked once more").expect("and ended");
        assert!(found.is_none(), "found {found:?} where the daemon has ended");
    }

    /// Only the lock says whether a process holds it: one whose record names no daemon that runs,
    /// or that wrote none, is told apart from no daemon at all.
    #[tokio::test]
    async fn a_lock_held_by_a_process_that_names_no_daemon_is_not_taken_for_no_daemon() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let never_made = Paths { runtime_dir: dir.path().join("never made"), data_dir: dir.path().join("data") };
        assert!(
            matches!(found_with_no_start_in_hand(&never_made).await, Found::Absent),
            "no runtime folder, so no lock"
        );
        // Made, never locked: a lock this process has let go of can stay held for a moment by a
        // child another test is spawning, which starts with a copy of this process's open files.
        let free = paths(&dir.path().join("free"));
        File::create(free.lifetime_lock()).expect("the lock file");
        assert!(matches!(found_with_no_start_in_hand(&free).await, Found::Absent), "a lock no one holds");

        let paths = paths(&dir.path().join("held"));
        let lock = try_lock(&paths.lifetime_lock()).expect("the lock").expect("free");
        assert!(matches!(found_with_no_start_in_hand(&paths).await, Found::Unnamed), "a held lock with no record");
        let this = LockHolder::this_process().expect("this process").expect("named");
        LockHolder { pid: ended_pid(), ..this }.write(&lock).expect("written");
        assert!(
            matches!(found_with_no_start_in_hand(&paths).await, Found::Unnamed),
            "a held lock naming an ended process"
        );
        this.write(&lock).expect("written");
        let found = found_with_no_start_in_hand(&paths).await;
        assert!(matches!(found, Found::Starting), "found {found:?} where the lock names this process, just now");
        let of_an_earlier_build = LockHolder { taken_at: None, ..this };
        of_an_earlier_build.write(&lock).expect("written");
        match found_with_no_start_in_hand(&paths).await {
            Found::Unreached(daemon) => {
                assert_eq!((daemon.holder, daemon.why), (of_an_earlier_build, Unreached::NotListening))
            }
            other => panic!("found {other:?} where the lock names this process and not since when"),
        }
    }

    /// While another command holds the bootstrap lock, `find` neither waits for it nor tries the
    /// lifetime lock, which is free here: trying it would answer that no daemon runs.
    #[tokio::test]
    async fn another_command_holding_the_bootstrap_lock_is_busy() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let paths = paths(dir.path());
        File::create(paths.lifetime_lock()).expect("the lock file");
        let _bootstrap = try_lock(&paths.bootstrap_lock()).expect("the bootstrap lock").expect("free");
        assert!(matches!(find(&paths).await.expect("found"), Found::Busy));
    }

    /// While another command holds the bootstrap lock, a daemon that has not begun to listen is not named,
    /// since that command may be starting it; one that has listened is, once a probe made after its record was
    /// read finds no answer either.
    #[tokio::test]
    async fn of_the_daemons_no_command_reaches_one_that_may_be_starting_is_busy() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let paths = paths(dir.path());
        let lock = try_lock(&paths.lifetime_lock()).expect("the lock").expect("free");
        let _bootstrap = try_lock(&paths.bootstrap_lock()).expect("the bootstrap lock").expect("free");
        let this = LockHolder::this_process().expect("this process").expect("named");
        LockHolder { listening_on: Some(4242), ..this }.write(&lock).expect("written");
        match find(&paths).await.expect("found") {
            Found::Unreached(daemon) => assert_eq!(daemon.why, Unreached::PortFileMissing { port: 4242 }),
            other => panic!("found {other:?} where the daemon has listened"),
        }
        this.write(&lock).expect("written");
        let found = find(&paths).await.expect("found");
        assert!(matches!(found, Found::Busy), "found {found:?} where the daemon has not begun to listen");
    }
}
