//! Where the keyboard's focus goes as things are opened and closed over a companion view.

use ankurah::EntityId;
use leptos::prelude::*;
use wasm_bindgen::JsCast;

/// Gives `element` the keyboard's focus without scrolling the page to it.
fn take(element: &web_sys::HtmlElement) {
    let options = web_sys::FocusOptions::new();
    options.set_prevent_scroll(true);
    let _ = element.focus_with_options(&options);
}

/// Gives the panel the keyboard's focus, for a control of its own that goes with what it does.
pub fn to_panel(panel: NodeRef<leptos::html::Section>) {
    if let Some(panel) = panel.get_untracked() {
        take(&panel);
    }
}

/// Moves the keyboard's focus with what is open: to the panel when a thing is opened, never into a box,
/// and back to what had it once the panel is closed, if that is still there. A page loaded with something
/// open takes no focus, which stays in the chat beside it. `after_close` is what a close was made for,
/// done in place of that once the page beneath shows.
pub fn follow(
    panel: NodeRef<leptos::html::Section>,
    open: Memo<Vec<EntityId>>,
    after_close: StoredValue<Option<fn()>>,
) {
    let opened_from = StoredValue::new_local(None::<web_sys::HtmlElement>);
    Effect::new(move |was: Option<Vec<EntityId>>| {
        let now = open.get();
        let (Some(was), Some(panel)) = (was, panel.get_untracked()) else { return now };
        let active = web_sys::window().and_then(|w| w.document()).and_then(|d| d.active_element());
        let within = active.as_ref().is_some_and(|active| panel.contains(Some(active)));
        if now.is_empty() {
            let back = opened_from.try_update_value(Option::take).flatten();
            let instead = after_close.try_update_value(Option::take).flatten();
            let free = within || active.is_none_or(|active| active.tag_name() == "BODY");
            // Once the page beneath shows again: nothing invisible takes the focus.
            request_animation_frame(move || match (instead, back) {
                (Some(instead), _) => instead(),
                (None, Some(back)) if free && back.is_connected() => take(&back),
                _ => {}
            });
        } else if was.is_empty() {
            opened_from.set_value(active.and_then(|active| active.dyn_into().ok()));
            take(&panel);
        } else if was.last() != now.last() && within {
            // What had it is in a level that no longer shows.
            take(&panel);
        }
        now
    });
}
