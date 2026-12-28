//! What only the daemon's page does: it finds the daemon and the projects it hosts, boots on one of
//! them, and picks who acts.
//!
//! Boot order: check that the daemon answers `/health` and note the build it names, list the
//! projects it hosts, pick one (the one the URL names with `?p=<uuid>`, else the one this tab
//! last opened while the daemon still has it open, else the first that opened), open a fresh
//! IndexedDB database for it, connect to that project's socket, wait for the node to join the
//! daemon and finish initializing, open the project's graph, through which every read and
//! write goes (`fwd_core::project_graph`), remember the project for this tab, install the
//! reactive_graph bridge, then pick the acting principal: `?as=<handle>` in the URL, otherwise
//! the project's person. The daemon is the page's own origin, which serves the page, unless
//! `?daemon=http://127.0.0.1:<port>` names it on a page no daemon serves: the VS Code webview
//! runs the page from the extension's own files, so its origin is not the daemon's. The
//! selection lives in the query string because the page's router owns the fragment (`#/inbox`
//! and the rest). Every failure becomes a sentence that names the cause and the command that
//! fixes it, and the page tells whoever embeds it how it is doing (`announce`). A page keeps
//! running when the daemon restarts, so each time its connection comes back it asks `/health`
//! again, and offers to load the new page when the daemon now runs another build
//! (`follow_restarts`).

use super::restarts::{named_build, BOOTED_ON};
use super::{
    acting, choose, fresh_database, graph, join, project_list, query_param, HostedProject, CHOSEN, CLIENT, GRAPH,
    LOCKED, NODE, PROJECT,
};
use ankurah::{EntityId, Node, PermissiveAgent};
use ankurah_signals::{CurrentObserver, ReactiveGraphObserver};
use ankurah_storage_indexeddb_wasm::IndexedDBStorageEngine;
use ankurah_websocket_client_wasm::WebsocketClient;
use fwd_core::daemon_socket;
use fwd_core::model::PrincipalView;
use fwd_core::naming;
use fwd_core::ops;
use leptos::prelude::*;
use send_wrapper::SendWrapper;
use std::sync::{Arc, OnceLock};
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;
use web_sys::window;

/// The daemon's address when `?daemon=` named it (checked at boot), for reading `/projects` again.
pub(super) static DAEMON: OnceLock<Option<String>> = OnceLock::new();

/// Reads the daemon's project list again, from the address the page booted with, and replaces
/// the list only when it changed. A read that fails keeps the list as it was: the selector is a
/// convenience, and the page's own project is unaffected either way.
pub async fn refresh_projects() {
    let daemon = DAEMON.get().cloned().flatten();
    if let Ok(list) = hosted_projects(daemon.as_deref()).await {
        let projects = project_list();
        if projects.with_untracked(|current| *current != list) {
            projects.set(list);
        }
    }
}

/// The page's address, which a link from outside the page to one of its routes follows, as `fwd ui
/// --no-open` prints it without a project: the daemon's, where `?daemon=` named it, since the VS
/// Code webview's page is the extension's copy, which no browser tab opens; else this page's own.
pub fn page_address() -> String {
    if let Some(Some(daemon)) = DAEMON.get() {
        return format!("{daemon}/");
    }
    let location = window().map(|w| w.location());
    let origin = location.as_ref().and_then(|l| l.origin().ok()).unwrap_or_default();
    let path = location.and_then(|l| l.pathname().ok()).unwrap_or_else(|| "/".into());
    format!("{origin}{path}")
}

