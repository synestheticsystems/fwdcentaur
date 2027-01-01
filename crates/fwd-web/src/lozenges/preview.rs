//! The one preview of whatever lozenge the pointer rests on or the keyboard is on, beside it: what
//! it says of each kind of thing, when it opens and closes, and where it stands. On a touch screen
//! the first tap on a lozenge opens it and it carries an "open" link. On a session's page it is also the
//! card of an address on the web, beside the link that was clicked (`lozenges/address_card.rs`).

use super::address_card::{address_card, WebAddress};
use super::{destination, href, next_serial, revealed_instead, FileVersion, Target};
use crate::thread::Model;
use crate::{anchor_row, decision_row, empty, fmt, message_row, person, references, route, store};
use ankurah::EntityId;
use fwd_core::anchor_name::AnchorName;
use fwd_core::file_mention::Version;
use fwd_core::messages;
use fwd_core::ops;
use leptos::prelude::*;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;

/// The preview's element id.
const PREVIEW: &str = "loz-preview";

/// What the preview shows, and beside which lozenge or link, by its element id.
#[derive(Clone, Debug, PartialEq)]
struct Open {
    shows: Shows,
    element: String,
    /// Opened by a tap, or by a click on an address: it stays until a press elsewhere, and what a lozenge
    /// names carries an "open" link.
    pinned: bool,
    /// Opened by the keyboard for what the person does in it: the keyboard's focus goes to its first
    /// button, and back to the link once it closes.
    takes_focus: bool,
}

#[derive(Clone, Debug, PartialEq)]
enum Shows {
    /// What a lozenge names.
    Named(Target),
    /// An address a link leads to.
    Address(WebAddress),
}

fn preview() -> ArcRwSignal<Option<Open>> {
    static OPEN: OnceLock<ArcRwSignal<Option<Open>>> = OnceLock::new();
    OPEN.get_or_init(|| ArcRwSignal::new(None)).clone()
}

/// Whether the preview is open: Escape then closes it and means nothing else (`keys.rs`).
pub fn previewing() -> bool {
    preview().with_untracked(Option::is_some)
}

/// Whether the last press on a lozenge came from a finger or a pen rather than a mouse.
pub(super) static TOUCHED: AtomicBool = AtomicBool::new(false);

fn document() -> Option<web_sys::Document> {
    web_sys::window().and_then(|w| w.document())
}

/// The preview's element, while the page has drawn it.
fn preview_element() -> Option<web_sys::HtmlElement> {
    document()?.get_element_by_id(PREVIEW)?.dyn_into().ok()
}

/// Gives the preview its place and its visibility in the VS Code webview as in a browser: sets
/// each of `properties` on the element's style object, or removes it where its value is None,
/// never through the `style` attribute. The webview's Content Security Policy (`pageHtml` in the
/// extension) takes styles only from the page's stylesheet and from elements carrying the
/// document's nonce, so it refuses a style attribute the page writes, which then never applies;
/// it does not govern the style object. Written as an attribute, the place was refused, and the
/// preview opened at the webview's top left instead of beside its lozenge (Daniel, 2026-09-28).
fn restyle(pop: &web_sys::HtmlElement, properties: &[(&str, Option<&str>)]) {
    let style = pop.style();
    for (name, value) in properties {
        let _ = match value {
            Some(value) => style.set_property(name, value),
            None => style.remove_property(name).map(|_| ()),
        };
    }
}

/// Shows what `target`, which the lozenge `element` names, is.
pub(super) fn show(target: Target, element: &str, pinned: bool) {
    open_beside(Open { shows: Shows::Named(target), element: element.into(), pinned, takes_focus: false });
}

/// Shows the card of `address` beside `link`, which leads there; `by_keyboard` where Enter opened it.
pub fn show_address(link: &web_sys::Element, address: WebAddress, by_keyboard: bool) {
    // A link in a text has no id of its own, by which the preview finds what it stands beside.
    if link.id().is_empty() {
        link.set_id(&format!("web-link-{}", next_serial()));
    }
    open_beside(Open { shows: Shows::Address(address), element: link.id(), pinned: true, takes_focus: by_keyboard });
}

fn open_beside(open: Open) {
    // Out of sight until it is placed beside its lozenge, and at the view's left edge, where it
    // takes its full width to be measured.
    if let Some(pop) = preview_element() {
        restyle(&pop, &[("visibility", Some("hidden")), ("left", Some("0")), ("top", Some("0"))]);
    }
    preview().set(Some(open));
}

