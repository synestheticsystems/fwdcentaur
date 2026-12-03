//! So that a page left open while its host restarts on a new build, which keeps showing what the old
//! build drew, says so: the boot notes the build the host names on `/health` (`booted_against`), and
//! each time the page's connection comes back, which it does by itself when the host restarts on the
//! same address (`DECISIONS.md`, D80, "A daemon restart is silent and never ends a watch; only a long
//! outage surfaces"), the page asks `/health` again which build the host runs now (`check_build`).

use super::client;
use ankurah::signals::Get as AnkurahGet;
use leptos::prelude::*;
use std::sync::OnceLock;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::{spawn_local, JsFuture};
use web_sys::window;

/// Where the host answers `/health`, and the build it named there when the page booted: for a page
/// the host served, the build the page came from. `None` from a host that names no build; unset when
/// the answer could not be read, and the page then never offers a newer build.
static BOOTED_ON: OnceLock<(String, Option<String>)> = OnceLock::new();
static NEWER_BUILD: OnceLock<ArcRwSignal<Option<String>>> = OnceLock::new();

/// How the bar names the build of a host that does not name its own.
const UNNAMED: &str = "an unnamed build";

/// `GET url`. `None` when the request did not complete: nothing answered, or, from another origin,
/// the host's answer did not let this page read it.
pub(super) async fn get(url: &str) -> Option<web_sys::Response> {
    let response = JsFuture::from(window()?.fetch_with_str(url)).await.ok()?;
    response.dyn_into().ok()
}

/// The build a `/health` answer names: `None` from a host that names no build, and why not when the
/// answer cannot be read.
pub(super) async fn named_build(health: web_sys::Response) -> Result<Option<String>, String> {
    let text = match health.text() {
        Ok(promise) => JsFuture::from(promise).await.ok().and_then(|t| t.as_string()),
        Err(_) => None,
    }
    .ok_or("the host's health check could not be read")?;
    let health: serde_json::Value =
        serde_json::from_str(&text).map_err(|e| format!("the host's health check is not JSON: {e}"))?;
    Ok(health["build"].as_str().map(str::to_string))
}

/// Notes the build the host at `health`, its `/health` address, named as the page booted, or why it
/// could not be read, in which case the page never offers another.
pub(super) fn booted_against(health: String, build: Result<Option<String>, String>) {
    match build {
        Ok(build) => {
            let _ = BOOTED_ON.set((health, build));
        }
        Err(why) => tracing::warn!("{why}; the page cannot tell when its host restarts on another build"),
    }
}

/// The build the page booted against, as the host named it, for the bar that offers a newer one
/// (`app.rs`, `NewerBuild`).
pub fn booted_on() -> String {
    BOOTED_ON.get().and_then(|(_, build)| build.clone()).unwrap_or_else(|| UNNAMED.to_string())
}

/// The build the host runs now, once the page has seen it come back on a build other than the one
/// the page booted against; none while it runs the page's own. The bar at the top of the page shows
/// while it holds one (`app.rs`, `NewerBuild`).
pub fn newer_build() -> ArcRwSignal<Option<String>> {
    NEWER_BUILD.get_or_init(|| ArcRwSignal::new(None)).clone()
}

/// Asks `/health` which build the host runs each time the page's connection comes back. The shell
/// calls it once.
pub fn follow_restarts() {
    Effect::new(move |was: Option<bool>| {
        let connected = client().connection_state().get().to_string() == "Connected";
        if came_back(was, connected) {
            spawn_local(check_build());
        }
        connected
    });
}

/// Whether the connection has come back: connected now, and not when last seen. The first sight of
/// it, connected since the page booted, is no return.
fn came_back(was: Option<bool>, connected: bool) -> bool {
    connected && was == Some(false)
}

/// Asks `/health` which build the host runs now, and offers it (`newer_build`) when it is not the
/// build the page booted against, or takes the offer back when the host runs the page's build
/// again. Nothing changes when the answer cannot be read, nor ever when the page could not read the
/// build it booted against.
async fn check_build() {
    let Some((health, booted)) = BOOTED_ON.get() else { return };
    let Some(answer) = get(health).await.filter(web_sys::Response::ok) else { return };
    let Ok(now) = named_build(answer).await else { return };
    let offered = offer(booted.as_deref(), now.as_deref());
    let newer = newer_build();
    if newer.get_untracked() != offered {
        newer.set(offered);
    }
}

/// What the bar offers once the host is back: the build it runs now, when that is not the build the
/// page booted against; nothing when it came back on the page's own.
fn offer(booted: Option<&str>, now: Option<&str>) -> Option<String> {
    (booted != now).then(|| now.unwrap_or(UNNAMED).to_string())
}

/// Loads the page again, for the bar that offers the host's newer build. Only the bar's button calls
/// it, since a reload loses what is typed and not sent yet. It first sends a cancellable
/// `fwd:reload` event on its window. In the VS Code webview the page's files are the extension's,
/// and a new build of the extension takes over only when the window reloads, so the webview's bridge
/// takes the event by cancelling it and has the extension ask VS Code to reload the window. In a
/// browser tab nothing takes the event, and the page reloads itself from its host, which serves its
/// new build's page.
pub fn reload() {
    let Some(w) = window() else { return };
    let init = web_sys::CustomEventInit::new();
    init.set_cancelable(true);
    let Ok(event) = web_sys::CustomEvent::new_with_event_init_dict("fwd:reload", &init) else { return };
    // `dispatch_event` answers false once a listener cancelled the event.
    if w.dispatch_event(&event).unwrap_or(true) {
        let _ = w.location().reload();
    }
}

#[cfg(test)]
mod tests {
    use super::{came_back, offer, UNNAMED};

    #[test]
    fn the_page_asks_for_the_hosts_build_each_time_its_connection_comes_back() {
        // Connected since the boot, lost as the host stops, retrying, back, then lost and back
        // again: one question at each return and none at the first sight.
        let mut was = None;
        let asked: Vec<bool> = [true, false, false, true, true, false, true]
            .into_iter()
            .map(|connected| {
                let back = came_back(was, connected);
                was = Some(connected);
                back
            })
            .collect();
        assert_eq!(asked, [false, false, false, true, false, false, true]);
        // A page whose connection dropped before the shell first looked asks once it is back.
        assert!(came_back(Some(false), true));
        assert!(!came_back(None, false));
    }

    #[test]
    fn the_bar_offers_the_hosts_build_only_when_it_is_not_the_one_the_page_booted_against() {
        let (old, new) = ("0.0.1-10.g1111111", "0.0.1-12.g2222222");
        assert_eq!(offer(Some(old), Some(old)), None, "restarted on the page's own build");
        assert_eq!(offer(Some(old), Some(new)), Some(new.to_string()));
        assert_eq!(offer(None, Some(new)), Some(new.to_string()), "booted against a host that named no build");
        assert_eq!(offer(Some(old), None), Some(UNNAMED.to_string()), "back on a build that names none");
        assert_eq!(offer(None, None), None);
    }
}
