//! The page of a server that people sign in to, which shows each person their own projects alone.
//! The page's node is an ephemeral `JwtAgent` node: it takes the server's policy once it has joined,
//! and sends the person's token with every request, which the server checks. Nothing the page says
//! about who it is counts beyond that token.
//!
//! The page has no sign-in yet, so `boot` opens nothing and says so.

#[cfg(feature = "wallboard")]
pub mod wallboard;

use super::restarts::{booted_against, get, named_build};
use super::{choose, open, own_address, project_list, query_param, remembered, HostedProject, Unopened, Unstarted};
use ankurah_jwt_auth::{parse_claims_unverified, JwtAgent, JwtContext};
use leptos::prelude::*;

/// Where the server that served the page answers its health check.
const HEALTH: &str = "/health";

/// How long the node may take to join the server and take its policy before the page says it could
/// not: the server is across the internet, and its policy comes after the join.
const JOIN_TIMEOUT_MS: i32 = 20_000;

/// Refuses, since no one can sign in to the page.
pub async fn boot() -> Result<(), String> {
    Err("This page cannot sign you in yet, so it has no project to open.".into())
}

/// Opens the page's node, as the person whose token `token` is, on one of `projects`, the projects
/// the server lists for them (the one `?p=` names, else the one this tab last opened, else the
/// first), at the socket that `socket_of` gives for that project's id.
#[expect(dead_code, reason = "a sign-in gives the token, the projects and the socket, and the page has none yet")]
async fn boot_as(
    token: &str,
    projects: Vec<HostedProject>,
    socket_of: impl FnOnce(&str) -> String,
) -> Result<(), String> {
    if let Some(answer) = get(HEALTH).await.filter(web_sys::Response::ok) {
        match named_build(answer).await {
            Ok(build) => booted_against(HEALTH.to_string(), build)?,
            Err(why) => tracing::warn!("{why}; the page cannot tell when the server restarts on another build"),
        }
    }
    project_list().set(projects.clone());
    let project =
        choose(&projects, query_param(fwd_core::route::PROJECT_PARAM).as_deref(), remembered().as_deref(), false)?;
    // Read without checking the signature, since only the server holds the key that can.
    let claims = parse_claims_unverified(token).map_err(|e| format!("The server's token cannot be read: {e}"))?;
    let credential = JwtContext::from_claims(claims, token.to_string());
    let socket = socket_of(&project.id);
    open(project, JwtAgent::new_ephemeral(), &socket, credential, JOIN_TIMEOUT_MS).await.map_err(|why| match why {
        Unopened::Unstarted(Unstarted::NoStorage(e)) => {
            format!("This browser would not let the page keep its copy of the project: {e}")
        }
        Unopened::Unstarted(Unstarted::NoSocket(_)) => "This browser would not open a connection to the server.".into(),
        Unopened::Unstarted(Unstarted::Twice) => "The page started twice.".into(),
        Unopened::NotJoined(e) => format!("The server did not open your project for this page: {e}."),
        Unopened::Late => format!("The server did not answer within {} seconds.", JOIN_TIMEOUT_MS / 1000),
    })
}

/// Leaves the list of projects as the page booted with it.
pub async fn refresh_projects() {}

/// The page's address, which a link from outside the page to one of its routes follows.
pub fn page_address() -> String {
    own_address()
}
