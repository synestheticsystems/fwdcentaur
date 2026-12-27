//! The refusal of a client built for another generation of the daemon's store, at the path where it
//! asks for its socket.

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};

/// A client built for another store than the daemon keeps, by the path at which it asks for its
/// socket, which would read or write the store wrongly (`fwd_core::daemon_socket` says how).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ClientOfAnotherGeneration {
    /// Built for the daemons that kept a store per project.
    PerProjectStores,
    /// Built for the one store before it held the Commons' kept mint, the first generation of
    /// `fwd_core::daemon_socket::GENERATION`.
    BeforeTheKeptMint,
    /// Built for the one store before its repositories moved onto the Commons' models, the second
    /// generation.
    BeforeCommonsRepositories,
    /// Built for the one store in the format before Ankurah 0.10, the third generation.
    BeforeAnkurah010,
    /// Built for the `cloud` line's store, the fourth generation, which is no older than this
    /// daemon's.
    CloudLine,
}

impl ClientOfAnotherGeneration {
    pub(super) const ALL: [Self; 5] = [
        Self::PerProjectStores,
        Self::BeforeTheKeptMint,
        Self::BeforeCommonsRepositories,
        Self::BeforeAnkurah010,
        Self::CloudLine,
    ];

    /// The route at which such a client asks for its socket.
    pub(super) fn path(self) -> &'static str {
        match self {
            Self::PerProjectStores => "/p/{project}/ws",
            Self::BeforeTheKeptMint => "/p/{project}/one-store/ws",
            Self::BeforeCommonsRepositories => "/p/{project}/one-store/2/ws",
            Self::BeforeAnkurah010 => "/p/{project}/one-store/3/ws",
            Self::CloudLine => "/p/{project}/one-store/4/ws",
        }
    }

    /// What such a client is told, whatever project it names: why it is refused, and what to do.
    fn refusal(self) -> &'static str {
        match self {
            Self::PerProjectStores => "This fwd daemon keeps every project in one store, and this client's build of fwd is older than the daemon's: restart it, or reload this page, from the build the daemon runs.\n",
            Self::BeforeTheKeptMint => "This fwd daemon's store holds the Commons' kept mint, and this client's build of fwd is older than the daemon's: restart it, or reload this page, from the build the daemon runs.\n",
            Self::BeforeCommonsRepositories => "This fwd daemon's store keeps its repositories on the Commons' models, and this client's build of fwd is older than the daemon's: restart it, or reload this page, from the build the daemon runs.\n",
            Self::BeforeAnkurah010 => "This fwd daemon's store is in the format that began with Ankurah 0.10, and this client's build of fwd is older than the daemon's: restart it, or reload this page, from the build the daemon runs.\n",
            Self::CloudLine => "This client's build of fwd is of the cloud line, whose store is another than this fwd daemon's: restart it, or reload this page, from the build the daemon runs.\n",
        }
    }

    /// The refusal: `410 Gone`, since the socket is gone from this path for good, unlike the
    /// socket's `404` for a project the daemon does not host. No status stops such clients sooner,
    /// since none of them reads it: a command's Ankurah client fails its first attempt on any
    /// answer but `101` and the command ends with it, a `fwd watch` that was running keeps trying,
    /// at most every 30 s, until its ten-minute outage limit ends it, and a page's browser hides the
    /// answer from it while its connector tries again, at most every 10 s.
    pub(super) fn refuse(self) -> Response {
        (StatusCode::GONE, self.refusal()).into_response()
    }
}

#[cfg(test)]
mod tests {
    use crate::serve::tests::{state, HERE};
    use crate::serve::*;

