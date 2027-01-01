//! How the wallboard starts on a page a hosted server serves (scripts/build-wallboard-cloud.sh), where
//! no launcher configures its project: it learns the server's address from the server, pairs for its
//! project when it keeps no pairing (`pairing.rs`), and reads that project with the token pairing gave
//! it. It loads itself again whenever starting over is the way on (`recovery.rs`), since its node, once
//! started, lives as long as the page.

mod pairing;
mod recovery;

use super::{is_up, Opening, Settings, TaskSelection};
use crate::cloud_api::{Api, ApiFailure, Config, SocketTicket};
use crate::http::{self, Method};
use crate::{fmt, session};
use ankurah::signals::Wait;
use leptos::prelude::*;
use pairing::{Pairing, PairingScreen, Screen};
use url::Url;
use wasm_bindgen_futures::spawn_local;

/// The presentation settings the bundle carries beside its page.
const SETTINGS_PATH: &str = "/wallboard/wallboard-config.json";
/// What the wallboard's page holds and no other does, such as one that a gateway gives in its place.
/// Never change it: a display that runs already looks for these words in the page of whatever version
/// the server gives by then, and without them it never loads its page again until a person does.
const PAGE_TITLE: &str = "<title>fwd wallboard</title>";
/// Where the page counts its failed openings, for as long as its tab is open.
const FAILED_OPENINGS: &str = "fwd.wallboard.failed-openings";

/// Starts the wallboard on the project it is paired for, pairing first when it keeps no pairing. An
/// unattended display keeps trying (`recovery::keep_showing`). Meanwhile the page shows the pairing
/// screen whenever there is a code to show, in place of the wallboard's own words.
pub fn start(opening: Opening) -> (impl IntoView, impl Fn() -> bool + Copy + Send + Sync + 'static) {
    let screen = Screen::default();
    note_outages(move || opening.is_connected(), opening.offline_since, || js_sys::Date::now() as i64);
    spawn_local(async move { recovery::keep_showing(&DisplayPage { opening, screen }).await });
    (view! { <PairingScreen screen=screen trouble=opening.trouble/> }, move || screen.showing())
}

/// What the corner says of the connection. A connection is live once there is a graph that it keeps
/// current, and the last graph has stood since the connection dropped.
pub fn connection_words(open: bool, connected: bool, offline_since: Option<i64>) -> String {
    match (open, connected, offline_since) {
        (false, _, _) => "Connecting…".into(),
        (true, true, _) => "Live".into(),
        (true, false, Some(since)) => format!("Offline since {} · retrying", fmt::clock(since)),
        (true, false, None) => "Offline · retrying".into(),
    }
}

/// Keeps in `since` when the connection was last seen to drop, by the clock `now`, while it is down.
fn note_outages(connected: impl Fn() -> bool + 'static, since: RwSignal<Option<i64>>, now: impl Fn() -> i64 + 'static) {
    Effect::new(move |was: Option<bool>| {
        let connected = connected();
        if was != Some(connected) {
            since.set((!connected).then(&now));
        }
        connected
    });
}

/// The page of the display, as `recovery` runs it.
struct DisplayPage {
    opening: Opening,
    screen: Screen,
}

impl recovery::Page for DisplayPage {
    type Configuration = (Url, TaskSelection);

    async fn sleep(&self, ms: i32) {
        session::sleep_ms(ms).await;
    }

    async fn configure(&self) -> Self::Configuration {
        self.opening.configure(load_configuration).await
    }

    fn kept_pairing(&self) -> Option<Pairing> {
        Pairing::kept()
    }

    async fn pair(&self, (server, _): &Self::Configuration) -> Result<Pairing, String> {
        let pairing = pairing::pair(server, self.screen, self.opening.trouble).await?;
        self.opening.trouble.set(None);
        Ok(pairing)
    }

    fn forget_pairing(&self) {
        Pairing::forget();
    }

