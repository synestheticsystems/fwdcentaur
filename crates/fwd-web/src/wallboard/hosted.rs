//! How the hosted wallboard starts, where the launcher's reads its configuration and joins its
//! daemon: it learns the server's address from the server, pairs for its project when it keeps no
//! pairing (`pairing.rs`), and loads itself again whenever starting over is the way on, since its
//! node, once started, lives as long as the page.

use super::{pairing, Settings};
use crate::session;
use leptos::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;

/// How long a hosted page that could not start shows why before it loads again.
const RETRY_MS: i32 = 10_000;

/// Loads the hosted server's address, which it gives every page at `/config.json`, and the
/// presentation settings the hosted bundle carries. The project comes from pairing, not from
/// configuration.
pub async fn load_configuration() -> Result<(String, Settings), String> {
    let configuration = fetch_json("/config.json").await?;
    let server = configuration["server"].as_str().filter(|s| !s.is_empty()).ok_or("/config.json names no server")?;
    let settings = Settings::parse(&fetch_json("/wallboard/wallboard-config.json").await?)?;
    Ok((server.trim_end_matches('/').into(), settings))
}

/// The JSON the page's own origin serves at `path`.
async fn fetch_json(path: &str) -> Result<serde_json::Value, String> {
    let waiting = || format!("Waiting for {path}");
    let window = web_sys::window().ok_or("No browser window")?;
    let response: web_sys::Response =
        JsFuture::from(window.fetch_with_str(path)).await.map_err(|_| waiting())?.dyn_into().map_err(|_| waiting())?;
    if !response.ok() {
        return Err(format!("{path} answered HTTP {}", response.status()));
    }
    let text = JsFuture::from(response.text().map_err(|_| waiting())?)
        .await
        .ok()
        .and_then(|text| text.as_string())
        .ok_or_else(|| format!("Unreadable {path}"))?;
    serde_json::from_str(&text).map_err(|e| format!("Invalid {path}: {e}"))
}

/// Starts the page's node on the project its kept pairing names, pairing first when it keeps none.
/// While it pairs, `screen` shows the code and `trouble` what keeps the server from answering.
pub async fn start_paired(
    server: &str,
    screen: pairing::Screen,
    trouble: RwSignal<Option<String>>,
) -> Result<(), session::WallboardNodeError> {
    let paired = match pairing::Pairing::kept() {
        Some(paired) => paired,
        None => pairing::pair(server, screen, trouble).await.map_err(session::WallboardNodeError::Failed)?,
    };
    session::wallboard_node_cloud(server, &paired.token, &paired.project).await
}

/// Forgets the kept pairing and loads the page again, which pairs anew: for a token the server
/// refused, whose pairing is over.
pub fn pair_again() {
    pairing::Pairing::forget();
    reload();
}

/// Loads the page again after a pause, for a start that failed otherwise: an unattended display
/// keeps its pairing and keeps trying, with the reason on screen meanwhile.
pub async fn retry_later() {
    session::sleep_ms(RETRY_MS).await;
    reload();
}

/// Loads the page again each time its connection comes back after the graph opened (`ready`). The
/// hosted server's load balancer ends every socket hourly, and a server error while the connector
/// subscribes again ends that live query for good, so a fresh page is the sure way back.
pub fn reload_after_reconnect(connected: impl Fn() -> bool + 'static, ready: impl Fn() -> bool + 'static) {
    Effect::new(move |was: Option<bool>| {
        let connected = connected();
        if ready() && connected && was == Some(false) {
            reload();
        }
        connected
    });
}

fn reload() {
    if let Some(window) = web_sys::window() {
        let _ = window.location().reload();
    }
}
