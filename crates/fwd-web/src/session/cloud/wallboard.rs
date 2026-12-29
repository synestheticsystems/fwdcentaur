//! The node of a wallboard that a person paired with the server: it presents the token its pairing gave
//! it, reads one project with it, and acts as no one.

use crate::cloud_api::{Api, ApiFailure};
use crate::session::{start_wallboard, Unstarted};
use ankurah_jwt_auth::{parse_claims_unverified, JwtAgent, JwtContext};
use fwd_core::daemon_socket;
use url::Url;

/// Why a wallboard's node did not start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WallboardNodeError {
    /// The server refused the wallboard's token: the wallboard forgets it and pairs again.
    Refused,
    /// Anything else, in a sentence for whoever looks at the wallboard; the token is kept, and the
    /// wallboard tries again.
    Failed(String),
}

/// The wallboard's node, presenting `token`, the wallboard token its pairing gave it, on the
/// project `project_id` names, at `server`, the server's origin as `/config.json` names it
/// (`start_wallboard`). The server checks the token first, when it gives the socket's ticket, so
/// that a token it no longer accepts, however it came to be kept, is refused before the page reads
/// it to make the node's credential; one it refuses later opens no graph (`session::wallboard_graph`).
pub async fn wallboard_node_cloud(server: &Url, token: &str, project_id: &str) -> Result<(), WallboardNodeError> {
    let api = Api::new(server.clone(), token.to_string());
    let socket = socket_behind_ticket(&api, project_id).await.map_err(|failure| {
        if failure.refuses_credential() {
            return WallboardNodeError::Refused;
        }
        WallboardNodeError::Failed(format!("The server did not let the wallboard connect: {failure}"))
    })?;
    // Read without checking the signature, since only the server holds the key that can.
    let claims = parse_claims_unverified(token)
        .map_err(|e| WallboardNodeError::Failed(format!("The wallboard's token cannot be read: {e}")))?;
    let credential = JwtContext::from_claims(claims, token.to_string());
    start_wallboard(project_id, JwtAgent::new_ephemeral(), &socket, credential)
        .await
        .map_err(|unstarted| WallboardNodeError::Failed(sentence(unstarted)))
}

/// What the wallboard says when its node did not start. The browser's account of a socket it would
/// not open is left out, since it may name the socket's address, which carries the ticket.
fn sentence(unstarted: Unstarted) -> String {
    match unstarted {
        Unstarted::NoStorage(e) => {
            format!("This browser would not let the wallboard keep its copy of the project: {e}")
        }
        Unstarted::NoSocket(_) => "This browser would not open a connection to the server".into(),
        Unstarted::Twice => "The wallboard's node already started".into(),
    }
}

/// The address of the project's socket for a node presenting `api`'s token: the server hands out
/// a ticket for the token, and upgrades a connection only at an address that carries one.
async fn socket_behind_ticket(api: &Api, project: &str) -> Result<String, ApiFailure> {
    let ticket = api.socket_ticket().await?;
    Ok(socket_url(api.server(), &ticket.ticket, project))
}

/// The project's socket at the server: the server's origin as a websocket address, secure when
/// the server is, then `/s/` and the ticket, then the path the daemon gives each project's socket,
/// which the server keeps (Ankurah's connector appends `/ws` to the whole).
fn socket_url(server: &Url, ticket: &str, project: &str) -> String {
    let mut address = server.clone();
    let scheme = if server.scheme() == "https" { "wss" } else { "ws" };
    address.set_scheme(scheme).expect("http and https become ws and wss");
    address
        .path_segments_mut()
        .expect("an http origin has a path")
        .clear()
        .extend(["s", ticket])
        .extend(daemon_socket::base_path(project).split('/').filter(|segment| !segment.is_empty()));
    address.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_projects_socket_is_behind_its_ticket_at_the_servers_origin_securely_when_the_server_is() {
        let project = "6f1c2c7e-4a43-4d8e-9a36-0c3a9d1b2e10";
        let path = daemon_socket::base_path(project);
        let at = |server: &str, ticket: &str| socket_url(&Url::parse(server).unwrap(), ticket, project);
        assert_eq!(at("https://svc.example.com", "tK7_x-9"), format!("wss://svc.example.com/s/tK7_x-9{path}"));
        assert_eq!(at("http://127.0.0.1:8180/", "tK7_x-9"), format!("ws://127.0.0.1:8180/s/tK7_x-9{path}"));
        // A ticket stays one segment of the path whatever it holds.
        assert_eq!(at("https://svc.example.com", "a/b?c"), format!("wss://svc.example.com/s/a%2Fb%3Fc{path}"));
    }
}