fn hide() {
    let open = preview();
    let Some(closing) = open.get_untracked() else { return };
    if closing.takes_focus && has_focus() {
        give_focus(document().and_then(|d| d.get_element_by_id(&closing.element)));
    }
    open.set(None);
}

/// Whether the keyboard's focus is in the preview.
fn has_focus() -> bool {
    let active = document().and_then(|d| d.active_element());
    active.is_some_and(|active| preview_element().is_some_and(|pop| pop.contains(Some(&active))))
}

fn give_focus(element: Option<web_sys::Element>) {
    if let Some(element) = element.and_then(|e| e.dyn_into::<web_sys::HtmlElement>().ok()) {
        let _ = element.focus();
    }
}

/// Closes the preview when it is this lozenge's and no tap pinned it.
pub(super) fn hide_unpinned(element: &str) {
    let open = preview();
    if open.with_untracked(|o| o.as_ref().is_some_and(|o| !o.pinned && o.element == element)) {
        open.set(None);
    }
}

/// Whether the device has no pointer that hovers (a phone, a tablet).
fn cannot_hover() -> bool {
    web_sys::window().and_then(|w| w.match_media("(hover: none)").ok().flatten()).is_some_and(|m| m.matches())
}

/// A click on a lozenge. A mouse or the keyboard (Enter) follows its link. A tap on a touch
/// screen, which has no hover, opens the preview first, pinned; a second tap on the same lozenge
/// follows the link.
pub(super) fn clicked(ev: web_sys::MouseEvent, target: Target, element: &str) {
    let keyboard = ev.detail() == 0;
    let touch = !keyboard && (TOUCHED.load(Ordering::Relaxed) || cannot_hover());
    let pinned_here = preview().with_untracked(|o| o.as_ref().is_some_and(|o| o.pinned && o.element == element));
    if !touch || pinned_here {
        hide();
        revealed_instead(&ev, target);
        return;
    }
    ev.prevent_default();
    show(target, element, true);
}

/// Where a lozenge sits in the view: its left edge, its top and its bottom, in CSS pixels from the
/// view's top left corner, as the browser measures it.
#[derive(Clone, Copy, Debug)]
struct Spot {
    left: f64,
    top: f64,
    bottom: f64,
}

/// A width and a height, in CSS pixels.
#[derive(Clone, Copy, Debug)]
struct Size {
    width: f64,
    height: f64,
}

/// The room between a lozenge and its preview, in CSS pixels.
const GAP: f64 = 6.0;
/// The least room the preview leaves between itself and the view's edges, in CSS pixels.
const MARGIN: f64 = 8.0;

/// Where the preview's top left corner goes, so that it shows beside its lozenge and inside the
/// view: beneath the lozenge when the view has room for it there, above the lozenge when the view
/// has room there instead, and else at the foot of the view (at its top, in a view shorter than
/// the preview); its left edge at the lozenge's, moved left as far as the view's right edge needs
/// and never past the view's left edge. `card` is the preview's size and `view` the view's.
fn beside(lozenge: Spot, card: Size, view: Size) -> (f64, f64) {
    let top = if lozenge.bottom + GAP + card.height + MARGIN <= view.height {
        lozenge.bottom + GAP
    } else if lozenge.top - GAP - card.height >= MARGIN {
        lozenge.top - GAP - card.height
    } else {
        (view.height - card.height - MARGIN).max(MARGIN)
    };
    let left = lozenge.left.min(view.width - card.width - MARGIN).max(MARGIN);
    (left, top)
}

/// Puts the preview beside its lozenge where [`beside`] says, and shows it; closes it once the
/// lozenge has gone or scrolled out of sight.
fn place() {
    let Some(open) = preview().get_untracked() else { return };
    let Some(document) = document() else { return };
    let (Some(lozenge), Some(pop)) = (document.get_element_by_id(&open.element), preview_element()) else {
        hide();
        return;
    };
    let Some(window) = web_sys::window() else { return };
    let size = |v: Result<JsValue, JsValue>| v.ok().and_then(|v| v.as_f64()).unwrap_or(0.0);
    let view = Size { width: size(window.inner_width()), height: size(window.inner_height()) };
    let r = lozenge.get_bounding_client_rect();
    if r.bottom() < 0.0 || r.top() > view.height {
        hide();
        return;
    }
    let card = Size { width: f64::from(pop.offset_width()), height: f64::from(pop.offset_height()) };
    let (left, top) = beside(Spot { left: r.left(), top: r.top(), bottom: r.bottom() }, card, view);
    let (left, top) = (format!("{left:.0}px"), format!("{top:.0}px"));
    restyle(&pop, &[("left", Some(left.as_str())), ("top", Some(top.as_str())), ("visibility", None)]);
}

