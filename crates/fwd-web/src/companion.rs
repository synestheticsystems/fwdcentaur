//! A Claude Code session's companion view, `#/sessions/<session id>`: one session's page, opened
//! beside its chat in the desktop's browser pane (380 to 720 px wide) or in a browser, so that the
//! person stays aligned with what the session works toward and answers it from there (Daniel,
//! 2026-11-15, D226: "Lets call this the session companion view. Presumably it should be built into
//! the main fwd app, but minus all the general navigation, and highly focused for this one
//! session."). It shows what `fwd session view` gives the pane beside the chat, all of it, where the
//! pane's is cut to a size, made by the same reads (`fwd_core::session_view`) and kept current by the
//! same live queries (`follow.rs`), under the same title, with none of the app's navigation: the
//! session's Active Intentions first, then, after a bit of vertical whitespace, what the session's
//! agents hold (Daniel, 2026-11-13: "the header should say fwd Current Session or something like
//! that / and the section heading for the first section should say Active Intentions, then the list
//! of intentions. / then a bit of vertical whitespace, then the rest of the stuff actively
//! associated with this session in whatever form"), in sections that stand once each for the whole
//! session (D309, "On the Current Session page Waiting On You and Working On are top-level sections:
//! questions are listed by priority with a muted lozenge for who asks, and only Working On may be
//! divided by agent"). At the right of its title the header says how many questions wait on the
//! person, while any does, and leads there, since a long list of intentions can put the first
//! question out of sight. Each part of the page takes the id of what it draws and looks it up in the
//! document as the document changes, so that a record is drawn again only when it changes itself,
//! and stays open or closed as the person left it. What the person typed in answer to a question, or
//! sent and the daemon has not confirmed, is the page's, not its row's (`replies.rs`), and so is an
//! intention they removed from the session, whose row leaves the document (`intention/removals.rs`).
//! What the page's address names as open stands in a panel over the page (`overlay.rs`), which the page
//! beneath goes on showing as it was.

mod answer;
mod follow;
mod guard;
mod intention;
pub mod mark;
mod markdown;
mod overlay;
mod record;
mod replies;
mod section;
mod this_page;

use crate::app::ReloadBar;
use crate::route::{self, Route};
use crate::{empty, lozenges, session};
use ankurah::signals::Get as AnkurahGet;
use ankurah::EntityId;
use follow::{Follow, ReadCount};
use fwd_core::session_view::{Document, ListKind, OUT_OF_REACH, TITLE};
use leptos::prelude::*;
use overlay::{Overlay, Panel};
use replies::{Replies, RepliesApart};
use section::{show_waiting_on_you, Expanded, Lines, Section};
use send_wrapper::SendWrapper;
use std::time::Duration;
use this_page::ThisPage;

/// What the page says while its connection is lost and the bar over it offers the page of the
/// daemon's newer build: the daemon answers, and may never take this page's connection again, so
/// nothing promises that the page will show the session again by itself, as [`OUT_OF_REACH`] does.
const CONNECTION_LOST: &str = "This page has lost its connection to fwd's daemon; this is what the daemon last said.";

/// What the panel over the page says of a thing whose read failed with the connection lost, while it is: the
/// page's note above the panel has said that the daemon is out of reach, and the read is made again once it
/// answers.
const UNREAD_DISCONNECTED: &str = "This will show when the daemon answers.";

/// What it says of one that still stands unread with the connection back, as words in the panel that are
/// not sent hold it.
const UNREAD_WHILE_DISCONNECTED: &str =
    "This could not be read while this page had lost its connection to fwd's daemon.";

/// Whether the page's connection to the daemon is up, for the parts that write.
#[derive(Clone, Copy)]
pub struct Connected(pub Signal<bool>);

/// What makes the ages on the page read the clock again, once a minute ([`keep_ages`]).
#[derive(Clone)]
pub struct Minute(pub ArcTrigger);

