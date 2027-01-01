//! The node of a wallboard that a person paired with the server: it presents the token its pairing gave
//! it, reads one project with it, and acts as no one.

use super::socket_url;
use crate::cloud_api::SocketTicket;
use crate::session::{start_wallboard, Unstarted};
use ankurah_jwt_auth::{parse_claims_unverified, JwtAgent, JwtContext};
use url::Url;

/// Starts the wallboard's node, presenting `token`, the wallboard token its pairing gave it, on the
/// project `project_id` names, over the socket that `ticket` opens at `server`, the server's origin
/// as `/config.json` names it (`start_wallboard`). The server gave the ticket for that token, so it
/// has checked the token before the page reads it to make the node's credential; one it refuses later
/// opens no graph (`session::wallboard_graph`). A node that does not start is explained in a sentence
/// for whoever looks at the wallboard.
pub async fn wallboard_node_cloud(
    server: &Url,
    ticket: &SocketTicket,
    token: &str,
    project_id: &str,
) -> Result<(), String> {
    // Read without checking the signature, since only the server holds the key that can.
    let claims = parse_claims_unverified(token).map_err(|e| format!("The wallboard's token cannot be read: {e}"))?;
    let credential = JwtContext::from_claims(claims, token.to_string());
    let socket = socket_url(server, &ticket.ticket, project_id);
    start_wallboard(project_id, JwtAgent::new_ephemeral(), &socket, credential).await.map_err(sentence)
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
