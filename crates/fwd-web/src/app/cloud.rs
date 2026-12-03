//! The cloud page from its start to its shell. It reads its settings (`/config.json`), finishes the
//! sign-in the identity provider sent the browser back from or takes up the kept session, and then
//! shows the page its path names: the pairing page (`/pair`, which boots no node), the form for a
//! new project (`/projects/new`), or the shell on one of the person's projects, once the page's node
//! has booted as them. No one signed in sees only the page that offers to sign in, and comes back
//! to the address they opened once signed in.

use crate::cloud_api::{Api, Config};
use crate::session::{self, BootFailure};
use crate::sign_in::{self, PersonSession, CALLBACK_PATH};
use leptos::prelude::*;
use std::sync::OnceLock;
use std::time::Duration;
use wasm_bindgen_futures::spawn_local;

/// The form for a new project.
pub const NEW_PROJECT_PATH: &str = "/projects/new";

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

/// The person's session: the one the sign-in under way on the callback page finishes, else the one
/// kept from an earlier sign-in. None when no one is signed in, once the page offering a sign-in
/// is up.
async fn take_up_session(config: &Config) -> Option<PersonSession> {
    if path() == CALLBACK_PATH {
        // The provider's answer is for the sign-in this tab started, whoever another tab has since
        // signed in; with none under way the callback's address was opened again, from the history
        // or a bookmark, and the kept session holds, or finishing says why there is nothing to.
        let kept = PersonSession::load().filter(|_| !sign_in::is_under_way());
        if let Some(kept) = kept {
            replace("/");
            return Some(kept);
        }
        let query = web_sys::window().and_then(|w| w.location().search().ok()).unwrap_or_default();
        return match sign_in::finish(config, &query).await {
            Ok((session, return_to)) => {
                replace(&return_to);
                Some(session)
            }
            Err(failure) => {
                replace("/");
                signed_out(config.clone(), Some(failure.to_string()));
                None
            }
        };
    }
    let kept = PersonSession::load();
    if kept.is_none() {
        signed_out(config.clone(), take_notice());
    }
    kept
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
pub fn sign_out() {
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

/// Who is signed in, for the header: their name, or their email address.
pub fn signed_in_as() -> Option<String> {
    SIGNED_IN.get().map(|session| session.display_name().unwrap_or("Signed in").to_owned())
}

/// The header's corner on a cloud page: who is signed in, and a way to sign out. The page acts as
/// that person's principal throughout, so it offers no other.
#[component]
pub fn SignedInAs() -> impl IntoView {
    view! {
        <span class="acting" title="The page acts as you">
            <span class="acting-label">{signed_in_as()}</span>
            <button class="btn subtle tiny" on:click=|_| sign_out()>"Sign out"</button>
        </span>
    }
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

/// The form for a new project, which the server makes owned by the person; the page then loads on
/// it. `first` when the person has none yet, which the form says, and then it offers no way back.
#[component]
fn NewProject(api: Api, first: bool) -> impl IntoView {
    let name = RwSignal::new(String::new());
    let failed = RwSignal::new(None::<String>);
    let making = RwSignal::new(false);
    let make = move |ev: leptos::ev::SubmitEvent| {
        ev.prevent_default();
        let wanted = name.get_untracked().trim().to_string();
        if wanted.is_empty() || making.get_untracked() {
            return;
        }
        making.set(true);
        let api = api.clone();
        spawn_local(async move {
            match api.create_project(&wanted).await {
                Ok(project) => session::load(&format!("/?{}={}", fwd_core::route::PROJECT_PARAM, project.id)),
                Err(failure) if failure.refuses_credential() => session_over(),
                Err(failure) => {
                    failed.set(Some(format!("The server did not make the project: {failure}")));
                    making.set(false);
                }
            }
        });
    };
    view! {
        <div class="boot-error">
            <h1>"New project"</h1>
            {first.then(|| view! { <p>"You have no projects yet. Name your first one; only you can see it."</p> })}
            <form on:submit=make>
                <p>
                    <input
                        type="text"
                        placeholder="Project name"
                        prop:value=move || name.get()
                        on:input=move |ev| name.set(event_target_value(&ev))
                    />
                    " "
                    <button class="btn primary" type="submit" disabled=move || making.get() || name.with(|n| n.trim().is_empty())>
                        "Make project"
                    </button>
                </p>
            </form>
            {move || failed.get().map(|failure| view! { <p>{failure}</p> })}
            {(!first).then(|| view! { <p><a href="/">"Back to your projects"</a></p> })}
        </div>
    }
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
