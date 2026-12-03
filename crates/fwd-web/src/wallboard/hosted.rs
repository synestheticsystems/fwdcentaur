//! How the hosted wallboard starts, where the launcher's reads its configuration and joins its
//! daemon: it learns the server's address from the server, pairs for its project when it keeps no
//! pairing (`pairing.rs`), and loads itself again whenever starting over is the way on, since its
//! node, once started, lives as long as the page.

use super::{pairing, Settings};
use crate::cloud_api::Config;
use crate::http::{self, Method};
use crate::session;
use leptos::prelude::*;

/// How long a hosted page that could not start shows why before it loads again.
const RETRY_MS: i32 = 10_000;
/// The presentation settings the hosted bundle carries beside its page.
const SETTINGS_PATH: &str = "/wallboard/wallboard-config.json";

/// Loads the hosted server's address, which it gives every page at `/config.json`, and the
/// presentation settings the hosted bundle carries. The project comes from pairing, not from
/// configuration.
pub async fn load_configuration() -> Result<(String, Settings), String> {
    let configuration = Config::fetch().await.map_err(|failure| failure.to_string())?;
    let settings = Settings::parse(&fetch_json(SETTINGS_PATH).await?)?;
    Ok((configuration.server.as_str().trim_end_matches('/').into(), settings))
}

/// The JSON the page's own origin serves at `path`.
async fn fetch_json(path: &str) -> Result<serde_json::Value, String> {
    let answer = http::send(Method::Get, path, None, None).await.map_err(|why| format!("Waiting for {path}: {why}"))?;
    if answer.status != 200 {
        return Err(format!("{path} answered HTTP {}", answer.status));
    }
    serde_json::from_str(&answer.body).map_err(|e| format!("Invalid {path}: {e}"))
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