/// The companion view of the Claude Code session `session`.
#[component]
pub fn Companion(session: String) -> impl IntoView {
    let this_page = ThisPage::new(session.clone(), session::page_address());
    provide_context(this_page.clone());
    let follow = Follow::start(session);
    let doc: Signal<Option<Document>> = follow.shown().into();
    // Which read gave what the page shows, for a removal to know when a read since shows its row.
    provide_context(Signal::<ReadCount>::from(follow.count()));
    let follow = SendWrapper::new(follow);
    // While the connection to the daemon is lost the page keeps what it shows, says so, and lets
    // nothing be sent; drafts stay where they are written.
    let connected = Memo::new(move |_| session::client().connection_state().get().to_string() == "Connected");
    provide_context(Connected(connected.into()));
    Effect::new({
        let follow = follow.clone();
        move |was: Option<bool>| {
            let now = connected.get();
            match (was, now) {
                (None | Some(true), false) => follow.lost(),
                (Some(false), true) => follow.back(),
                _ => {}
            }
            now
        }
    });
    on_cleanup(move || follow.stop());
    provide_context(RwSignal::new(Replies::default()));
    provide_context(RwSignal::new(intention::Removals::default()));
    provide_context(RwSignal::new(Expanded::default()));
    let panel = Panel::new();
    keep_ages();
    let title = Memo::new(move |_| doc.with(|d| d.as_ref().map_or_else(|| TITLE.to_string(), |d| d.title.clone())));
    // The tab says what the page shows, and the app's name again once the page shows the app.
    Effect::new(move |_| set_tab_title(&title.get()));
    on_cleanup(|| set_tab_title("fwd"));
    let waiting = Memo::new(move |_| doc.with(|d| d.as_ref().map_or(0, how_many_wait)));
    let lines = Memo::new(move |_| doc.with(|d| d.as_ref().map(|d| d.lines.clone()).unwrap_or_default()));
    let sections = Memo::new(move |_| doc.with(|d| d.as_ref().map(sections_of).unwrap_or_default()));
    // The question opened at the page's first draw, ready to answer: decided once, by the first
    // document read.
    let first = Memo::new(move |decided: Option<&Option<Option<EntityId>>>| match decided {
        Some(Some(first)) => Some(*first),
        _ => doc.with(|d| d.as_ref().map(first_waiting)),
    });
    let first = Signal::derive(move || first.get().flatten());
    let route = route::route();
    let is_open =
        Memo::new(move |_| route.with(|route| matches!(route, Route::Session(page) if !page.open().is_empty())));
    view! {
        <div class="companion-root" on:click=move |ev| guard::hold(&ev, &this_page)>
            <div class="companion-column" class:beneath=move || is_open.get()>
                <div class="companion">
                    <ReloadBar/>
                    <TitleLine title=title waiting=waiting to_waiting=Callback::new(|()| show_waiting_on_you())/>
                    <ConnectionNote/>
                    <RepliesApart doc=doc panel=panel/>
                    <main class="companion-content">
                        {move || doc.with(Option::is_none).then(|| view! { <p class="muted">{empty::LOADING}</p> })}
                        <Lines class="document-lines" lines=lines.into()/>
                        <For each=move || sections.get() key=|section| *section children=move |section| {
                            view! { <Section doc=doc section=section first=first/> }
                        }/>
                    </main>
                </div>
            </div>
            <Overlay panel=panel title=title waiting=waiting to_waiting=show_waiting_on_you is_open=is_open/>
            // What a lozenge in the panel names, on hover, as on the app's own pages: beside the panel and not
            // in it, since it may reach past the panel's edge.
            <lozenges::LozengePreview/>
        </div>
    }
}

/// The page's title line: its title, and at its right how many questions wait on the person, while any
/// does, a click on which does `to_waiting`.
#[component]
fn TitleLine(title: Memo<String>, waiting: Memo<usize>, to_waiting: Callback<()>) -> impl IntoView {
    let any_waits = Memo::new(move |_| waiting.get() > 0);
    view! {
        <header class="companion-header">
            {move || view! { <Title title=title.get()/> }}
            {move || any_waits.get().then(|| view! {
                <button type="button" class="waiting-count" on:click=move |_| to_waiting.run(())>
                    {move || waiting.get()} " waiting on you"
                </button>
            })}
        </header>
    }
}

/// What stands under the title line while the connection to the daemon is lost.
#[component]
fn ConnectionNote() -> impl IntoView {
    let connected = expect_context::<Connected>().0;
    let newer_build = session::newer_build();
    move || {
        (!connected.get()).then(|| {
            let says = if newer_build.with(Option::is_some) { CONNECTION_LOST } else { OUT_OF_REACH };
            view! { <p class="connection-note" role="status">{says}</p> }
        })
    }
}

/// The view's title, its first word in the app's mark where that is the app's name, as the app's
/// header shows it.
#[component]
fn Title(title: String) -> impl IntoView {
    match title.strip_prefix("fwd ") {
        Some(rest) => view! {
            <h1>
                <span class="brand"><span class="mark">"fwd"</span></span>
                <span>{rest.to_string()}</span>
            </h1>
        }
        .into_any(),
        None => view! { <h1>{title}</h1> }.into_any(),
    }
}

