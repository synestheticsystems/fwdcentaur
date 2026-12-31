//! The panel over a companion view: what the page's address names after `?open=`, drawn over the page, so
//! that a thing is read and answered without leaving it. The address holds what is open, oldest first
//! (`fwd_core::route::SessionPage`), and the last shows; each step, "← Back", "Close" and Escape, goes to
//! another address, so that the browser's Back undoes the last of them, whichever it was, and a reload
//! shows the same things.
//!
//! In a window up to 900 px wide, the app's own line between its two arrangements, the panel fills the
//! window under the page's own title line, and the page beneath is made invisible as it stands; wider, it
//! stands at the right edge for the window's height, and the page takes the room at its left and stays
//! live. The page beneath is never unmounted for it, so its opened rows, unsent words and place are as
//! they were (`app.css`, `.overlay`).
//!
//! Each thing open has a level of its own; which levels stay mounted is `overlay/levels.rs`'s, how one is
//! read and drawn `overlay/level_view.rs`'s, what is said where its read failed `overlay/failed_read.rs`'s,
//! and what its thing is `overlay/thing.rs`'s. The app's views read the app's store, which the companion
//! view does without: it is opened for the first thing that is drawn from it (`overlay/app_store.rs`).
//! Where the keyboard's focus goes as things open and close is `overlay/focus.rs`'s.

mod app_store;
mod failed_read;
mod focus;
mod level_view;
mod levels;
mod thing;

use super::{Connected, ConnectionNote, TitleLine};
use crate::app::NewerBuild;
use crate::followed::Answer;
use crate::route::{self, Route};
use crate::{empty, keys, session};
use ankurah::EntityId;
use app_store::AppStore;
use failed_read::FailedRead;
use fwd_core::route::SessionPage;
use leptos::prelude::*;
use level_view::{holds_words, LevelView};
use levels::{PanelLevel, PanelLevels};
use std::collections::HashMap;
use thing::Thing;

/// What the parts of the panel share.
#[derive(Clone, Copy)]
struct Panel {
    levels: RwSignal<PanelLevels>,
    /// What each level's thing is, once the daemon has answered.
    things: RwSignal<HashMap<PanelLevel, Result<Thing, Answer>>>,
    /// The levels whose thing could not be read.
    failed_reads: Memo<HashMap<PanelLevel, FailedRead>>,
    /// The thing that shows.
    shown: Memo<Option<EntityId>>,
    app_store: AppStore,
}

impl Panel {
    /// What the daemon answered for `thing`, one of those open, once it has.
    fn read(self, thing: EntityId) -> Option<Result<Thing, Answer>> {
        let level = self.levels.with(|levels| levels.of(thing))?;
        self.things.with(|things| things.get(&level).cloned())
    }

    /// How the read of `thing`, one of those open, failed, where it did.
    fn failed_read(self, thing: EntityId) -> Option<FailedRead> {
        let level = self.levels.with(|levels| levels.of(thing))?;
        self.failed_reads.with(|failed| failed.get(&level).cloned())
    }

    /// What `thing`, one of those open, is, once it is read.
    fn thing(self, thing: EntityId) -> Option<Thing> {
        self.read(thing)?.ok()
    }
}

/// The session's page that the route names, with what is open over it; none once the page is leaving.
fn page() -> Option<SessionPage> {
    match route::route().get() {
        Route::Session(page) => Some(page),
        _ => None,
    }
}

/// Goes to the page that `step` gives from the one the address names now.
fn go(step: fn(&SessionPage) -> SessionPage) {
    if let Some(page) = untrack(page) {
        route::go(Route::Session(step(&page)));
    }
}