/// Escape closes the preview; a press anywhere but on its lozenge or on the preview itself closes
/// it (a tap elsewhere, on a touch screen); scrolling carries it along with its lozenge. Installed
/// once, for the page's life.
fn listen() {
    static LISTENING: OnceLock<()> = OnceLock::new();
    LISTENING.get_or_init(|| {
        let Some(window) = web_sys::window() else { return };
        let keydown = Closure::<dyn FnMut(web_sys::KeyboardEvent)>::new(|ev: web_sys::KeyboardEvent| {
            if ev.key() == "Escape" {
                hide();
            }
        });
        let _ = window.add_event_listener_with_callback("keydown", keydown.as_ref().unchecked_ref());
        keydown.forget();
        let press = Closure::<dyn FnMut(web_sys::Event)>::new(|ev: web_sys::Event| {
            let Some(open) = preview().get_untracked() else { return };
            let Some(target) = ev.target().and_then(|t| t.dyn_into::<web_sys::Node>().ok()) else { return };
            let within =
                |id: &str| document().and_then(|d| d.get_element_by_id(id)).is_some_and(|e| e.contains(Some(&target)));
            if !within(PREVIEW) && !within(&open.element) {
                hide();
            }
        });
        let _ = window.add_event_listener_with_callback_and_bool("pointerdown", press.as_ref().unchecked_ref(), true);
        press.forget();
        let scroll = Closure::<dyn FnMut()>::new(|| {
            if preview().with_untracked(Option::is_some) {
                place();
            }
        });
        let _ = window.add_event_listener_with_callback_and_bool("scroll", scroll.as_ref().unchecked_ref(), true);
        scroll.forget();
    });
}

/// The one preview on the page: what the lozenge the pointer rests on names, beside it, as long
/// as the pointer stays, the keyboard's focus is on it, or (on a touch screen) until a tap
/// elsewhere. It reads the page's standing queries and opens none of its own.
#[component]
pub fn LozengePreview() -> impl IntoView {
    listen();
    let open = preview();
    Effect::new({
        let open = open.clone();
        move |_| {
            let Some(takes_focus) = open.with(|o| o.as_ref().map(|o| o.takes_focus)) else { return };
            request_animation_frame(move || {
                place();
                if takes_focus {
                    give_focus(preview_element().and_then(|pop| pop.query_selector("button").ok().flatten()));
                }
            });
        }
    });
    // It closes whenever the page goes somewhere else.
    let route = route::route();
    Effect::new(move |ran: Option<()>| {
        route.track();
        if ran.is_some() {
            hide();
        }
    });
    let shown = open.clone();
    // An address's card has buttons, which a tooltip has not.
    let shows_address = Memo::new({
        let open = open.clone();
        move |_| open.with(|o| matches!(o, Some(Open { shows: Shows::Address(_), .. })))
    });
    view! {
        <div class="loz-preview" id=PREVIEW hidden=move || shown.with(Option::is_none)
            role=move || if shows_address.get() { "group" } else { "tooltip" }
            aria-label=move || shows_address.get().then_some("the link's address")>
            {move || open.get().map(|o| match o.shows {
                Shows::Named(target) => content(target, o.pinned),
                Shows::Address(address) => address_card(address, hide),
            })}
        </div>
    }
}

fn content(target: Target, pinned: bool) -> AnyView {
    let body = match target {
        Target::Task(id) => task_preview(id),
        Target::Decision(id) => decision_preview(id),
        Target::Message(id) => message_preview(id),
        Target::Scope(id) => scope_preview(id),
        Target::Anchor(id) => anchor_preview(id),
        Target::File(id, version) => file_preview(id, version),
        Target::Principal(id) => person_preview(id),
        Target::Unknown(id) => {
            view! { <p class="muted">{move || format!("{}: {}", fmt::short(id), empty::absent(id, None))}</p> }
                .into_any()
        }
    };
    // A touch screen has no hover to preview with, so the first tap shows this; the link goes on.
    let open = pinned.then(|| href(target)).flatten().map(|to| {
        view! {
            <a class="btn tiny loz-open" href=to
                on:click=move |ev| {
                    hide();
                    revealed_instead(&ev, target);
                }>
                "open"
            </a>
        }
    });
    view! { {body} {open} }.into_any()
}

