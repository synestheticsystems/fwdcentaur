//! What the page's keyboard handling needs to know about a key press and about the element that
//! has the focus, and who gets Escape on a page with a panel: the panel that fills the page in place of
//! its list (`panel.rs`), or what is open over a session's companion view (`companion/overlay.rs`).

use crate::lozenges;
use leptos::prelude::on_cleanup;
use send_wrapper::SendWrapper;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{Element, HtmlElement, HtmlInputElement, HtmlTextAreaElement, KeyboardEvent};

/// Enter without Shift, outside an input method's composition (whose Enter confirms the
/// composed text): it sends the box it is pressed in, and Shift+Enter starts a new line.
pub fn is_send(ev: &KeyboardEvent) -> bool {
    // 229 is the key code a browser reports for a key press that belongs to a composition.
    ev.key() == "Enter" && !ev.shift_key() && !ev.is_composing() && ev.key_code() != 229
}

/// No modifier held. A plain arrow moves between cards; with a modifier it keeps its usual
/// meaning (extending a text selection, jumping to the start of the text).
pub fn is_plain(ev: &KeyboardEvent) -> bool {
    !(ev.shift_key() || ev.alt_key() || ev.ctrl_key() || ev.meta_key())
}

/// Whether the caret is on the first line of a text box, and whether it is on the last. Lines
/// are the ones the text breaks into (a long line the box wraps counts as one line), and an
/// empty box is both. A selection that spans text is on neither, so the arrows first collapse
/// it as usual.
pub fn caret_lines(textarea: &HtmlTextAreaElement) -> (bool, bool) {
    // The selection offsets count UTF-16 code units, so the text is counted in them too.
    let text: Vec<u16> = textarea.value().encode_utf16().collect();
    let start = textarea.selection_start().ok().flatten().unwrap_or(0) as usize;
    let end = textarea.selection_end().ok().flatten().unwrap_or(0) as usize;
    caret_edges(&text, start, end)
}

/// `caret_lines` for `text` in UTF-16 code units with the selection running from `start` to `end`.
fn caret_edges(text: &[u16], start: usize, end: usize) -> (bool, bool) {
    if start != end {
        return (false, false);
    }
    let newline = u16::from(b'\n');
    let at = start.min(text.len());
    (!text[..at].contains(&newline), !text[at..].contains(&newline))
}

/// A control that takes typing or uses the arrow keys itself: a text box, a text input, a select,
/// or editable content. The page's own keys leave it alone.
pub fn is_text_field(element: &Element) -> bool {
    match element.tag_name().as_str() {
        "TEXTAREA" | "SELECT" => true,
        "INPUT" => element.dyn_ref::<HtmlInputElement>().is_none_or(|input| {
            !matches!(input.type_().as_str(), "checkbox" | "radio" | "button" | "submit" | "reset")
        }),
        _ => element.dyn_ref::<HtmlElement>().is_some_and(HtmlElement::is_content_editable),
    }
}

/// Escape pressed on a page with a panel, with what decides whether the panel takes it: the key is the
/// panel's only while the panel has something to do with it and nothing else on the page takes it.
#[derive(Clone, Copy, Default)]
struct Escape {
    /// A handler on the page used the key already: a reply box's Escape leaves the box for its row.
    used: bool,
    /// A modifier key was held with it.
    modified: bool,
    /// The panel stands where the key would take it away: it fills the page, or lies over it.
    open: bool,
    /// A text field has the keyboard, and Escape there is the field's.
    typing: bool,
    /// A lozenge's preview is open, and Escape closes it first.
    previewing: bool,
}

impl Escape {
    /// Whether this press is the panel's.
    fn is_the_panels(self) -> bool {
        self.open && !(self.used || self.modified || self.typing || self.previewing)
    }
}

/// Has Escape do `take` while `open` says that the page's panel stands where the key would take it
/// away, unless something else on the page takes the key first: a reply box, a text field, a lozenge's
/// open preview ([`Escape`]). The listener is on the document, which a key reaches after the page's own
/// elements and before the window, where the lozenge preview listens, so the preview is still open when
/// this one looks. It goes with the component it is asked for in, so that of the pages with a panel the
/// one shown is the only one listening.
pub fn on_escape(open: impl Fn() -> bool + 'static, take: impl Fn() + 'static) {
    let Some(document) = web_sys::window().and_then(|w| w.document()) else { return };
    let on_key = Closure::<dyn Fn(KeyboardEvent)>::new(move |ev: KeyboardEvent| {
        if ev.key() != "Escape" {
            return;
        }
        let active = web_sys::window().and_then(|w| w.document()).and_then(|d| d.active_element());
        let escape = Escape {
            used: ev.default_prevented(),
            modified: !is_plain(&ev),
            open: open(),
            typing: active.is_some_and(|a| is_text_field(&a)),
            previewing: lozenges::previewing(),
        };
        if escape.is_the_panels() {
            ev.prevent_default();
            take();
        }
    })
    .into_js_value();
    if document.add_event_listener_with_callback("keydown", on_key.unchecked_ref()).is_err() {
        return;
    }
    let (document, on_key) = (SendWrapper::new(document), SendWrapper::new(on_key));
    on_cleanup(move || {
        let _ = document.remove_event_listener_with_callback("keydown", on_key.unchecked_ref());
    });
}

#[cfg(test)]
mod tests {
    use super::{caret_edges, Escape};

    fn utf16(text: &str) -> Vec<u16> {
        text.encode_utf16().collect()
    }

    #[test]
    fn the_caret_is_on_the_first_or_last_line_by_line_breaks() {
        let text = utf16("ab\ncd");
        assert_eq!(caret_edges(&text, 1, 1), (true, false));
        assert_eq!(caret_edges(&text, 3, 3), (false, true));
        assert_eq!(caret_edges(&utf16(""), 0, 0), (true, true), "an empty box is both");
        assert_eq!(caret_edges(&utf16("one line"), 3, 3), (true, true));
        assert_eq!(caret_edges(&text, 0, 4), (false, false), "a selection collapses first");
    }

    #[test]
    fn offsets_count_utf16_code_units() {
        // The emoji takes two code units, so offset 2 is just after it, still on the first line.
        let text = utf16("\u{1F600}\nx");
        assert_eq!(caret_edges(&text, 2, 2), (true, false));
        assert_eq!(caret_edges(&text, 3, 3), (false, true));
    }

    /// Of a panel that fills the page in place of its list, and of one that lies over a companion view:
    /// each takes Escape while it stands so, and leaves it to whatever on the page uses the key itself.
    #[test]
    fn escape_is_the_panels_only_while_it_stands_and_nothing_else_on_the_page_takes_it() {
        let stands = Escape { open: true, ..Escape::default() };
        assert!(stands.is_the_panels());
        for (what, escape) in [
            ("the panel shares the page with its list, or nothing is open over the page", Escape::default()),
            ("a reply box used it to leave the box", Escape { used: true, ..stands }),
            ("a modifier key was held", Escape { modified: true, ..stands }),
            ("a text field has the keyboard", Escape { typing: true, ..stands }),
            ("a lozenge's preview is open", Escape { previewing: true, ..stands }),
        ] {
            assert!(!escape.is_the_panels(), "{what}");
        }
    }
}
