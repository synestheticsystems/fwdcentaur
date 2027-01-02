//! The launcher's reports when no daemon answers, or one only as the launcher gives up, `stop` on a daemon that stops answering after it
//! was found, the probe's one deadline, what a daemon says of search when it is asked again, and the bound on a
//! command's wait for its node.

use super::find::tests::{answering_daemon_that_adds, begins_to_listen_during_a_probe};
use super::holder::tests::paths;
use super::*;

fn a_launcher() -> Autostart {
    Autostart::Spawn { daemon_bin: "/nonexistent/fwd".into() }
}

/// A launcher that gives up waiting for the bootstrap lock, which another launcher holds while it
/// waits on the daemon that holds the lifetime lock, names that daemon when no command reaches it,
/// behind a probe of its own. This process holds both locks before the launcher starts.
#[tokio::test]
async fn a_launcher_that_gives_up_on_the_bootstrap_lock_names_the_daemon_no_command_reaches() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let paths = paths(dir.path());
    let lock = try_lock(&paths.lifetime_lock()).expect("the lock").expect("free");
    let holder =
        LockHolder { listening_on: Some(4242), ..LockHolder::this_process().expect("this process").expect("named") };
    holder.write(&lock).expect("written");
    let _bootstrap = try_lock(&paths.bootstrap_lock()).expect("the bootstrap lock").expect("free");

    let error = ensure_running(&paths, &a_launcher()).await.expect_err("no daemon answers");
    assert_eq!(
        error.downcast_ref::<NotAnswering>(),
        Some(&NotAnswering { holder, why: Unreached::PortFileMissing { port: 4242 } }),
        "{error:#}"
    );
}

/// A launcher whose start deadline passes while a process that names no daemon holds the lifetime
/// lock says so, with the log's path, rather than that no daemon answered.
#[tokio::test]
async fn a_launcher_at_its_deadline_names_a_lock_held_by_a_process_that_names_no_daemon() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let paths = paths(dir.path());
    let _lock = try_lock(&paths.lifetime_lock()).expect("the lock").expect("free");
    let error = ensure_running(&paths, &a_launcher()).await.expect_err("no daemon answers");
    assert!(matches!(error.downcast_ref::<NotStarted>(), Some(NotStarted::Unnamed { .. })), "{error:#}");
}

/// A launcher that gives up waiting for the bootstrap lock with no record naming a daemon says that
/// another command held that lock throughout.
#[tokio::test]
async fn a_launcher_that_gives_up_on_the_bootstrap_lock_with_no_daemon_named_says_another_command_held_it() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let paths = paths(dir.path());
    let _bootstrap = try_lock(&paths.bootstrap_lock()).expect("the bootstrap lock").expect("free");
    let error = ensure_running(&paths, &a_launcher()).await.expect_err("no daemon answers");
    assert!(matches!(error.downcast_ref::<NotStarted>(), Some(NotStarted::BootstrapHeld { .. })), "{error:#}");
}

/// A launcher that gives up waiting for the bootstrap lock is given the daemon that begins to listen
/// during the probe it makes then, which is its second.
#[tokio::test]
async fn a_launcher_that_gives_up_on_the_bootstrap_lock_is_given_a_daemon_that_begins_to_listen_then() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let paths = paths(dir.path());
    let _bootstrap = try_lock(&paths.bootstrap_lock()).expect("the bootstrap lock").expect("free");
    let pf = begins_to_listen_during_a_probe(&paths, |probes| (probes == 2).then_some(Duration::ZERO)).await;
    assert_eq!(ensure_running(&paths, &a_launcher()).await.expect("it answers").pf, pf);
}

/// A launcher whose start deadline passes during a probe is given the daemon that began to listen during
/// that probe. The probe is one made a second before the deadline, held for two.
#[tokio::test]
async fn a_launcher_at_its_deadline_is_given_a_daemon_that_begins_to_listen_during_its_last_probe() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let paths = paths(dir.path());
    let a_second = Duration::from_secs(1);
    let last = Instant::now() + START_DEADLINE - a_second;
    let pf = begins_to_listen_during_a_probe(&paths, move |_| (Instant::now() >= last).then_some(2 * a_second)).await;
    assert_eq!(ensure_running(&paths, &a_launcher()).await.expect("it answers").pf, pf);
}

/// A launcher whose daemon ends before it answers says so at its deadline: here the daemon it
/// spawns is a program that exits at once.
#[tokio::test]
async fn a_launcher_whose_daemon_ended_before_it_answered_says_so() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let paths = paths(dir.path());
    let exits = Autostart::Spawn { daemon_bin: "/usr/bin/true".into() };
    let error = ensure_running(&paths, &exits).await.expect_err("no daemon answers");
    assert!(matches!(error.downcast_ref::<NotStarted>(), Some(NotStarted::Ended { .. })), "{error:#}");
}

