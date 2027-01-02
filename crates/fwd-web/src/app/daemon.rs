//! What only the page the daemon serves shows: its start, and the picker of who acts. It signs no one
//! in, and makes no project.

use super::BootError;
use crate::{fmt, session, store};
use ankurah::EntityId;
use leptos::prelude::*;

/// What the page calls its host in a sentence: "the daemon".
pub const HOST_NOUN: &str = "daemon";

/// Boots the page's node, then shows the app, or the card that says why it cannot.
pub async fn start() {
    match session::boot().await {
        Ok(()) => leptos::mount::mount_to_body(super::App),
        Err(reason) => {
            leptos::mount::mount_to_body(move || view! { <BootError reason=reason/> });
            session::announce("failed");
        }
    }
}

/// Who the page acts as, as the CLI's `--as` says whom a command acts as: the person by default, or
/// any principal of the project chosen here (those that belong to it: docs/DECISIONS.md, D106), to
/// whom everything the page writes from then on is attributed and on whose own Inbox and Questions
/// page the nav's links open (`session::acting`). Looking at another principal's inbox or questions
/// needs no switch here: those pages' own selector shows one other principal's without acting as them
/// (`whose.rs`). Handles are free text, so the options are grouped under what each principal is
/// (people, then agents by the role stored on them, the dormant agents last under a heading of their
/// own), show the bare handle, with the scopes each one's work is in beside a handle two or more
/// principals share (`store::principal_groups`), and carry the principal's id as their value.
#[component]
pub fn Acting() -> impl IntoView {
    let acting = session::acting();
    let on_change = {
        let acting = acting.clone();
        move |ev: leptos::ev::Event| {
            let Ok(id) = event_target_value(&ev).parse::<EntityId>() else { return };
            if let Some(p) = store::principals().into_iter().find(|p| p.id() == id) {
                acting.set(Some(p));
            }
        }
    };
    // The options are drawn again only when the groups change, and not at every write that stamps
    // its writer's principal (`fwd_core::dormancy::wrote`).
    let groups = Memo::new(move |_| store::principal_groups(session::acting().get().map(|p| p.id())));
    view! {
        <label class="acting" title="Act as this principal (the CLI's --as)">
            <span class="acting-label">"as"</span>
            <select on:change=on_change>
                {move || {
                    let current = acting.get().map(|p| p.id());
                    fmt::principal_options(groups.get(), current)
                }}
            </select>
        </label>
    }
}

/// Nothing: the daemon's page offers no form for a new project, which `fwd init` makes.
#[component]
pub fn NewProjectLink() -> impl IntoView {}

/// Nothing: the daemon's page has no one signed in to sign out.
#[component]
pub fn WayOut() -> impl IntoView {}