fn task_preview(id: EntityId) -> AnyView {
    (move || {
        let Some((t, (title, _, why, _, priority, labels))) = store::task(id) else {
            return view! { <p class="muted">{empty::absent(id, Some(Model::Task))}</p> }.into_any();
        };
        let status = t.status().ok();
        let priority = priority.priority().ok().flatten().map(|p| format!("P{p}"));
        let scopes: Vec<String> = store::scopes_of_task(id).into_iter().map(store::scope_label).collect();
        let assignee = ops::assignee_of(&t).ok().flatten().map(|p| format!("assignee {}", store::handle_of(p)));
        let why = ops::text(why.reason()).unwrap_or_default();
        view! {
            <div class="loz-preview-head">
                <span class="mono">{fmt::short(id)}</span>" "<strong>{store::named(title.title().unwrap_or_default(), &t)}</strong>
                {crate::labels::pills(crate::labels::of(&labels))}
            </div>
            <div class="pills">
                {status.map(|s| view! { <span class=format!("pill status-{s}")>{fmt::status_label(s)}</span> })}
                {priority.map(|p| view! { <span class="pill">{p}</span> })}
                {scopes.into_iter().map(|s| view! { <span class="pill scope-active">{s}</span> }).collect_view()}
                {assignee.map(|a| view! { <span class="pill">{a}</span> })}
            </div>
            {(!why.trim().is_empty()).then(|| view! { <p class="clamp clamp-3"><span class="muted">"why: "</span>{why}</p> })}
        }
        .into_any()
    })
    .into_any()
}

fn decision_preview(id: EntityId) -> AnyView {
    (move || {
        let Some((d, title)) = store::decision(id) else {
            return view! { <p class="muted">{empty::absent(id, Some(Model::Decision))}</p> }.into_any();
        };
        let ruling = ops::text(d.decision()).unwrap_or_default();
        view! {
            <div class="loz-preview-head">
                <span class="decision-number">{format!("D{}", d.number().unwrap_or(0))}</span>" "<strong>{store::named(title.title().unwrap_or_default(), &d)}</strong>
            </div>
            <div class="pills">
                {d.status().ok().map(|s| view! { <span class=format!("pill decision-{s}")>{s.to_string()}</span> })}
                {d.area().ok().flatten().map(|a| view! { <span class="pill area">{a}</span> })}
            </div>
            <div class="muted">{decision_row::ruled(&d)}</div>
            {(!ruling.trim().is_empty()).then(|| view! { <p class="clamp clamp-2">{ruling}</p> })}
        }
        .into_any()
    })
    .into_any()
}

fn message_preview(id: EntityId) -> AnyView {
    (move || {
        let Some(m) = store::message(id) else {
            return view! { <p class="muted">{empty::absent(id, Some(Model::Message))}</p> }.into_any();
        };
        let author = message_row::author(&m);
        let (_, (said, written, routing)) = &m;
        let to = message_row::addressee(routing);
        view! {
            <div class="loz-preview-head">
                <strong>{author}</strong>
                {to.map(|to| view! { <span class="muted">" to "</span><span>{to}</span> })}
                " "<span class="muted">{fmt::ago(messages::written_at(written).unwrap_or(0))}</span>
            </div>
            <p class="clamp clamp-6">{references::plain(&ops::text(said.content()).unwrap_or_default())}</p>
        }
        .into_any()
    })
    .into_any()
}

fn scope_preview(id: EntityId) -> AnyView {
    (move || {
        let Some((s, title)) = store::scope(id) else {
            return view! { <p class="muted">{empty::absent(id, Some(Model::Scope))}</p> }.into_any();
        };
        let intention = ops::text(s.intention()).unwrap_or_default();
        view! {
            <div class="loz-preview-head"><strong>{store::named(title.title().unwrap_or_default(), &s)}</strong></div>
            <div class="pills">
                {s.status().ok().map(|st| view! { <span class=format!("pill scope-{st}")>{st.to_string()}</span> })}
            </div>
            {(!intention.trim().is_empty()).then(|| view! { <p class="clamp clamp-3">{intention}</p> })}
        }
        .into_any()
    })
    .into_any()
}

