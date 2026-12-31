//! How the wallboard starts on a page a hosted server serves (scripts/build-wallboard-cloud.sh), where
//! no launcher configures its project: it learns the server's address from the server, pairs for its
//! project when it keeps no pairing (`pairing.rs`), and reads that project with the token pairing gave
//! it. It loads itself again whenever starting over is the way on, since its node, once started, lives
//! as long as the page.

mod pairing;

use super::{Opening, Settings};
use crate::cloud_api::Config;
use crate::http::{self, Method};
use crate::session::{self, WallboardNodeError};
use leptos::prelude::*;
use pairing::{Pairing, PairingScreen, Screen};
use url::Url;
use wasm_bindgen_futures::spawn_local;

/// How long a wallboard that could not start shows why before it loads again.
const RETRY_MS: i32 = 10_000;
/// The presentation settings the bundle carries beside its page.
const SETTINGS_PATH: &str = "/wallboard/wallboard-config.json";

/// Starts the wallboard on the project it is paired for, pairing first when it keeps no pairing. An
/// unattended display keeps trying: a start that fails shows why and loads the page again, with its
/// pairing kept unless the server refused its token, which ends that pairing. Meanwhile the page shows
/// the pairing screen whenever there is a code to show, in place of the wallboard's own words.
pub fn start(opening: Opening) -> (impl IntoView, impl Fn() -> bool + Copy + Send + Sync + 'static) {
    let screen = Screen::default();
    spawn_local(async move {
        let (server, selection) = opening.configure(load_configuration).await;
        let opened = match start_node(&server, screen, opening.trouble).await {
            Ok(()) => opening.open_graph(selection).await,
            Err(WallboardNodeError::Refused) => {
                Pairing::forget();
                return reload();
            }
            Err(WallboardNodeError::Failed(why)) => Err(why),
        };
        if let Err(why) = opened {
            opening.trouble.set(Some(why));
            session::sleep_ms(RETRY_MS).await;
            reload();
        }
    });
    reload_after_reconnect(opening);
    (view! { <PairingScreen screen=screen trouble=opening.trouble/> }, move || screen.showing())
}

/// Loads the hosted server's address, which it gives every page at `/config.json`, and the
/// presentation settings the bundle carries. The project comes from pairing, not from configuration.
async fn load_configuration() -> Result<(Url, Settings), String> {
    let configuration = Config::fetch().await.map_err(|failure| failure.to_string())?;
    let settings = Settings::parse(&fetch_json(SETTINGS_PATH).await?)?;
    Ok((configuration.server, settings))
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
async fn start_node(server: &Url, screen: Screen, trouble: RwSignal<Option<String>>) -> Result<(), WallboardNodeError> {
    let paired = match Pairing::kept() {
        Some(paired) => paired,
        None => pairing::pair(server, screen, trouble).await.map_err(WallboardNodeError::Failed)?,
    };
    session::wallboard_node_cloud(server, &paired.token, &paired.project).await
}

/// Loads the page again each time its connection comes back after the graph opened. The hosted
/// server's load balancer ends every socket hourly, and a server error while the connector subscribes
/// again ends that live query for good, so a fresh page is the sure way back.
fn reload_after_reconnect(opening: Opening) {
    Effect::new(move |was: Option<bool>| {
        let connected = opening.is_connected();
        if opening.is_open() && connected && was == Some(false) {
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
