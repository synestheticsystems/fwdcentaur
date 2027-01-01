//! The offer of a newer build, on a page left open while its host restarts on one.

use super::{client, sleep_ms};
use ankurah::signals::Get as AnkurahGet;
use leptos::prelude::*;
use std::sync::OnceLock;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::{spawn_local, JsFuture};
use web_sys::window;

/// Where the host answers `/health`, and the build it named there when the page booted: for a page
/// the host served, the build the page came from. `None` from a host that names no build, as a
/// daemon built before `/health` named its own; unset when the answer could not be read, and the
/// page then never offers a newer build.
static BOOTED_ON: OnceLock<(String, Option<String>)> = OnceLock::new();
static NEWER_BUILD: OnceLock<ArcRwSignal<Option<String>>> = OnceLock::new();

/// How often a page whose connection is lost asks which build the host runs now.
const ASK_WHILE_LOST_EVERY_MS: i64 = 5_000;
/// How often such a page looks whether it is time to ask, so that one the person comes back to asks
/// almost at once.
const LOOK_WHILE_LOST_EVERY_MS: i32 = 1_000;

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
    .ok_or("the health check could not be read")?;
    build_in(&text)
}

/// The build that the text of a `/health` answer names, as [`named_build`] gives it.
pub(super) fn build_in(text: &str) -> Result<Option<String>, String> {
    let health: serde_json::Value =
        serde_json::from_str(text).map_err(|e| format!("the health check is not JSON: {e}"))?;
    Ok(health["build"].as_str().map(str::to_string))
}

/// Notes the build that the host named at `health`, its `/health` address, as the page booted.
/// A page that notes none never offers another, and one that notes a second has booted twice, which
/// is an error.
pub(super) fn booted_against(health: String, build: Option<String>) -> Result<(), String> {
    BOOTED_ON.set((health, build)).map_err(|_| "the page booted twice".to_string())
}

/// How the bar names the build of a host that does not name its own.
const UNNAMED: &str = "an unnamed build";

/// The build the page booted against, as the host named it, for the bar that offers a newer
/// one (`app.rs`, `ReloadBar`).
pub fn booted_on() -> String {
    BOOTED_ON.get().and_then(|(_, build)| build.clone()).unwrap_or_else(|| UNNAMED.to_string())
}

/// The build the host runs now, once the page has seen it run a build other than the one the page
/// booted against; none while it runs the page's own. The bar at the top of the page
/// shows while it holds one (`app.rs`, `ReloadBar`).
pub fn newer_build() -> ArcRwSignal<Option<String>> {
    NEWER_BUILD.get_or_init(|| ArcRwSignal::new(None)).clone()
}

/// So that a page left open while its host restarts on a new build, which keeps showing what
/// the old build drew, says so: this asks `/health` which build the host runs now
/// (`check_build`). It asks each time the page's connection comes back, which it does by itself
/// when the host restarts at the same address (`DECISIONS.md`, D80, "A daemon restart is silent and
/// never ends a watch; only a long outage surfaces"), and every few seconds while the connection is
/// lost (`ask_while_lost`), since a host can refuse the page's socket for good and still answer
/// `/health`, as a daemon does that serves another generation of the store. The app calls it once.
pub fn follow_restarts() {
    let connected = Memo::new(|_| client().connection_state().get().to_string() == "Connected");
    Effect::new(move |was: Option<bool>| {
        let connected = connected.get();
        if came_back(was, connected) {
            spawn_local(check_build());
        }
        if !connected {
            // Owned by this run of the effect, so gone once the connection changes again.
            spawn_local(ask_while_lost(StoredValue::new(())));
        }
        connected
    });
}

/// Asks which build the host runs now, one question at a time, for as long as `lost` lives.
async fn ask_while_lost(lost: StoredValue<()>) {
    let mut since = fwd_core::now_ms();
    loop {
        sleep_ms(LOOK_WHILE_LOST_EVERY_MS).await;
        if lost.is_disposed() {
            return;
        }
        let in_view = window().and_then(|w| w.document()).is_some_and(|d| !d.hidden());
        if asks_while_lost(fwd_core::now_ms() - since, in_view) {
            check_build().await;
            since = fwd_core::now_ms();
        }
    }
}

/// Whether the connection has come back: connected now, and not when last seen. The first sight
/// of it, connected since the page booted, is no return.
fn came_back(was: Option<bool>, connected: bool) -> bool {
    connected && was == Some(false)
}

/// Whether a page whose connection is lost asks now which build the host runs, `waited` milliseconds
/// after it lost the connection or last asked. A page out of view asks nothing: nobody sees its bar.
fn asks_while_lost(waited: i64, in_view: bool) -> bool {
    in_view && waited >= ASK_WHILE_LOST_EVERY_MS
}

/// Asks `/health` which build the host runs now, and offers it (`newer_build`) when it is not
/// the build the page booted against, or takes the offer back when the host runs the page's
/// build again. Nothing changes when the answer cannot be read, nor ever when the page could not
/// read the build it booted against.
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

/// What the bar offers once the host answers again: the build it runs now, when that is not the
/// build the page booted against; nothing when it runs the page's own.
fn offer(booted: Option<&str>, now: Option<&str>) -> Option<String> {
    (booted != now).then(|| now.unwrap_or(UNNAMED).to_string())
}

/// Loads the page again, for the button that offers it (`app.rs`, `ReloadPage`). Only a press of that
/// button calls it, since a reload loses what is typed and not sent yet. It first sends a cancellable
/// `fwd:reload` event on its window. In the VS Code webview the page's files are the extension's,
/// and a new build of the extension takes over only when the window reloads, so the webview's
/// bridge takes the event by cancelling it and has the extension ask VS Code to reload the
/// window. In a browser tab nothing takes the event, and the page reloads itself from the daemon,
/// which serves its new build's page.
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
    use super::{asks_while_lost, came_back, offer, ASK_WHILE_LOST_EVERY_MS, UNNAMED};

    #[test]
    fn the_page_asks_for_the_daemons_build_each_time_its_connection_comes_back() {
        // Connected since the boot, lost as the daemon stops, retrying, back, then lost and back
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
    fn a_page_whose_connection_stays_lost_asks_for_the_daemons_build_every_few_seconds_while_in_view() {
        // In view: at the wait's end and not before it.
        assert!(!asks_while_lost(0, true));
        assert!(!asks_while_lost(ASK_WHILE_LOST_EVERY_MS - 1, true));
        assert!(asks_while_lost(ASK_WHILE_LOST_EVERY_MS, true));
        // Out of view for an hour: nothing asked meanwhile, and at once when the person is back.
        let an_hour = 3_600_000;
        assert!(!asks_while_lost(an_hour, false));
        assert!(asks_while_lost(an_hour, true));
    }

    #[test]
    fn the_bar_offers_the_daemons_build_only_when_it_is_not_the_one_the_page_booted_against() {
        let (old, new) = ("0.0.1-10.g1111111", "0.0.1-12.g2222222");
        assert_eq!(offer(Some(old), Some(old)), None, "restarted on the page's own build");
        assert_eq!(offer(Some(old), Some(new)), Some(new.to_string()));
        assert_eq!(offer(None, Some(new)), Some(new.to_string()), "booted against a daemon that named no build");
        assert_eq!(offer(Some(old), None), Some(UNNAMED.to_string()), "back on a build that names none");
        assert_eq!(offer(None, None), None);
    }
}