pub async fn boot() -> Result<(), String> {
    let w = window().ok_or("This page has no window to run in.")?;
    let session = w.session_storage().ok().flatten();
    let remembered = session.as_ref().and_then(|s| s.get_item(CHOSEN).ok().flatten()).filter(|v| !v.is_empty());
    let locked = query_param("lock").is_some_and(|v| v == "1");
    let protocol = w.location().protocol().unwrap_or_default();
    let daemon = match query_param("daemon") {
        Some(given) => daemon_param(&protocol, &given)?,
        None => None,
    };
    let _ = DAEMON.set(daemon.clone());
    let daemon = daemon.as_deref();

    let health = match fetch(daemon, "/health").await {
        Some(response) if response.ok() => response,
        _ => return Err(not_answering(daemon)),
    };
    let build = named_build(health).await;
    let projects = hosted_projects(daemon).await?;
    // Kept before anything else can fail, so the error card can offer the other projects.
    let booted_twice = || "the page booted twice".to_string();
    project_list().set(projects.clone());
    LOCKED.set(locked).map_err(|_| booted_twice())?;
    match build {
        Ok(build) => BOOTED_ON.set(build).map_err(|_| booted_twice())?,
        Err(why) => tracing::warn!("{why}; the page cannot tell when the daemon restarts on another build"),
    }
    let project =
        choose(&projects, query_param(fwd_core::route::PROJECT_PARAM).as_deref(), remembered.as_deref(), locked)?;
    if let Some(error) = &project.error {
        return Err(format!(
            "The daemon could not open the project {}: {error}. `fwd daemon logs` shows why.",
            project.name
        ));
    }

    let storage = IndexedDBStorageEngine::open(&fresh_database(&project.id).await)
        .await
        .map_err(|e| format!("This browser refused IndexedDB storage for the page: {e}"))?;
    let node = Node::new(Arc::new(storage), PermissiveAgent::new());
    let client = WebsocketClient::new(node.clone(), &ws_url(daemon, &project.id))
        .map_err(|e| format!("The page could not open its connection to the daemon: {e}"))?;
    let graph = join(&node, &project.id).await?;
    if let Some(session) = &session {
        let _ = session.set_item(CHOSEN, &project.id);
    }
    NODE.set(node).map_err(|_| booted_twice())?;
    GRAPH.set(graph).map_err(|_| booted_twice())?;
    CLIENT.set(SendWrapper::new(client)).map_err(|_| booted_twice())?;
    PROJECT.set(project).map_err(|_| booted_twice())?;
    // From here on, every Ankurah signal read inside a Leptos closure registers a dependency.
    CurrentObserver::set(ReactiveGraphObserver::new());
    let principal = choose_principal().await?;
    acting().set(Some(principal));
    Ok(())
}

/// The wallboard's node: one ephemeral browser node for the page's whole life, on the project the
/// wallboard's configuration names by its id. Its connector starts even while no daemon answers,
/// since the connector retries. Unlike `boot`, it asks no `/health`, lists no projects, acts as no
/// principal, sets no deadline for joining and never reloads for a new daemon build. Its IndexedDB
/// database is a cache for this page load, not a durable node's store.
#[cfg(feature = "wallboard")]
pub async fn wallboard_node(project_id: &str) -> Result<(), String> {
    let storage = IndexedDBStorageEngine::open(&fresh_database(project_id).await)
        .await
        .map_err(|e| format!("The browser could not open its graph cache: {e}"))?;
    let node = Node::new(Arc::new(storage), PermissiveAgent::new());
    let client = WebsocketClient::new(node.clone(), &ws_url(None, project_id))
        .map_err(|e| format!("The graph connection could not start: {e}"))?;
    NODE.set(node).map_err(|_| "The wallboard node already started")?;
    CLIENT.set(SendWrapper::new(client)).map_err(|_| "The wallboard connection already started")?;
    // The wallboard lists no projects, so it knows the project by no name, and shows none.
    let project = HostedProject { id: project_id.into(), name: String::new(), error: None };
    PROJECT.set(project).map_err(|_| "The wallboard project already opened")?;
    CurrentObserver::set(ReactiveGraphObserver::new());
    Ok(())
}