/// A daemon found answering that then stops answering, with the lock still held by it, is not
/// reported as none: here the daemon `stop` was given is this process, whose record holds the lock
/// and whose port file names a port nothing listens on any more.
#[tokio::test]
async fn stop_on_a_daemon_that_stopped_answering_after_it_was_found_stops_nothing() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let paths = paths(dir.path());
    let port = std::net::TcpListener::bind("127.0.0.1:0").expect("a port").local_addr().expect("its address").port();
    let this = LockHolder::this_process().expect("this process").expect("named");
    let lock = try_lock(&paths.lifetime_lock()).expect("the lock").expect("free");
    LockHolder { listening_on: Some(port), ..this }.write(&lock).expect("written");
    let pf = PortFile { port, pid: this.pid, instance_id: "found".into(), started: 0, bind: Bind::Loopback };
    write_port_file(&paths.port_file(), &pf).expect("written");
    let found = Running { pf, projects: Vec::new(), build: None, search: SearchSaid::NoField };

    let error = stop_running(&paths, &found).await.expect_err("nothing was stopped");
    match error.downcast_ref::<StoppedNothing>() {
        Some(StoppedNothing::Unreached(daemon)) => {
            assert_eq!(
                daemon.why,
                Unreached::NoValidAnswer { port, why: format!("nothing is listening on port {port}") },
                "{error:#}"
            )
        }
        _ => panic!("{error:#}"),
    }
}

/// A listener whose queue of connections is full and that accepts none: the probe ends at its
/// deadline as no answer, whether the connection waits in the queue or the reply never comes.
#[tokio::test]
async fn the_probe_ends_at_its_deadline_on_a_listener_that_accepts_nothing() {
    let socket = tokio::net::TcpSocket::new_v4().expect("a socket");
    socket.bind("127.0.0.1:0".parse().expect("an address")).expect("bound");
    let listener = socket.listen(1).expect("listening");
    let address = listener.local_addr().expect("its address");
    let _queued: Vec<_> = (0..16)
        .map_while(|_| std::net::TcpStream::connect_timeout(&address, Duration::from_millis(200)).ok())
        .collect();
    let pf = PortFile { port: address.port(), pid: 0, instance_id: "full".into(), started: 0, bind: Bind::Loopback };
    let probe = http(&pf, "GET", "/health", None, Duration::from_millis(300));
    let answer = tokio::time::timeout(Duration::from_secs(10), probe).await.expect("the probe kept to its deadline");
    let error = answer.expect_err("nothing answers");
    assert!(error.is::<NoAnswer>(), "{error:#}");
}

/// The daemon that is asked again how its search stands says it. One whose port nothing listens on any more, and
/// one whose port another daemon has taken, is gone.
#[tokio::test]
async fn a_daemon_says_again_how_its_search_stands_and_one_that_is_gone_is_told_from_it() {
    let pf = answering_daemon_that_adds(std::process::id(), serde_json::json!({ "search": null })).await;
    assert_eq!(search_said(&pf).await.expect("it answers"), Some(SearchSaid::NotUnderstood));
    let without_the_field = answering_daemon_that_adds(std::process::id(), serde_json::json!({})).await;
    assert_eq!(search_said(&without_the_field).await.expect("it answers"), Some(SearchSaid::NoField));

    let started_again = PortFile { instance_id: "the one before".into(), ..pf.clone() };
    assert_eq!(search_said(&started_again).await.expect("another answers"), None);
    let port = std::net::TcpListener::bind("127.0.0.1:0").expect("a port").local_addr().expect("its address").port();
    assert_eq!(search_said(&PortFile { port, ..pf }).await.expect("nothing listens"), None);
}

/// Whatever listens on the daemon's port and answers no health check as a daemon does, or none at all, is not
/// taken for a daemon that is gone.
#[tokio::test]
async fn an_answer_that_is_no_health_or_that_does_not_come_is_an_error_and_not_a_daemon_that_is_gone() {
    let told = |answers: Option<&'static str>| async move {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("a port");
        let port = listener.local_addr().expect("its address").port();
        let pf = PortFile { port, pid: 1, instance_id: "asked".into(), started: 0, bind: Bind::Loopback };
        let listens = async {
            let (mut stream, _) = listener.accept().await.expect("a request");
            let _ = stream.read(&mut [0; 1024]).await;
            match answers {
                Some(answer) => stream.write_all(answer.as_bytes()).await.expect("answered"),
                None => std::future::pending().await,
            }
            drop(stream);
            std::future::pending::<()>().await
        };
        tokio::select! {
            said = search_said(&pf) => said,
            () = listens => unreachable!("it listens for good"),
        }
    };
    for (answers, says) in [
        (Some("HTTP/1.1 200 OK\r\n\r\nno health at all"), "parsing the daemon's health check"),
        (Some("HTTP/1.1 404 Not Found\r\n\r\nno such page"), "the health check was refused (404): no such page"),
        (None, "the daemon did not answer GET /health"),
    ] {
        let error = told(answers).await.expect_err("it is no daemon's answer");
        assert!(error.to_string().starts_with(says), "{answers:?}: {error:#}");
    }
}

/// A daemon that keeps the socket open and never answers a command's first queries leaves the
/// command's node waiting for good: the wait ends at its bound, and says which daemon did not
/// answer.
#[tokio::test]
async fn a_command_whose_daemon_never_answers_its_first_queries_says_so_once_the_bound_has_passed() {
    let wait = ready_within(Duration::from_millis(300), std::future::pending(), 4242);
    let ended = tokio::time::timeout(Duration::from_secs(10), wait).await.expect("the wait kept to its bound");
    assert_eq!(
        ended.expect_err("the node was never ready").to_string(),
        "the daemon on port 4242 did not answer this command's first queries within 300ms"
    );
}
