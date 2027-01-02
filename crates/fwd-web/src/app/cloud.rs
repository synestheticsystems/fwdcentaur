//! The cloud page from its start to its shell. It reads its settings (`/config.json`), finishes the
//! sign-in the identity provider sent the browser back from or takes up the kept session, and then
//! shows the page its path names: the pairing page (`/pair`, which boots no node), the form for a
//! new project (`/projects/new`), or the shell on one of the person's projects, once the page's node
//! has booted as them. No one signed in sees only the page that offers to sign in, and comes back
//! to the address they opened once signed in.

use crate::cloud_api::{Api, Config};
use crate::new_project::{NewProject, NEW_PROJECT_PATH};
use crate::session::{self, BootFailure};
use crate::sign_in::{self, PersonSession, CALLBACK_PATH};
use leptos::prelude::*;
use std::sync::OnceLock;
use std::time::Duration;
use wasm_bindgen_futures::spawn_local;

/// What the page calls its host in a sentence: "the server", which people sign in to.
pub const HOST_NOUN: &str = "server";

/// The session the page started with, for the header to say who is signed in.
static SIGNED_IN: OnceLock<PersonSession> = OnceLock::new();

/// Why the person was signed out, kept in the tab across the load that follows, for the page that
/// offers a sign-in to say.
const SIGNED_OUT_NOTICE: &str = "fwd.signed_out";
const SESSION_OVER: &str = "Your sign-in has ended. Sign in again to carry on.";

/// Takes the page from its start to the page its path names, or to the card that says why it
/// cannot show one.
pub async fn start() {
    let config = match Config::fetch().await {
        Ok(config) => config,
        Err(failure) => return fail(failure.to_string()),
    };
    let Some(signed_in) = take_up_session(&config).await else { return };
    let api = Api::new(config.server.clone(), signed_in.token.clone());
    end_when_over(&signed_in);
    let _ = SIGNED_IN.set(signed_in);
    match path().as_str() {
        crate::pair::PAIR_PATH => leptos::mount::mount_to_body(move || view! { <crate::pair::Pair api=api.clone()/> }),
        NEW_PROJECT_PATH => leptos::mount::mount_to_body(move || view! { <NewProject api=api.clone() first=false/> }),
        _ => open_project(api).await,
    }
}

/// How the page takes up a session as it starts.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Opening {
    /// Finishing the sign-in that the identity provider has sent the browser back from.
    FinishSignIn,
    /// Taking up the session kept from an earlier sign-in.
    Resume(PersonSession),
    /// No session is kept, so no one is signed in.
    SignedOut,
}

impl Opening {
    /// The sign-in's callback page finishes the sign-in that this tab has under way, whoever another
    /// tab has since signed in. With none under way, its address was opened again, from the history
    /// or a bookmark, so the page takes up the kept session as any other page does; with no session
    /// kept either, finishing says why there is nothing to finish.
    fn choose(on_callback: bool, sign_in_under_way: bool, kept: Option<PersonSession>) -> Opening {
        match (on_callback, kept) {
            (true, Some(session)) if !sign_in_under_way => Opening::Resume(session),
            (true, _) => Opening::FinishSignIn,
            (false, Some(session)) => Opening::Resume(session),
            (false, None) => Opening::SignedOut,
        }
    }
}

/// The person's session, as `Opening::choose` takes it up. None when no one is signed in, once the
/// page offering a sign-in is up.
async fn take_up_session(config: &Config) -> Option<PersonSession> {
    let on_callback = path() == CALLBACK_PATH;
    match Opening::choose(on_callback, sign_in::is_under_way(), PersonSession::load()) {
        Opening::Resume(session) => {
            // The callback's address, opened again, has no sign-in to finish.
            if on_callback {
                replace("/");
            }
            Some(session)
        }
        Opening::FinishSignIn => {
            let query = web_sys::window().and_then(|w| w.location().search().ok()).unwrap_or_default();
            match sign_in::finish(config, &query).await {
                Ok((session, return_to)) => {
                    replace(&return_to);
                    Some(session)
                }
                Err(failure) => {
                    replace("/");
                    signed_out(config.clone(), Some(failure.to_string()));
                    None
                }
            }
        }
        Opening::SignedOut => {
            signed_out(config.clone(), take_notice());
            None
        }
    }
}

/// Lists the person's projects, and opens the shell on one of them; with none yet, the form for
/// their first.
async fn open_project(api: Api) {
    let projects = match api.projects().await {
        Ok(projects) => projects,
        Err(failure) if failure.refuses_credential() => return session_over(),
        Err(failure) => return fail(format!("The server did not list your projects: {failure}")),
    };
    if projects.is_empty() {
        return leptos::mount::mount_to_body(move || view! { <NewProject api=api.clone() first=true/> });
    }
    match session::boot(api, projects).await {
        Ok(()) => leptos::mount::mount_to_body(super::App),
        Err(BootFailure::SessionOver) => session_over(),
        Err(BootFailure::Failed(reason)) => fail(reason),
    }
}

/// Signs the person out once their session is over. A timer runs at most about 24 days ahead; the
/// server's sessions last hours.
fn end_when_over(signed_in: &PersonSession) {
    let remaining = signed_in.remaining_ms(js_sys::Date::now() as i64).clamp(0, i64::from(i32::MAX));
    set_timeout(session_over, Duration::from_millis(remaining as u64));
}

/// Forgets the person's session and loads the page afresh at its root, which offers a sign-in and
/// drops the node with its connection.
fn sign_out() {
    PersonSession::clear();
    session::load("/");
}

