//! The page served by the cloud server, which hosts each signed-in person's projects and shows them
//! to that person alone. The page's node is an ephemeral `JwtAgent` node: it takes the server's
//! policy once it has joined, and sends the token it was made with on every request, which the
//! server's own `JwtAgent` checks. Nothing the page claims about who it is counts beyond that token.
//!
//! The web app's node presents the signed-in person's session token and acts as that person's
//! principal in the project (`boot`); the wallboard's presents the token its pairing gave it and
//! acts as no one (`wallboard_node_cloud`).

use super::restarts::{booted_against, get, named_build};
use super::{
    acting, choose, keep_projects, open, project_list, query_param, remembered, HostedProject, Unopened, Unstarted,
};
use crate::cloud_api::{Api, ApiFailure};
use ankurah_jwt_auth::{parse_claims_unverified, JwtAgent, JwtClaims, JwtContext};
use fwd_core::daemon_socket;
use fwd_core::model::{Principal, PrincipalKind, PrincipalView};
use fwd_core::ops;
use fwd_core::project_graph::ProjectGraph;
use fwd_core::query::with_string;
use leptos::prelude::*;
use send_wrapper::SendWrapper;
use std::sync::OnceLock;
use url::Url;
use web_sys::window;

/// The server's API as the signed-in person, for reading their projects again.
static API: OnceLock<SendWrapper<Api>> = OnceLock::new();

/// How long the node may take to join the server and take its catalog and policy before the page
/// says it could not: the server is across the internet, and its policy comes after the join.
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

/// Why a wallboard's node did not start.
#[cfg(feature = "wallboard")]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WallboardNodeError {
    /// The server refused the wallboard's token: the wallboard forgets it and pairs again.
    Refused,
    /// Anything else, in a sentence for whoever looks at the wallboard; the token is kept, and the
    /// wallboard tries again.
    Failed(String),
}

/// Opens the page's node, as the person whose session `api` carries, on one of `projects`, the
/// projects the server lists for them (the one `?p=` names, else the one this tab last opened,
/// else the first), and makes that person's principal in the project the one acting.
pub async fn boot(api: Api, projects: Vec<HostedProject>) -> Result<(), BootFailure> {
    // A server whose health check names no build in JSON is never offered as newer.
    let health = api.server().join("/health").expect("a path joins any server origin").to_string();
    if let Some(answer) = get(&health).await.filter(web_sys::Response::ok) {
        if let Ok(build) = named_build(answer).await {
            booted_against(health, build);
        }
    }
    project_list().set(projects.clone());
    let project =
        choose(&projects, query_param(fwd_core::route::PROJECT_PARAM).as_deref(), remembered().as_deref(), false)
            .map_err(BootFailure::Failed)?;
    let socket = socket_behind_ticket(&api, &project.id).await.map_err(|failure| match failure {
        failure if failure.refuses_credential() => BootFailure::SessionOver,
        failure => BootFailure::Failed(format!("The server did not let this page connect: {failure}")),
    })?;
    let claims = claims(api.token()).map_err(BootFailure::Failed)?;
    let credential = JwtContext::from_claims(claims.clone(), api.token().to_string());
    API.set(SendWrapper::new(api)).map_err(|_| BootFailure::Failed("the page booted twice".to_string()))?;
    open(project, JwtAgent::new_ephemeral(), &socket, credential, JOIN_TIMEOUT_MS).await.map_err(|why| {
        BootFailure::Failed(match why {
            Unopened::NotJoined(e) => format!("The server did not open your project for this page: {e}. Reload to try again."),
            Unopened::Late => format!(
                "The server did not answer within {} seconds. It may be down, or this network may block it; reload to try again.",
                JOIN_TIMEOUT_MS / 1000
            ),
            Unopened::Unstarted(unstarted) => unstarted_sentence(unstarted),
        })
    })?;
    let handle = person_handle(&claims.email);
    let display_name =
        claims.name.as_deref().map(str::trim).filter(|name| !name.is_empty()).unwrap_or(&handle).to_string();
    let graph = super::graph();
    let me = ensure_person(&graph, &claims.sub, &handle, &display_name).await.map_err(|e| {
        BootFailure::Failed(format!("The page could not find or make your principal in this project: {e}"))
    })?;
    // The person owns the project, so they belong to it, and its pickers offer them, from the start.
    ops::join(&graph, me.id())
        .await
        .map_err(|e| BootFailure::Failed(format!("The page could not record that you belong to this project: {e}")))?;
    acting().set(Some(me));
    Ok(())
}

/// The wallboard's node, presenting `token`, the wallboard token its pairing gave it, on the
/// project `project_id` names, at `server`, the server's origin as `/config.json` names it
/// (`super::start_wallboard`). The server checks the token first, when it gives the socket's
/// ticket, so that a token it no longer accepts, however it came to be kept, is refused before the
/// page reads it to make the node's credential; one it refuses later opens no graph
/// (`super::wallboard_graph`).
#[cfg(feature = "wallboard")]
pub async fn wallboard_node_cloud(server: &str, token: &str, project_id: &str) -> Result<(), WallboardNodeError> {
    let server = Url::parse(server)
        .map_err(|e| WallboardNodeError::Failed(format!("The server's address `{server}` cannot be read: {e}")))?;
    let api = Api::new(server, token.to_string());
    let socket = socket_behind_ticket(&api, project_id).await.map_err(|failure| match failure {
        failure if failure.refuses_credential() => WallboardNodeError::Refused,
        failure => WallboardNodeError::Failed(format!("The server did not let the wallboard connect: {failure}")),
    })?;
    let credential = JwtContext::from_claims(claims(token).map_err(WallboardNodeError::Failed)?, token.to_string());
    super::start_wallboard(project_id, JwtAgent::new_ephemeral(), &socket, credential)
        .await
        .map_err(|unstarted| WallboardNodeError::Failed(unstarted_sentence(unstarted)))
}