    async fn ticket(&self, (server, _): &Self::Configuration, pairing: &Pairing) -> Result<SocketTicket, ApiFailure> {
        Api::new(server.clone(), pairing.token.clone()).socket_ticket().await
    }

    async fn open_graph(
        &self,
        (server, selection): &Self::Configuration,
        pairing: &Pairing,
        ticket: SocketTicket,
    ) -> Result<(), String> {
        session::wallboard_node_cloud(server, &ticket, &pairing.token, &pairing.project).await?;
        self.opening.open_graph(selection.clone()).await
    }

    async fn connection(&self, up: bool) {
        session::client().connection_state().wait_for(move |state| is_up(state) == up).await
    }

    fn say(&self, trouble: String) {
        self.opening.trouble.set(Some(trouble));
    }

    fn failed_openings(&self) -> u32 {
        let counted = tab_storage().and_then(|storage| storage.get_item(FAILED_OPENINGS).ok().flatten());
        counted.and_then(|count| count.parse().ok()).unwrap_or(0)
    }

    /// A browser that keeps no count has the display wait as after a first failure, each time.
    fn count_failed_openings(&self, failed: u32) {
        if let Some(storage) = tab_storage() {
            let _ = storage.set_item(FAILED_OPENINGS, &failed.to_string());
        }
    }

    async fn is_served(&self) -> bool {
        let Some(address) = web_sys::window().and_then(|window| window.location().href().ok()) else { return false };
        http::send(Method::Get, &address, None, None).await.is_ok_and(|answer| is_this_page(&answer))
    }

    fn reload(&self) {
        if let Some(window) = web_sys::window() {
            let _ = window.location().reload();
        }
    }
}

fn tab_storage() -> Option<web_sys::Storage> {
    web_sys::window()?.session_storage().ok().flatten()
}

/// Whether `answer` is the wallboard's page, and not what stands in for it while the server is away.
fn is_this_page(answer: &http::Answer) -> bool {
    answer.status == 200 && answer.body.contains(PAGE_TITLE)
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

#[cfg(test)]
mod tests {
    use super::*;
    use any_spawner::Executor;
    use std::sync::atomic::{AtomicI64, Ordering::Relaxed};
    use std::sync::Arc;

    // The connection can be up for a while before the graph is open, and a display that said "Live"
    // then would say it over no graph at all.
    #[test]
    fn the_corner_says_live_only_over_an_open_graph() {
        assert_eq!(connection_words(false, true, None), "Connecting…");
        assert_eq!(connection_words(false, false, Some(0)), "Connecting…");
        assert_eq!(connection_words(true, true, None), "Live");
    }

    #[test]
    fn an_outage_is_dated_from_its_own_drop_and_its_date_goes_with_it() {
        // One executor serves all the tests of the process, so another may have set it already.
        let _ = Executor::init_futures_executor();
        let owner = Owner::new();
        owner.set();
        let (connected, since) = (RwSignal::new(true), RwSignal::new(None));
        let clock = Arc::new(AtomicI64::new(100));
        note_outages(move || connected.get(), since, {
            let clock = clock.clone();
            move || clock.load(Relaxed)
        });
        let seen = |up: bool, at: i64| {
            clock.store(at, Relaxed);
            connected.set(up);
            Executor::poll_local();
            since.get_untracked()
        };
        assert_eq!(seen(true, 100), None);
        assert_eq!(seen(false, 200), Some(200));
        assert_eq!(seen(false, 300), Some(200), "still the same outage");
        assert_eq!(seen(true, 400), None);
        assert_eq!(seen(false, 500), Some(500), "the next outage has a date of its own");
    }

    #[test]
    fn only_the_wallboards_own_page_is_worth_loading() {
        let answer = |status, body: &str| http::Answer { status, body: body.to_owned() };
        let page = include_str!("../../wallboard-cloud.html");
        assert!(is_this_page(&answer(200, page)));
        assert!(!is_this_page(&answer(503, page)));
        assert!(!is_this_page(&answer(200, "<html><title>Sign in to this network</title></html>")));
    }
}
