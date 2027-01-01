//! How the wallboard starts on a page the launcher serves (deploy/wallboard): the launcher's own
//! configuration names the project, and its proxy leads to the daemon that hosts it.

use super::{Opening, Settings};
use crate::session;
use leptos::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::{spawn_local, JsFuture};

/// Starts the wallboard on the project its configuration names. A start that fails there ends with
/// the reason on the screen. The launcher's page shows nothing of its own meanwhile.
pub fn start(opening: Opening) -> (impl IntoView, impl Fn() -> bool + Copy + Send + Sync + 'static) {
    spawn_local(async move {
        let (project_id, selection) = opening.configure(load_configuration).await;
        let opened = match session::wallboard_node(&project_id).await {
            Ok(()) => opening.open_graph(selection).await,
            Err(why) => Err(why),
        };
        if let Err(why) = opened {
            opening.trouble.set(Some(why));
        }
    });
    ((), || false)
}

/// What the corner says of the connection.
pub fn connection_words(open: bool, connected: bool, _offline_since: Option<i64>) -> String {
    let words = match (connected, open) {
        (true, _) => "Live",
        (false, true) => "Offline · retrying",
        (false, false) => "Connecting…",
    };
    words.into()
}

/// Loads the project's id and the settings that the wallboard's own server generates from its
/// wallboard.json. Loading them never reaches the daemon, so a cold start gets this far while no
/// daemon answers.
async fn load_configuration() -> Result<(String, Settings), String> {
    let window = web_sys::window().ok_or("No browser window")?;
    let response = JsFuture::from(window.fetch_with_str("/wallboard-config.json"))
        .await
        .map_err(|_| "Waiting for local wallboard configuration")?
        .dyn_into::<web_sys::Response>()
        .map_err(|_| "Invalid wallboard response")?;
    if !response.ok() {
        return Err("Waiting for local wallboard configuration".into());
    }
    let text = JsFuture::from(response.text().map_err(|_| "Unreadable wallboard configuration")?)
        .await
        .ok()
        .and_then(|text| text.as_string())
        .ok_or("Unreadable wallboard configuration")?;
    let configuration: serde_json::Value =
        serde_json::from_str(&text).map_err(|e| format!("Invalid wallboard configuration: {e}"))?;
    let id = configuration["project_id"].as_str().filter(|id| !id.is_empty()).ok_or("Missing project_id")?;
    Ok((id.into(), Settings::parse(&configuration)?))
}
