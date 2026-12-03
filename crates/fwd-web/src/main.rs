//! fwd-web: the web UI the daemon serves at `http://127.0.0.1:<port>/` (`fwd ui` opens it, and
//! `fwd ui --lan` gives a phone its LAN address). It is an ephemeral Ankurah node in the
//! browser, exactly like the CLI is one in a process: IndexedDB storage, the WASM WebSocket
//! connector to one project's socket on the daemon, live queries for every read and the shared
//! `fwd_core::ops` for every write. Leptos renders; Ankurah signals reach Leptos through
//! `ReactiveGraphObserver`. See docs/design/web-ui.md.
//!
//! Built with the `wallboard` feature, the crate is instead the wallboard, the kiosk display of one
//! project's graph (`wallboard.rs`; docs/design/wallboard.md). Built with the `cloud` feature, it is
//! served by the cloud server instead of the daemon: a person signs in, and the page's node acts as
//! them (`app/cloud.rs`, `session/cloud.rs`).

// The wallboard draws with the Graph page's code and reads through the store, but mounts none of
// the app, so what only the app uses goes unused in that build. The wallboard's own modules warn of
// dead code again.
#![cfg_attr(feature = "wallboard", allow(dead_code))]

mod accordion;
mod anchor_row;
mod anchors;
mod app;
mod ask;
mod assignee;
mod attachments;
mod back;
mod cards;
mod claim;
mod clock;
#[cfg(feature = "cloud")]
mod cloud_api;
mod comment_box;
mod companion;
mod decision_row;
mod decisions;
mod empty;
mod fmt;
mod followed;
mod graph;
#[cfg(feature = "cloud")]
mod http;
mod inbox;
mod keys;
mod labels;
mod layout;
mod lozenges;
mod mentions;
mod message_row;
mod modes;
mod navigation;
#[cfg(feature = "cloud")]
mod new_project;
mod new_task;
mod notification_card;
mod page_state;
#[cfg(feature = "cloud")]
mod pair;
mod panel;
mod person;
mod query_cache;
mod questions;
mod references;
mod referents;
mod request_row;
mod route;
mod scope_filter;
mod scope_panel;
mod scope_row;
mod scopes;
mod session;
#[cfg(feature = "cloud")]
mod sign_in;
mod speech;
mod steps;
mod store;
mod task_row;
mod task_scopes;
mod tasks;
mod thread;
mod waiting;
#[cfg(feature = "wallboard")]
mod wallboard;
mod whose;

#[cfg(not(any(feature = "wallboard", feature = "cloud")))]
use leptos::prelude::*;
#[cfg(not(feature = "wallboard"))]
use wasm_bindgen_futures::spawn_local;

fn main() {
    // A panic, during boot or later, leaves a sentence on the page instead of a blank or frozen
    // one; the browser console keeps the details.
    std::panic::set_hook(Box::new(|info| {
        console_error_panic_hook::hook(info);
        show_failure(&format!(
            "The page stopped on an internal error ({info}). Reload it; the browser console has the details."
        ));
    }));
    let console = tracing_wasm::WASMLayerConfigBuilder::new().set_max_level(tracing::Level::INFO).build();
    #[cfg(not(feature = "cloud"))]
    tracing_wasm::set_as_global_default_with_config(console);
    #[cfg(feature = "cloud")]
    {
        use tracing_subscriber::layer::SubscriberExt;
        let subscriber = tracing_subscriber::Registry::default()
            .with(without_socket_address())
            .with(tracing_wasm::WASMLayer::new(console));
        tracing::subscriber::set_global_default(subscriber).expect("the page sets its log subscriber once");
    }
    #[cfg(feature = "wallboard")]
    leptos::mount::mount_to_body(wallboard::Wallboard);
    #[cfg(all(feature = "cloud", not(feature = "wallboard")))]
    spawn_local(app::cloud::start());
    #[cfg(not(any(feature = "wallboard", feature = "cloud")))]
    spawn_local(async {
        match session::boot().await {
            Ok(()) => leptos::mount::mount_to_body(app::App),
            Err(reason) => {
                leptos::mount::mount_to_body(move || view! { <app::BootError reason=reason/> });
                session::announce("failed");
            }
        }
    });
}

/// What a cloud page's console leaves out: every line of Ankurah's websocket client, at any level.
/// The client logs the address it connects to as it connects (INFO), as it disconnects (INFO), and
/// when the server refuses it or answers what it cannot read (ERROR), and on a cloud page that
/// address carries the server's socket ticket, a credential no log may hold. Its other lines (state
/// changes, retries) go with them, since a level filter cannot keep a line by what it says.
#[cfg(feature = "cloud")]
fn without_socket_address() -> tracing_subscriber::filter::Targets {
    use tracing_subscriber::filter::LevelFilter;
    tracing_subscriber::filter::Targets::new()
        .with_default(LevelFilter::TRACE)
        .with_target("ankurah_websocket_client_wasm", LevelFilter::OFF)
}

/// Puts the error card at the top of the page with plain DOM calls: after a panic the Leptos
/// runtime may be the thing that broke.
fn show_failure(text: &str) {
    session::announce("failed");
    let Some(document) = web_sys::window().and_then(|w| w.document()) else { return };
    let (Some(body), Ok(card), Ok(title), Ok(line)) =
        (document.body(), document.create_element("div"), document.create_element("h1"), document.create_element("p"))
    else {
        return;
    };
    card.set_class_name("boot-error");
    title.set_text_content(Some("fwd"));
    line.set_text_content(Some(text));
    let _ = card.append_child(&title);
    let _ = card.append_child(&line);
    let _ = body.prepend_with_node_1(&card);
}

#[cfg(all(test, feature = "cloud"))]
mod tests {
    use super::without_socket_address;
    use tracing::Level;

    #[test]
    fn a_cloud_pages_console_holds_no_line_of_the_websocket_client_and_every_other_line() {
        let filter = without_socket_address();
        for level in [Level::ERROR, Level::WARN, Level::INFO] {
            for target in ["ankurah_websocket_client_wasm::client", "ankurah_websocket_client_wasm::connection"] {
                assert!(!filter.would_enable(target, &level), "{target} at {level}");
            }
            for target in ["fwd_web::session::cloud", "ankurah_core::node", "ankurah_jwt_auth::agent"] {
                assert!(filter.would_enable(target, &level), "{target} at {level}");
            }
        }
    }
}