fn anchor_preview(id: EntityId) -> AnyView {
    (move || {
        let Some(a) = store::anchor(id) else {
            return view! { <p class="muted">{empty::absent(id, Some(Model::Anchor))}</p> }.into_any();
        };
        let shown = anchor_row::Shown::of(&a);
        // Where the lines are now is per checkout, kept on the machine that resolved them, so the
        // browser shows the lines as anchored.
        let head: String = shown.text.lines().take(4).collect::<Vec<_>>().join("\n");
        view! {
            <div class="loz-preview-head mono">{shown.heading()}</div>
            {(!head.trim().is_empty()).then(|| view! { <pre class="anchor-text preview-text">{head}</pre> })}
        }
        .into_any()
    })
    .into_any()
}

/// A file a mention names: its path and the version named (`anchor_name::AnchorName::file_at`),
/// and which version that is in a sentence, the whole commit's id among them.
fn file_preview(id: EntityId, version: FileVersion) -> AnyView {
    (move || {
        let Some(a) = store::anchor(id) else {
            return view! { <p class="muted">{empty::absent(id, Some(Model::Anchor))}</p> }.into_any();
        };
        let version = version.version();
        let name = AnchorName::file_at(&a.path().unwrap_or_default(), &version);
        view! {
            <div class="loz-preview-head">
                <span class="mono">{name.place}</span>" "<span class="pill basis">{name.version}</span>
            </div>
            <p class="muted">{file_version_sentence(&version)}</p>
        }
        .into_any()
    })
    .into_any()
}

/// Which version of a file a mention names, in a sentence for its preview.
pub fn file_version_sentence(version: &Version) -> String {
    match version {
        Version::Worktree => {
            "The whole file as it stood on disk when the message was written, unstaged changes included.".into()
        }
        Version::Index => "The whole file as the index held it when the message was written.".into(),
        Version::Commit(commit) => format!("The whole file at commit {commit}."),
    }
}

fn person_preview(id: EntityId) -> AnyView {
    (move || {
        let Some(p) = store::principal(id) else {
            return view! { <p class="muted">{empty::absent(id, Some(Model::Principal))}</p> }.into_any();
        };
        let inactive = !p.active().unwrap_or(false);
        view! {
            <div class="loz-preview-head">
                <strong>{p.display_name().unwrap_or_default()}</strong>" "<span class="muted">{store::named(p.handle().unwrap_or_default(), &p)}</span>
            </div>
            <div class="pills">
                <span class="pill">{person::role(&p)}</span>
                {inactive.then(|| view! { <span class="pill">"inactive"</span> })}
            </div>
            {move || destination(Target::Principal(id)).is_none().then(|| view! {
                <p class="muted">"No page of its own yet: this lozenge leads nowhere."</p>
            })}
        }
        .into_any()
    })
    .into_any()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Where the preview of a lozenge 19 px high opens, case by case: the lozenge's left edge and
    /// top, the preview's size, the view's, and the preview's top left corner. The view is 600 by
    /// 900 and the preview 360 by 126 unless a case says otherwise.
    #[test]
    fn a_preview_opens_beneath_its_lozenge_else_above_it_and_stays_inside_the_view() {
        let (view, card) = (Size { width: 600.0, height: 900.0 }, Size { width: 360.0, height: 126.0 });
        let short = |height| Size { width: 600.0, height };
        let tall = Size { width: 360.0, height: 150.0 };
        let cases = [
            ("room beneath: just beneath, at the lozenge's left edge", (40.0, 100.0), card, view, (40.0, 125.0)),
            ("just room beneath, the margin kept at the foot", (40.0, 741.0), card, view, (40.0, 766.0)),
            ("a pixel lower, no room beneath: above", (40.0, 742.0), card, view, (40.0, 610.0)),
            ("at the view's foot: above", (40.0, 857.0), card, view, (40.0, 725.0)),
            ("near the right edge: moved left, the margin kept", (500.0, 100.0), card, view, (232.0, 125.0)),
            ("near the left edge: the margin kept", (2.0, 100.0), card, view, (8.0, 125.0)),
            ("room neither beneath nor above: at the view's foot", (40.0, 90.0), tall, short(200.0), (40.0, 42.0)),
            ("a view shorter than the preview: at its top", (40.0, 30.0), tall, short(100.0), (40.0, 8.0)),
        ];
        for (case, (left, top), card, view, corner) in cases {
            assert_eq!(beside(Spot { left, top, bottom: top + 19.0 }, card, view), corner, "{case}");
        }
    }
}