/// The daemon's address from `?daemon=`, on a page whose own origin (`protocol`) is neither
/// `http:` nor `https:`: the VS Code webview's page, whose origin is `vscode-webview:`. A page
/// served over HTTP was served by the daemon (or by a dev server proxying to it) and reaches it at
/// its own origin, so there the parameter is ignored: a crafted link must not point the daemon's
/// own page at another port on this machine, which would then receive whatever the person writes.
fn daemon_param(protocol: &str, given: &str) -> Result<Option<String>, String> {
    if matches!(protocol, "http:" | "https:") {
        tracing::warn!("ignored ?daemon={given}: a page served over {protocol} reaches the daemon at its own origin");
        return Ok(None);
    }
    daemon_address(given).map(Some)
}

/// The daemon's address from `?daemon=`: `http://`, a name of this machine (`127.0.0.1`,
/// `localhost` or `[::1]`) and a port, nothing more. Honoured only on a page no daemon serves
/// (`daemon_param`): the VS Code webview, which passes it, always reaches a daemon on its own
/// machine; an address elsewhere would let a crafted link send another server whatever the person
/// writes.
fn daemon_address(given: &str) -> Result<String, String> {
    let refuse = || {
        format!("The page's `daemon` parameter must name a daemon on this machine, such as http://127.0.0.1:<port>, not `{given}`.")
    };
    let rest = given.strip_prefix("http://").ok_or_else(refuse)?;
    let authority = rest.strip_suffix('/').unwrap_or(rest);
    let (host, port) = authority.rsplit_once(':').ok_or_else(refuse)?;
    let this_machine = matches!(host, "127.0.0.1" | "localhost" | "[::1]");
    let port_given = port.parse::<u16>().is_ok_and(|p| p != 0);
    if !this_machine || !port_given {
        return Err(refuse());
    }
    Ok(format!("http://{authority}"))
}

/// Why the page cannot show anything when the daemon does not answer, and what to run. At the
/// page's own address a fresh page from `fwd ui` finds the daemon wherever it listens now; at an
/// address `?daemon=` named (the VS Code webview), the page cannot tell a daemon that is down from
/// one that refuses the page's origin (the browser hides a refused answer), so it names both.
fn not_answering(daemon: Option<&str>) -> String {
    match daemon {
        None => "The daemon at this address is not answering. Run `fwd ui` (or `fwd ui --lan` for a phone) to open a fresh page.".into(),
        Some(address) => format!(
            "The daemon at {address} is not answering, or does not let this page in. `fwd daemon start` starts it (run `fwd daemon stop` first when a daemon from an older build is running); then open this page again."
        ),
    }
}

/// `GET path` from the daemon: at `daemon` when `?daemon=` named it, else on the page's own
/// origin. `None` when the request did not complete: nothing answered, or, from another origin,
/// the daemon's answer did not let this page read it.
pub(super) async fn fetch(daemon: Option<&str>, path: &str) -> Option<web_sys::Response> {
    let url = format!("{}{path}", daemon.unwrap_or_default());
    let response = JsFuture::from(window()?.fetch_with_str(&url)).await.ok()?;
    response.dyn_into().ok()
}

async fn hosted_projects(daemon: Option<&str>) -> Result<Vec<HostedProject>, String> {
    let response = fetch(daemon, "/projects").await.ok_or_else(|| not_answering(daemon))?;
    if response.status() != 200 {
        return Err(format!("The daemon refused the page's request for its projects (HTTP {}).", response.status()));
    }
    let text = match response.text() {
        Ok(promise) => JsFuture::from(promise).await.ok().and_then(|t| t.as_string()),
        Err(_) => None,
    }
    .ok_or("The daemon's project list could not be read.")?;
    let list: serde_json::Value =
        serde_json::from_str(&text).map_err(|e| format!("The daemon's project list is not JSON: {e}"))?;
    Ok(list
        .as_array()
        .map(|items| {
            items
                .iter()
                .map(|p| HostedProject {
                    id: p["id"].as_str().unwrap_or_default().to_string(),
                    name: p["name"].as_str().unwrap_or_default().to_string(),
                    error: p["error"].as_str().map(str::to_string),
                })
                .collect()
        })
        .unwrap_or_default())
}

