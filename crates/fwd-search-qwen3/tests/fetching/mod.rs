//! Where a fetch would go in a test. The library that runs the model has a download client compiled in, so
//! whatever a test asks of this crate, it asks within one of these two calls.
//!
//! The variables that client goes by, and those that name a proxy, point at a listener on this machine,
//! which closes what connects to it and counts it. So code that fetches where it should not reaches that
//! listener and no network. It finds nothing kept from an earlier fetch, since the client's cache is an
//! empty folder.

use std::io::ErrorKind;
use std::net::TcpListener;
use std::panic::resume_unwind;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;
use std::{env, thread};

/// What `act` gives, which must ask for no connection.
pub fn without_a_fetch<T: Send>(act: impl FnOnce() -> T + Send) -> T {
    let (given, connections) = connections_during(act);
    assert_eq!(connections, 0, "connections to where a fetch would go");
    given
}

/// What `act` gives, and how many connections it asked for.
pub fn connections_during<T: Send>(act: impl FnOnce() -> T + Send) -> (T, usize) {
    // The variables are the whole process's, so one act is watched at a time.
    static WATCHED: Mutex<()> = Mutex::new(());
    let _one_at_a_time = WATCHED.lock().unwrap_or_else(PoisonError::into_inner);

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let empty_cache = tempfile::tempdir().unwrap();
    for name in ["HF_ENDPOINT", "ALL_PROXY", "HTTPS_PROXY", "HTTP_PROXY", "all_proxy", "https_proxy", "http_proxy"] {
        env::set_var(name, &address);
    }
    for name in ["HF_HOME", "FASTEMBED_CACHE_DIR"] {
        env::set_var(name, empty_cache.path());
    }
    for name in ["NO_PROXY", "no_proxy"] {
        env::remove_var(name);
    }

    thread::scope(|scope| {
        let acting = scope.spawn(act);
        let mut connections = 0;
        loop {
            // Asked first, so that whatever connected before the end is still counted after it.
            let over = acting.is_finished();
            connections += waiting(&listener);
            if over {
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }
        (acting.join().unwrap_or_else(|panic| resume_unwind(panic)), connections)
    })
}

/// How many connections wait at `listener`, each of which is closed.
fn waiting(listener: &TcpListener) -> usize {
    let mut connections = 0;
    loop {
        match listener.accept() {
            Ok(_) => connections += 1,
            Err(error) if error.kind() == ErrorKind::WouldBlock => return connections,
            Err(error) => panic!("the listener takes no more connections: {error}"),
        }
    }
}