/// The panel. `title` and `waiting` are what the page's title line says, which the panel has at its head
/// where it fills the window, and `to_waiting` scrolls the page to what waits on the person.
#[component]
pub fn Overlay(
    title: Memo<String>,
    waiting: Memo<usize>,
    to_waiting: fn(),
    /// Whether anything is open, which the page beneath makes room for.
    is_open: Memo<bool>,
) -> impl IntoView {
    let page = Memo::new(|_| page());
    let open = Memo::new(move |_| page.with(|page| page.as_ref().map(|page| page.open().to_vec())).unwrap_or_default());
    let shown = Memo::new(move |_| open.with(|open| open.last().copied()));
    let beneath = Memo::new(move |_| open.with(|open| open.iter().rev().nth(1).copied()));
    let levels = RwSignal::new(PanelLevels::default());
    let things = RwSignal::new(HashMap::new());
    let connected = expect_context::<Connected>().0;
    let failed_reads = Memo::new(move |before: Option<&HashMap<PanelLevel, FailedRead>>| {
        let connected = connected.get();
        things.with(|things: &HashMap<PanelLevel, Result<Thing, Answer>>| {
            let failed = things.iter().filter_map(|(level, thing)| {
                let Err(Answer::Failed(why)) = thing else { return None };
                let before = before.and_then(|before| before.get(level));
                Some((*level, FailedRead::standing(why.clone(), connected, before)))
            });
            failed.collect()
        })
    });
    let panel = Panel { levels, things, failed_reads, shown, app_store: AppStore::new() };
    Effect::new(move |_| {
        let open = open.get();
        levels.update(|levels| levels.follow(&open, session::write_under_way(), holds_words));
    });
    Effect::new(move |_| {
        levels.with(|levels| things.update(|things| things.retain(|level, _| levels.mounted().contains(level))));
    });
    // An address that names a thing by an id it had before it was renumbered, from a note or a bookmark,
    // is put in place of by the one that names it now: the app's views wait for that on their own pages.
    Effect::new(move |_| {
        let Some(page) = page.get() else { return };
        let here = Route::Session(page);
        let now = here.with_ids(|thing| panel.thing(thing).map_or(thing, |now| now.id));
        if now != here {
            route::replace(now);
        }
    });
    let element = NodeRef::<leptos::html::Section>::new();
    let after_close = StoredValue::new(None);
    focus::follow(element, open, after_close);
    keys::on_escape(move || is_open.get_untracked(), || go(SessionPage::back));
    let name = move || {
        let Some(thing) = shown.get() else { return empty::LOADING.into() };
        if let Some(failed) = panel.failed_read(thing) {
            return failed.label(connected.get());
        }
        match panel.read(thing) {
            Some(Ok(thing)) => thing.name(),
            Some(Err(answer)) => empty::says_absent(None, &answer),
            None => empty::LOADING.into(),
        }
    };
    let back = move || {
        beneath.get().map(|beneath| {
            let to =
                move || panel.thing(beneath).map_or_else(|| "Back".into(), |thing| format!("Back to {}", thing.name()));
            // Back goes with the last thing beneath, and would take the focus along.
            let go_back = move |_| {
                focus::to_panel(element);
                go(SessionPage::back);
            };
            view! {
                <button type="button" class="btn subtle panel-back" title=to aria-label=to on:click=go_back>
                    "← Back"
                </button>
            }
        })
    };
    view! {
        <section class="overlay" class:open=move || is_open.get() node_ref=element role="region" tabindex="-1"
            aria-label=name>
            {move || is_open.get().then(|| view! {
                <div class="overlay-head">
                    <NewerBuild/>
                    <TitleLine title=title waiting=waiting to_waiting=Callback::new(move |()| {
                        after_close.set_value(Some(to_waiting));
                        go(SessionPage::closed);
                    })/>
                    <ConnectionNote/>
                </div>
            })}
            <div class="panel-bar">
                {back}
                <button type="button" class="btn subtle panel-close" title="Close the panel" on:click=|_| go(SessionPage::closed)>
                    "Close"
                </button>
            </div>
            <div class="overlay-levels">
                <For each=move || levels.with(|levels| levels.mounted().to_vec()) key=|level| *level children=move |level| {
                    view! { <LevelView panel=panel level=level/> }
                }/>
            </div>
        </section>
    }
}