/// Signs the person out because the server no longer accepts their session, as when it has
/// expired, and has the page that offers a sign-in say so.
pub fn session_over() {
    if let Some(tab) = web_sys::window().and_then(|w| w.session_storage().ok().flatten()) {
        let _ = tab.set_item(SIGNED_OUT_NOTICE, SESSION_OVER);
    }
    sign_out();
}

/// Why the person was signed out, once: the notice `session_over` kept.
fn take_notice() -> Option<String> {
    let tab = web_sys::window()?.session_storage().ok().flatten()?;
    let notice = tab.get_item(SIGNED_OUT_NOTICE).ok().flatten();
    let _ = tab.remove_item(SIGNED_OUT_NOTICE);
    notice
}

/// Who is signed in: their name, or their email address.
fn signed_in_as() -> Option<String> {
    SIGNED_IN.get().map(|session| session.display_name().unwrap_or("Signed in").to_owned())
}

/// Who the page acts as, in the header: the person signed in, with a way to sign out. The page acts
/// as that person's principal throughout, so it offers no other.
#[component]
pub fn Acting() -> impl IntoView {
    view! {
        <span class="acting" title="The page acts as you">
            <span class="acting-label">{signed_in_as()}</span>
            <button class="btn subtle tiny" on:click=|_| sign_out()>"Sign out"</button>
        </span>
    }
}

/// The header's link to the form for a new project, beside the project selector.
#[component]
pub fn NewProjectLink() -> impl IntoView {
    view! { <a class="navlink" href=NEW_PROJECT_PATH>"New project"</a> }
}

/// The way out of a page that did not start, on the card that says why: signing out, when someone is
/// signed in.
#[component]
pub fn WayOut() -> impl IntoView {
    signed_in_as().map(|_| view! { <p><button class="btn" on:click=|_| sign_out()>"Sign out"</button></p> })
}

/// The page no one is signed in to: what to do, the reason the last sign-in ended when one did,
/// and the button that signs in and comes back to this address.
fn signed_out(config: Config, notice: Option<String>) {
    let return_to = here();
    leptos::mount::mount_to_body(move || {
        let failed = RwSignal::new(None::<String>);
        let (config, return_to) = (config.clone(), return_to.clone());
        let sign_in = move |_| {
            let (config, return_to) = (config.clone(), return_to.clone());
            spawn_local(async move {
                if let Err(failure) = sign_in::begin(&config, return_to).await {
                    failed.set(Some(failure.to_string()));
                }
            });
        };
        view! {
            <div class="boot-error">
                <h1>"fwd"</h1>
                {notice.clone().map(|notice| view! { <p>{notice}</p> })}
                <p>"Sign in to see your projects."</p>
                <p><button class="btn primary" on:click=sign_in>"Sign in"</button></p>
                {move || failed.get().map(|failure| view! { <p>{failure}</p> })}
            </div>
        }
    });
}

/// Shows `reason` in place of any page.
fn fail(reason: String) {
    leptos::mount::mount_to_body(move || view! { <super::BootError reason=reason.clone()/> });
    session::announce("failed");
}

fn path() -> String {
    web_sys::window().and_then(|w| w.location().pathname().ok()).unwrap_or_else(|| "/".into())
}

/// This page's path, query and fragment: where a sign-in started here comes back to.
fn here() -> String {
    let Some(location) = web_sys::window().map(|w| w.location()) else { return "/".into() };
    let part = |p: Result<String, _>| p.unwrap_or_default();
    let path = part(location.pathname());
    if path == CALLBACK_PATH {
        return "/".into();
    }
    format!("{path}{}{}", part(location.search()), part(location.hash()))
}

/// Shows `address`, a path of this page, in place of the current entry of the history, as after a
/// sign-in, whose callback address should not be returned to.
fn replace(address: &str) {
    if let Some(history) = web_sys::window().and_then(|w| w.history().ok()) {
        // Refused only for an address of another origin, which no sign-in of this page returns to.
        let _ = history.replace_state_with_url(&wasm_bindgen::JsValue::NULL, "", Some(address));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kept() -> PersonSession {
        let answer =
            r#"{"token":"eyJ.eyJ.c2ln","expires_ms":1794643200000,"person":{"id":"cGVyc29u","name":"Ada Lovelace"}}"#;
        serde_json::from_str(answer).unwrap()
    }

    // The callback's address opened again, from the history or a bookmark, leaves the person signed
    // in, rather than tell them there is no sign-in to finish.
    #[test]
    fn the_callback_with_no_sign_in_under_way_takes_up_the_kept_session() {
        assert_eq!(Opening::choose(true, false, Some(kept())), Opening::Resume(kept()));
    }

    #[test]
    fn the_callback_finishes_the_sign_in_under_way_even_with_a_session_kept() {
        assert_eq!(Opening::choose(true, true, Some(kept())), Opening::FinishSignIn);
        assert_eq!(Opening::choose(true, true, None), Opening::FinishSignIn);
    }

    #[test]
    fn the_callback_with_neither_a_sign_in_nor_a_session_finishes_to_say_why_it_cannot() {
        assert_eq!(Opening::choose(true, false, None), Opening::FinishSignIn);
    }

    #[test]
    fn any_other_page_takes_up_the_kept_session_or_has_no_one_signed_in() {
        assert_eq!(Opening::choose(false, true, Some(kept())), Opening::Resume(kept()));
        assert_eq!(Opening::choose(false, false, None), Opening::SignedOut);
    }
}