/// The project's socket, at the base path `fwd_core::daemon_socket` names (the connector appends
/// `/ws`): at the daemon `?daemon=` named, else on the page's own origin, since the daemon serves
/// both the page and the sockets. A trunk dev server proxies `/p/` to the daemon, so the page's own
/// origin holds there too.
fn ws_url(daemon: Option<&str>, project: &str) -> String {
    let path = daemon_socket::base_path(project);
    if let Some(address) = daemon {
        // `daemon_address` admits `http://` addresses only.
        return format!("ws://{}{path}", address.trim_start_matches("http://"));
    }
    let location = window().expect("no window").location();
    let host = location.host().unwrap_or_else(|_| "127.0.0.1".into());
    let protocol = location.protocol().unwrap_or_else(|_| "http:".into());
    let scheme = if protocol == "https:" { "wss" } else { "ws" };
    format!("{scheme}://{host}{path}")
}

/// `?as=` wins: a principal's id, as `fwd --as <name> ui` writes it so that it names one principal
/// however many share the name, or a name, read as every typed name is (`fwd_core::naming`), so a
/// name two or more principals of the project share is refused, listing them; otherwise the
/// project's person: the first by handle of the active people who belong to the project, else of
/// the active people.
async fn choose_principal() -> Result<PrincipalView, String> {
    let graph = graph();
    if let Some(named) = query_param("as") {
        let none = if named.parse::<EntityId>().is_ok() { "id" } else { "handle" };
        return naming::principal_named(&graph, &named, None)
            .await
            .map_err(|e| format!("{e}."))?
            .ok_or_else(|| format!("No principal has the {none} `{named}`."));
    }
    // `active` is filtered here, not in the predicate: a boolean literal in a predicate misses
    // entities that arrived over the wire (Ankurah 0.9.3; docs/design/data-model.md).
    let mut humans: Vec<PrincipalView> = graph
        .fetch::<PrincipalView>("kind = 'human'")
        .await
        .map_err(|e| format!("could not list the project's people: {e}"))?
        .into_iter()
        .filter(|p| p.active().unwrap_or(false))
        .collect();
    humans.sort_by_key(|p| (!ops::belongs(p), p.handle().unwrap_or_default()));
    humans
        .into_iter()
        .next()
        .ok_or_else(|| "This project has no person yet: run `fwd init` in the repository first.".to_string())
}

#[cfg(test)]
mod tests {
    use super::{daemon_address, daemon_param};

    #[test]
    fn only_a_page_no_daemon_serves_takes_the_daemons_address_from_its_url() {
        let local = "http://127.0.0.1:4242";
        assert_eq!(daemon_param("vscode-webview:", local), Ok(Some(local.to_string())));
        for served in ["http:", "https:"] {
            assert_eq!(daemon_param(served, local), Ok(None), "a page served over {served} ignores it");
            assert_eq!(daemon_param(served, "http://evil.example:4242"), Ok(None));
        }
        assert!(daemon_param("vscode-webview:", "http://evil.example:4242").is_err());
    }

    #[test]
    fn the_daemon_parameter_names_a_daemon_on_this_machine_and_nothing_else() {
        for given in ["http://127.0.0.1:4242", "http://127.0.0.1:4242/", "http://localhost:4242", "http://[::1]:4242"] {
            assert_eq!(daemon_address(given).as_deref(), Ok(given.trim_end_matches('/')), "{given}");
        }
        for given in [
            "https://127.0.0.1:4242",
            "ws://127.0.0.1:4242",
            "127.0.0.1:4242",
            "http://127.0.0.1",
            "http://127.0.0.1:0",
            "http://127.0.0.1:4242/p",
            "http://127.0.0.1:4242?x=1",
            "http://evil.example:4242",
            "http://127.0.0.1.evil.example:4242",
            "http://me@127.0.0.1:4242",
        ] {
            assert!(daemon_address(given).is_err(), "{given}");
        }
    }
}
