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
//! Each thing open has a level of its own; which levels stay mounted is `overlay/levels.rs`'s, and what a
//! level shows `overlay/thing.rs`'s. The app's views read the app's store, which the companion view does
//! without: it is opened for the first thing that is drawn from it (`overlay/app_store.rs`). Where the
//! keyboard's focus goes as things open and close is `overlay/focus.rs`'s.

mod app_store;
mod focus;
mod levels;
mod thing;

use super::{Connected, ConnectionNote, TitleLine};
use crate::app::{NewerBuild, ReloadPage};
use crate::followed::Answer;
use crate::route::{self, Route};
use crate::thread::unsent::UNSENT;
use crate::{empty, keys, session, store};
use ankurah::EntityId;
use app_store::AppStore;
use fwd_core::route::SessionPage;
use leptos::prelude::*;
use levels::{PanelLevel, PanelLevels};
use std::collections::HashMap;
use thing::Thing;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::spawn_local;

/// What the parts of the panel share.
#[derive(Clone, Copy)]
struct Panel {
    levels: RwSignal<PanelLevels>,
    /// What each level's thing is, once the daemon has answered.
    things: RwSignal<HashMap<PanelLevel, Result<Thing, Answer>>>,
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

/// `page` with each thing open by the id `now` gives it, opened again in the same order: one that is open
/// by two ids is one, and what shows is still what was opened last.
fn with_ids_now(page: &SessionPage, now: impl Fn(EntityId) -> EntityId) -> SessionPage {
    page.open().iter().fold(page.closed(), |page, thing| page.opening(now(*thing)))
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
    let panel = Panel { levels, things, shown, app_store: AppStore::new() };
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
        let now = with_ids_now(&page, |thing| panel.thing(thing).map_or(thing, |now| now.id));
        if now != page {
            route::replace(Route::Session(now));
        }
    });
    let element = NodeRef::<leptos::html::Section>::new();
    let after_close = StoredValue::new(None);
    focus::follow(element, open, after_close);
    keys::on_escape(move || is_open.get_untracked(), || go(SessionPage::back));
    let name = move || match shown.get().and_then(|thing| panel.read(thing)) {
        Some(Ok(thing)) => thing.name(),
        Some(Err(answer)) => empty::says_absent(None, &answer),
        None => empty::LOADING.into(),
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

/// One thing open in the panel: read as it is mounted, for its name and its present id, and drawn once it
/// first shows, so that a page loaded with several things open draws the one it shows. A read that
/// failed is made again once the connection to the daemon is back, by mounting the thing anew; where the
/// level is held back, by words the person has not sent among others, it offers to reload the page
/// instead, as it does wherever nothing else would read it again.
#[component]
fn LevelView(panel: Panel, level: PanelLevel) -> impl IntoView {
    let Panel { levels, things, app_store, .. } = panel;
    spawn_local(async move {
        let thing = thing::read(level.thing).await;
        if levels.try_with_untracked(|levels| levels.mounted().contains(&level)) == Some(true) {
            things.try_update(|things| things.insert(level, thing));
        }
    });
    let thing = Memo::new(move |_| things.with(|things| things.get(&level).cloned()));
    let shows = Memo::new(move |_| panel.shown.get() == Some(level.thing));
    let drawn = Memo::new(move |was: Option<&bool>| was == Some(&true) || shows.get());
    // Drawn by the id it was opened by, which is the one it has once the address names it so.
    let to_draw = move || {
        let thing = thing.get()?.ok()?;
        (drawn.get() && thing.id == level.thing).then_some(thing)
    };
    let note = move || thing.get()?.ok()?.note();
    let content = move || {
        let Some(thing) = to_draw() else {
            let answer = match thing.get() {
                Some(Err(answer)) => answer,
                _ => Answer::Waiting,
            };
            // Why a read failed is said above.
            return (!matches!(answer, Answer::Failed(_)))
                .then(|| view! { <p class="empty">{empty::says_absent(None, &answer)}</p> }.into_any());
        };
        Some(match thing.model().map_or(Ok(()), |_| app_store.open()) {
            Ok(()) => thing.view(),
            Err(why) => {
                view! { <p class="error">{format!("What fwd holds could not be opened: {why}")}</p> }.into_any()
            }
        })
    };
    let failure = Memo::new(move |_| match thing.get()? {
        Err(Answer::Failed(why)) => Some(why),
        Err(_) => None,
        Ok(_) => {
            let thing = to_draw()?;
            let model = thing.model().filter(|_| app_store.open().is_ok())?;
            store::read_failure(thing.id, model)
        }
    });
    let lists_failure = Memo::new(move |_| {
        to_draw()?.model().filter(|_| app_store.open().is_ok()).and_then(|_| store::standing_failure())
    });
    let connected = expect_context::<Connected>().0;
    Effect::new(move |was: Option<bool>| {
        let now = connected.get();
        if now && was == Some(false) && failure.with_untracked(Option::is_some) {
            levels.update(|levels| levels.mount_anew(level, session::write_under_way(), holds_words));
        }
        now
    });
    let unread = move || {
        let this = failure.get().map(|why| format!("This could not be read: {why}"));
        let says = this.or_else(|| Some(format!("Not all of this could be read: {}", lists_failure.get()?)))?;
        Some(view! {
            <p class="reading-note" role="status">
                {says}
                {move || connected.get().then(|| view! { " " <ReloadPage/> })}
            </p>
        })
    };
    view! {
        <div class="overlay-level" id=level.element_id() class:shown=move || shows.get()>
            {note}
            {unread}
            {content}
        </div>
    }
}

/// Whether `level` holds words the person typed and has not sent: a text box in it is not empty, or a text
/// whose write failed stands apart in it (`thread/unsent.rs`). The page is asked, so that a box of any
/// of the app's views counts without telling anyone.
fn holds_words(level: PanelLevel) -> bool {
    let Some(element) =
        web_sys::window().and_then(|w| w.document()).and_then(|d| d.get_element_by_id(&level.element_id()))
    else {
        return false;
    };
    if element.query_selector(&format!(".{UNSENT}")).ok().flatten().is_some() {
        return true;
    }
    let Ok(boxes) = element.query_selector_all("textarea, input") else { return false };
    (0..boxes.length()).filter_map(|at| boxes.item(at)).any(|text_box| {
        let written = match text_box.dyn_into::<web_sys::HtmlTextAreaElement>() {
            Ok(text_box) => text_box.value(),
            Err(other) => match other.dyn_into::<web_sys::HtmlInputElement>() {
                Ok(input) if keys::is_text_field(&input) => input.value(),
                _ => return false,
            },
        };
        !written.trim().is_empty()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn thing(n: u8) -> EntityId {
        EntityId::from_bytes([n; 32])
    }

    fn page(open: &[u8]) -> SessionPage {
        open.iter().fold(SessionPage::new("s"), |page, n| page.opening(thing(*n)))
    }

    /// Thing 2 had the id 1 before it was renumbered. It is opened by that id alone; over another; over
    /// itself, which is then gone back to; and beneath itself, which leaves one of the two.
    #[test]
    fn a_thing_opened_by_a_former_id_is_open_by_the_one_it_has_now_and_still_shows() {
        let now = |id: EntityId| if id == thing(1) { thing(2) } else { id };
        for (open, names) in [(&[1][..], &[2][..]), (&[3, 1], &[3, 2]), (&[2, 3, 1], &[2]), (&[1, 2, 3], &[2, 3])] {
            assert_eq!(with_ids_now(&page(open), now), page(names), "{open:?}");
        }
        assert_eq!(with_ids_now(&page(&[2, 3]), now), page(&[2, 3]));
    }
}