/// What the page says when its node did not start. The browser's account of a socket it would not
/// open stays out of the sentence and out of the console, since it may name the socket's address,
/// which carries the ticket.
fn unstarted_sentence(unstarted: Unstarted) -> String {
    match unstarted {
        Unstarted::NoStorage(e) => {
            // The browser's account names the store, which tells a person nothing they can act on.
            tracing::error!("the page's store did not open: {e}");
            "This browser would not let the page keep its copy of the project. In the browser's settings, allow this site to store data, then reload the page.".to_string()
        }
        Unstarted::NoSocket(_) => "This browser would not open a connection to the server.".to_string(),
        Unstarted::Twice => "The page started twice.".to_string(),
    }
}

/// The address of the project's socket for a node presenting `api`'s token: the server hands out
/// a ticket for the token, and upgrades a connection only at an address that carries one.
async fn socket_behind_ticket(api: &Api, project: &str) -> Result<String, ApiFailure> {
    let ticket = api.socket_ticket().await?;
    Ok(socket_url(api.server(), &ticket.ticket, project))
}

/// Reads the server's list of the person's projects again, and replaces the list only when it
/// changed. A read that fails keeps the list as it was: the selector is a convenience, and the
/// page's own project is unaffected either way.
pub async fn refresh_projects() {
    let Some(api) = API.get() else { return };
    if let Ok(list) = api.projects().await {
        keep_projects(list);
    }
}

/// The page's address, which a link from outside the page to one of its routes follows: this
/// page's own origin and path.
pub fn page_address() -> String {
    let location = window().map(|w| w.location());
    let origin = location.as_ref().and_then(|l| l.origin().ok()).unwrap_or_default();
    let path = location.and_then(|l| l.pathname().ok()).unwrap_or_else(|| "/".into());
    format!("{origin}{path}")
}

/// The claims of `token`, which the node presents beside the token itself: read without checking
/// the signature, since only the server holds the key that can.
fn claims(token: &str) -> Result<JwtClaims, String> {
    parse_claims_unverified(token).map_err(|e| format!("The server's token cannot be read: {e}"))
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

/// The handle a person's principal takes from their email address: its local part (before the
/// last `@`), lowercased, each character outside `a-z`, `0-9` and `-` turned to `-`, and `person`
/// when nothing is left. The MCP endpoint names the person by the same rule.
fn person_handle(email: &str) -> String {
    let local = email.rsplit_once('@').map_or(email, |(local, _)| local);
    let handle: String = local
        .chars()
        .map(|c| c.to_ascii_lowercase())
        .map(|c| if c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' { c } else { '-' })
        .collect();
    if handle.is_empty() {
        "person".to_string()
    } else {
        handle
    }
}

/// The signed-in person's principal in `graph`'s project: the person whose `auth_subject` is
/// `auth_subject`, the id of their person record on the server, made with `handle` and
/// `display_name` when the project has none yet, as `ops::ensure_principal` makes one (outside the
/// project until a write makes it belong). Two people with the same subject are refused.
async fn ensure_person(
    graph: &ProjectGraph,
    auth_subject: &str,
    handle: &str,
    display_name: &str,
) -> anyhow::Result<PrincipalView> {
    let found: Vec<PrincipalView> = graph
        .fetch::<PrincipalView>(with_string("auth_subject = ?", auth_subject)?)
        .await?
        .into_iter()
        .filter(|p| p.kind().is_ok_and(|kind| kind == PrincipalKind::Human))
        .collect();
    match found.as_slice() {
        [] => {}
        [one] => return Ok(one.clone()),
        several => anyhow::bail!("{} people of this project carry your sign-in", several.len()),
    }
    let trx = graph.begin();
    let id = trx
        .create(&Principal {
            project: graph.project(),
            kind: PrincipalKind::Human,
            handle: handle.to_string(),
            display_name: display_name.to_string(),
            auth_subject: Some(auth_subject.to_string()),
            agent_role: None,
            active: true,
            member: Some(false),
            subject: None,
            succeeded_by: None,
            serves: None,
            last_active: None,
        })
        .await?
        .id();
    trx.commit().await?;
    Ok(graph.get::<PrincipalView>(id).await?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_persons_handle_is_their_email_addresss_local_part_in_the_characters_a_handle_takes() {
        assert_eq!(person_handle("Ada.Lovelace@example.com"), "ada-lovelace");
        assert_eq!(person_handle("ada+fwd@example.com"), "ada-fwd");
        assert_eq!(person_handle("\"a@b\"@example.com"), "-a-b-", "the local part ends at the last @");
        assert_eq!(person_handle("Åsa@example.com"), "-sa");
        assert_eq!(person_handle("no-address"), "no-address");
        for nothing in ["@example.com", ""] {
            assert_eq!(person_handle(nothing), "person", "{nothing:?}");
        }
    }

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