    /// One socket upgrade to `path`, sent as Ankurah's clients send it over a real connection to
    /// the listener on `port`, so that an upgrade can succeed: the answer's status line, and its
    /// body (none when the socket opened).
    async fn upgrade_over_tcp(port: u16, path: &str) -> (String, String) {
        use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
        let connection = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.expect("a connection");
        let mut answer = BufReader::new(connection);
        let head = format!(
            "GET {path} HTTP/1.1\r\nHost: {HERE}\r\nConnection: Upgrade\r\nUpgrade: websocket\r\n\
             Sec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n"
        );
        answer.get_mut().write_all(head.as_bytes()).await.expect("the request is sent");
        let mut status = String::new();
        answer.read_line(&mut status).await.expect("a status line");
        let mut length = 0;
        loop {
            let mut line = String::new();
            answer.read_line(&mut line).await.expect("a header");
            match line.split_once(':') {
                _ if line == "\r\n" => break,
                Some((name, value)) if name.eq_ignore_ascii_case("content-length") => {
                    length = value.trim().parse().expect("a length");
                }
                _ => {}
            }
        }
        let mut body = vec![0; length];
        answer.read_exact(&mut body).await.expect("the body");
        (status.trim_end().to_string(), String::from_utf8(body).expect("a text body"))
    }

    /// A client built for another store asks for its socket where the daemons of that store serve it,
    /// at the per-project socket or at the one store's of another generation, and is refused with
    /// `410 Gone` and the sentence saying why and what to do, whatever project it names, so that it
    /// never reads this store; a client of this build asks at the path of the fifth generation, and
    /// its socket opens.
    #[tokio::test]
    async fn a_client_of_another_generation_is_refused_at_its_socket_and_this_builds_socket_opens() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let state = state(dir.path(), Bind::Loopback).await;
        let project = NamedProject { id: Uuid::new_v4(), name: "test".into() };
        let hosted = host_project(&state.paths, &state.node, &project).await.expect("the project is hosted");
        state.projects.write().expect("projects lock").insert(project.id, Slot::Open(Arc::new(hosted)));
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.expect("a listener");
        let port = listener.local_addr().expect("the listener's address").port();
        // The peer's address as `serve` gives it, which Ankurah's upgrade reads from the request
        // itself, where `MockConnectInfo` puts nothing.
        let app = router(state).into_make_service_with_connect_info::<SocketAddr>();
        let server = tokio::spawn(async move { axum::serve(listener, app).await });

        let refused = [
            ("/p/{project}/ws", "This fwd daemon keeps every project in one store, and this client's build of fwd is older than the daemon's: restart it, or reload this page, from the build the daemon runs.\n"),
            ("/p/{project}/one-store/ws", "This fwd daemon's store holds the Commons' kept mint, and this client's build of fwd is older than the daemon's: restart it, or reload this page, from the build the daemon runs.\n"),
            ("/p/{project}/one-store/2/ws", "This fwd daemon's store keeps its repositories on the Commons' models, and this client's build of fwd is older than the daemon's: restart it, or reload this page, from the build the daemon runs.\n"),
            ("/p/{project}/one-store/3/ws", "This fwd daemon's store is in the format that began with Ankurah 0.10, and this client's build of fwd is older than the daemon's: restart it, or reload this page, from the build the daemon runs.\n"),
            ("/p/{project}/one-store/4/ws", "This client's build of fwd is of the cloud line, whose store is another than this fwd daemon's: restart it, or reload this page, from the build the daemon runs.\n"),
        ];
        for (path, refusal) in refused {
            for named in [project.id, Uuid::nil()] {
                let path = path.replace("{project}", &named.to_string());
                let answer = upgrade_over_tcp(port, &path).await;
                assert_eq!(answer, ("HTTP/1.1 410 Gone".to_string(), refusal.to_string()), "{path}");
            }
        }
        assert_eq!(daemon_socket::base_path(project.id), format!("/p/{}/one-store/5", project.id));
        assert_eq!(
            upgrade_over_tcp(port, &format!("{}/ws", daemon_socket::base_path(project.id))).await,
            ("HTTP/1.1 101 Switching Protocols".to_string(), String::new())
        );
        server.abort();
    }
}
