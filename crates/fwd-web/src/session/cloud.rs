//! The page of a server that people sign in to, which shows each person their own projects alone.
//! The page's node is an ephemeral `JwtAgent` node: it takes the server's policy once it has joined,
//! and sends the person's token with every request, which the server checks. Nothing the page says
//! about who it is counts beyond that token. It acts as the person's principal in the project it
//! shows ([`boot`]).

#[cfg(feature = "wallboard")]
pub mod wallboard;

use super::restarts::{booted_against, build_in};
use super::{
    acting, choose, graph, keep_projects, open, own_address, project_list, query_param, remembered, write,
    HostedProject, Unopened, Unstarted,
};
use crate::cloud_api::{Api, ApiFailure};
use crate::http::{self, Method};
use ankurah_jwt_auth::{parse_claims_unverified, JwtAgent, JwtContext};
use fwd_core::{daemon_socket, ops, signed_in};
use leptos::prelude::*;
use send_wrapper::SendWrapper;
use std::sync::OnceLock;
use url::Url;

/// The server's API as the signed-in person, for reading their projects again.
static API: OnceLock<SendWrapper<Api>> = OnceLock::new();

/// Where the server that served the page answers its health check.
const HEALTH: &str = "/health";

/// How long the node may take to join the server and take its policy before the page says it could
/// not: the server is across the internet, and its policy comes after the join.
const JOIN_TIMEOUT_MS: i32 = 20_000;

/// Why the signed-in person's node did not open their project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BootFailure {
    /// The server no longer accepts the person's session, as when it has expired: they sign in
    /// again.
    SessionOver,
    /// Anything else, in a sentence for the person, who reloads to try again.
    Failed(String),
}

impl From<String> for BootFailure {
    fn from(reason: String) -> BootFailure {
        BootFailure::Failed(reason)
    }
}

/// Opens the page's node, as the person whose session `api` carries, on one of `projects`, the
/// projects the server lists for them (the one `?p=` names, else the one this tab last opened, else
/// the first), and makes that person's principal in the project the one acting.
pub async fn boot(api: Api, projects: Vec<HostedProject>) -> Result<(), BootFailure> {
    if let Ok(http::Answer { status: 200, body }) = http::send(Method::Get, HEALTH, None, None).await {
        match build_in(&body) {
            Ok(build) => booted_against(HEALTH.to_string(), build)?,
            Err(why) => tracing::warn!("{why}; the page cannot tell when the server restarts on another build"),
        }
    }
    project_list().set(projects.clone());
    let project =
        choose(&projects, query_param(fwd_core::route::PROJECT_PARAM).as_deref(), remembered().as_deref(), false)?;
    // Read without checking the signature, since only the server holds the key that can.
    let claims = parse_claims_unverified(api.token()).map_err(|e| format!("The server's token cannot be read: {e}"))?;
    let credential = JwtContext::from_claims(claims.clone(), api.token().to_string());
    let socket = socket_behind_ticket(&api, &project.id).await.map_err(|failure| {
        if failure.refuses_credential() {
            return BootFailure::SessionOver;
        }
        BootFailure::Failed(format!("The server did not let this page connect: {failure}"))
    })?;
    API.set(SendWrapper::new(api)).map_err(|_| STARTED_TWICE.to_string())?;
    open(project, JwtAgent::new_ephemeral(), &socket, credential, JOIN_TIMEOUT_MS).await.map_err(unopened_sentence)?;

    let handle = signed_in::handle(&claims.email);
    let display_name = claims.name.as_deref().map(str::trim).filter(|name| !name.is_empty()).unwrap_or(&handle);
    let graph = graph();
    let me = write(signed_in::ensure_principal(&graph, &claims.sub, &handle, display_name))
        .await
        .map_err(|e| format!("The page could not find or make your principal in this project: {e}"))?;
    // The person owns the project, so they belong to it, and its pickers offer them, from the start.
    write(ops::join(&graph, me.id()))
        .await
        .map_err(|e| format!("The page could not record that you belong to this project: {e}"))?;
    acting().set(Some(me));
    Ok(())
}

const STARTED_TWICE: &str = "The page started twice.";

/// What the page says when its node did not open the project.
fn unopened_sentence(why: Unopened) -> String {
    match why {
        Unopened::NotJoined(e) => {
            format!("The server did not open your project for this page: {e}. Reload to try again.")
        }
        Unopened::Late => format!(
            "The server did not answer within {} seconds. It may be down, or this network may block it; reload to try again.",
            JOIN_TIMEOUT_MS / 1000
        ),
        Unopened::Unstarted(Unstarted::NoStorage(e)) => {
            // The browser's account names the store, which tells a person nothing they can act on.
            tracing::error!("the page's store did not open: {e}");
            "This browser would not let the page keep its copy of the project. In the browser's settings, allow this site to store data, then reload the page.".to_string()
        }
        Unopened::Unstarted(Unstarted::NoSocket(_)) => {
            "This browser would not open a connection to the server.".to_string()
        }
        Unopened::Unstarted(Unstarted::Twice) => STARTED_TWICE.to_string(),
    }
}

/// Reads the server's list of the person's projects again. A read that fails keeps the list as it
/// was: the selector is a convenience, and the page's own project is unaffected either way.
pub async fn refresh_projects() {
    let Some(api) = API.get() else { return };
    if let Ok(list) = api.projects().await {
        keep_projects(list);
    }
}

/// The page's address, which a link from outside the page to one of its routes follows.
pub fn page_address() -> String {
    own_address()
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