/// The kinds of `document`'s sections, in its order.
fn sections_of(document: &Document) -> Vec<ListKind> {
    document.sections.iter().map(|s| s.section).collect()
}

/// The question that waits on the person first, which the page opens ready to answer at its first
/// draw: the first of what waits on them.
fn first_waiting(document: &Document) -> Option<EntityId> {
    document.section(ListKind::WaitsOnYou)?.records.first().map(|r| r.id)
}

/// How many questions of `document` wait on the person.
fn how_many_wait(document: &Document) -> usize {
    document.section(ListKind::WaitsOnYou).map_or(0, |waiting| waiting.of)
}

/// Keeps the ages the page shows current, reading the clock again once a minute, for as long as the
/// page: how long ago something happened is no record's to say.
fn keep_ages() {
    let minute = ArcTrigger::new();
    provide_context(Minute(minute.clone()));
    if let Ok(every) = set_interval_with_handle(move || minute.notify(), Duration::from_secs(60)) {
        on_cleanup(move || every.clear());
    }
}

/// Puts `title` on the browser's tab.
fn set_tab_title(title: &str) {
    if let Some(document) = web_sys::window().and_then(|w| w.document()) {
        document.set_title(title);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fwd_core::session_view::{List, Prominence, Row, RowKind, WAITING_THRESHOLD};

    fn id(n: u8) -> EntityId {
        EntityId::from_bytes([n; 32])
    }

    fn list(section: ListKind, rows: &[u8]) -> List {
        List {
            section,
            prominence: Prominence::Secondary,
            title: String::new(),
            lines: Vec::new(),
            shown: rows.len(),
            of: rows.len(),
            over: false,
            threshold: WAITING_THRESHOLD,
            blockers: None,
            more: (),
            agents: Vec::new(),
            records: rows
                .iter()
                .map(|n| Row {
                    id: id(*n),
                    kind: RowKind::Ask,
                    title: String::new(),
                    title_is_cut: false,
                    priority: None,
                    about: None,
                    agent: None,
                    hold_reason: None,
                    tags: Vec::new(),
                    age: None,
                    lines: Vec::new(),
                    attribution: None,
                    holders: None,
                    path: None,
                    actions: Vec::new(),
                })
                .collect(),
        }
    }

    fn document(sections: Vec<List>) -> Document {
        Document { title: TITLE.into(), page: None, companion: None, lines: Vec::new(), sections }
    }

    /// What stands around the page, the panel and the preview for the guard makes no box: one of its own
    /// height would end the page where its text ends, and one that contains what is fixed to the window
    /// would catch the panel.
    #[test]
    fn what_stands_around_the_page_for_the_guard_makes_no_box() {
        let styles = include_str!("app.css");
        let of_the_root: Vec<_> = styles.lines().filter(|line| line.contains(".companion-root")).collect();
        assert_eq!(of_the_root, [".companion-root { display: contents; }"]);
    }

    /// The question opened is the first of what waits on the person, whatever stands before that
    /// section or after it; with none waiting, nothing opens.
    #[test]
    fn the_question_opened_at_the_first_draw_is_the_first_that_waits_on_the_person() {
        let (intentions, others) = (list(ListKind::ActiveIntentions, &[1]), list(ListKind::WaitsOnOthers, &[4]));
        let waiting = list(ListKind::WaitsOnYou, &[2, 3]);
        assert_eq!(first_waiting(&document(vec![intentions.clone(), waiting, others.clone()])), Some(id(2)));
        assert_eq!(first_waiting(&document(vec![intentions, others])), None);
    }

    /// The header counts what waits on the person and nothing else the session holds: several, one,
    /// and none, where the document has no such section.
    #[test]
    fn the_header_counts_the_questions_that_wait_on_the_person_alone() {
        let (intentions, others) = (list(ListKind::ActiveIntentions, &[1]), list(ListKind::WaitsOnOthers, &[4, 5]));
        let waiting = |rows| document(vec![intentions.clone(), list(ListKind::WaitsOnYou, rows), others.clone()]);
        assert_eq!(how_many_wait(&waiting(&[2, 3, 6])), 3);
        assert_eq!(how_many_wait(&waiting(&[2])), 1);
        assert_eq!(how_many_wait(&document(vec![intentions.clone(), others.clone()])), 0);
    }
}
