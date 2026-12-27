//! One section of the companion view, the session's own or a principal's: its heading, what is said
//! of it, and its records, each looked up by its id ([`Record`]). The session's Active Intentions
//! are one plain list, and its other sections lists whose records stand apart, as the document's
//! prominence says. A section the document marks collapsed, the backlog and the tasks on hold, is
//! its heading with the count of what it holds until the person expands it ([`Toggle`]), and
//! stays as they left it for as long as the page shows it; the page remembers nothing of it
//! beyond that.

use super::intention::Removals;
use super::markdown;
use super::record::Record;
use crate::{accordion, keys};
use ankurah::EntityId;
use fwd_core::session_view::{Document, List, ListKind, Prominence, Row};
use leptos::prelude::*;

/// Where a section stands in the document: among the session's own, or in the group of the
/// principal whose id it holds, by its kind, of which each holds one at most.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SectionAt {
    group: Option<EntityId>,
    pub kind: ListKind,
}

impl SectionAt {
    /// One of the session's own sections.
    pub fn root(kind: ListKind) -> SectionAt {
        SectionAt { group: None, kind }
    }

    /// A section of the principal `group`'s.
    pub fn of(group: EntityId, kind: ListKind) -> SectionAt {
        SectionAt { group: Some(group), kind }
    }

    /// The section in `document`, where it stands now.
    pub fn find(self, document: &Document) -> Option<&List> {
        let sections = match self.group {
            None => &document.sections,
            Some(id) => &document.principals.iter().find(|g| g.id == id)?.sections,
        };
        sections.iter().find(|s| s.section == self.kind)
    }

    /// The record `id` of the section in `document`.
    pub fn row(self, document: &Document, id: EntityId) -> Option<&Row> {
        self.find(document)?.records.iter().find(|r| r.id == id)
    }
}

/// The section `at` of the document `doc` shows, with `first`, the question opened ready to answer
/// at the page's first draw.
#[component]
pub fn Section(doc: Signal<Option<Document>>, at: SectionAt, first: Signal<Option<EntityId>>) -> impl IntoView {
    // Its title, how it stands beside the others, and how many records it holds.
    let head = Memo::new(move |_| {
        doc.with(|d| d.as_ref().and_then(|d| at.find(d)).map(|s| (s.title.clone(), s.prominence, s.of)))
    });
    let title = Memo::new(move |_| head.with(|h| h.as_ref().map(|(title, ..)| title.clone()).unwrap_or_default()));
    let holds = Memo::new(move |_| head.with(|h| h.as_ref().map_or(0, |(.., of)| *of)));
    let blockers = Memo::new(move |_| doc.with(|d| d.as_ref().and_then(|d| at.find(d)).and_then(blockers_said)));
    let prominence = Memo::new(move |_| head.with(|h| h.as_ref().map(|(_, prominence, _)| *prominence)));
    // Collapsed until the person expands it, where the document says so. The section says both of
    // itself on the page, that it is collapsible and whether it is collapsed now: the stylesheet
    // sets the room above its heading by the first and never by the second, so that a click on
    // the heading leaves the heading under the pointer.
    let collapsible = Memo::new(move |_| prominence.get() == Some(Prominence::Collapsed));
    let expanded = RwSignal::new(false);
    let shown = Memo::new(move |_| !collapsible.get() || expanded.get());
    // What is said of it, and where the page lists all it holds, where the document cut it short.
    let said = Memo::new(move |_| {
        doc.with(|d| {
            let d = d.as_ref()?;
            let section = at.find(d)?;
            let more = section.more.as_ref().zip(d.page.as_ref()).map(|(more, page)| format!("{page}{more}"));
            Some((section.lines.clone(), more))
        })
    });
    let removals = expect_context::<RwSignal<Removals>>();
    // Its records, and an intention the person removed from it where its row stood.
    let ids = Memo::new(move |_| {
        let listed = doc.with(|d| {
            d.as_ref()
                .and_then(|d| at.find(d))
                .map(|s| s.records.iter().map(|r| r.id).collect::<Vec<_>>())
                .unwrap_or_default()
        });
        removals.with(|r| r.in_place(at, listed))
    });
    let primary = move || prominence.get() == Some(Prominence::Primary);
    let said_of_it = move || {
        said.get().filter(|(lines, _)| !lines.is_empty()).map(|(lines, more)| match more {
            // A section cut short says so in its own words, which lead to the page's list.
            Some(more) => view! {
                <a class="section-lines" href=more target="_blank" rel="noopener noreferrer">{blocks(&lines)}</a>
            }
            .into_any(),
            None => view! { <div class="section-lines">{blocks(&lines)}</div> }.into_any(),
        })
    };
    view! {
        <section class="companion-section" class:primary=primary class:collapsible=collapsible
            class:collapsed=move || !shown.get()>
            <h2>
                {move || {
                    if collapsible.get() {
                        view! { <Toggle title=title holds=holds expanded=expanded/> }.into_any()
                    } else {
                        view! {
                            {move || title.get()}
                            {move || blockers.get().map(|said| view! { " " <span class="badge">{said}</span> })}
                        }
                        .into_any()
                    }
                }}
            </h2>
            {move || shown.get().then(|| view! {
                {said_of_it}
                <ul class="records">
                    <For each=move || ids.get() key=|id| *id children=move |id| {
                        view! { <Record doc=doc at=at id=id opened=first.get_untracked() == Some(id)/> }
                    }/>
                </ul>
            })}
        </section>
    }
}

/// What the heading of `list` says of the blockers among the questions it holds, shown or not, in
/// the lozenge a blocker's own row has; nothing where it holds none.
fn blockers_said(list: &List) -> Option<String> {
    match list.blockers? {
        0 => None,
        1 => Some("1 blocker".into()),
        several => Some(format!("{several} blockers")),
    }
}

/// The heading of a section that is collapsed until the person expands it: its title and how many
/// records it holds, which a click expands or collapses, and so do the keys the Inbox's headings
/// take (`accordion::on_heading`).
#[component]
fn Toggle(title: Memo<String>, holds: Memo<usize>, expanded: RwSignal<bool>) -> impl IntoView {
    let on_key = move |ev: web_sys::KeyboardEvent| {
        if ev.default_prevented() || !keys::is_plain(&ev) {
            return;
        }
        if let Some(now) = accordion::on_heading(&ev.key(), expanded.get_untracked()) {
            ev.prevent_default();
            expanded.set(now);
        }
    };
    view! {
        <span class="section-toggle" role="button" tabindex="0" aria-expanded=move || expanded.get().to_string()
            on:click=move |_| expanded.update(|expanded| *expanded = !*expanded) on:keydown=on_key>
            <span class="chevron" aria-hidden="true"></span>
            <span>{move || title.get()}</span>
            <span class="pill">{move || holds.get()}</span>
        </span>
    }
}

/// `lines`, the document's words, under `class`, and nothing at all where there are none.
#[component]
pub fn Lines(class: &'static str, lines: Signal<Vec<String>>) -> impl IntoView {
    move || lines.with(|lines| (!lines.is_empty()).then(|| view! { <div class=class>{blocks(lines)}</div> }))
}

/// Each of `lines`, a Markdown block, as the page draws it.
pub fn blocks(lines: &[String]) -> Vec<impl IntoView> {
    lines.iter().map(|line| view! { <div class="md" inner_html=markdown::html(line)></div> }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The heading of Waiting On You counts its blockers, those the document left out for room
    /// among them, and says nothing where it holds none; no other section speaks of blockers.
    #[test]
    fn a_heading_counts_the_blockers_its_section_holds_and_says_nothing_of_none() {
        let list = |blockers| List {
            section: ListKind::WaitsOnYou,
            prominence: Prominence::Secondary,
            title: "Waiting On You".into(),
            lines: Vec::new(),
            shown: 0,
            of: 3,
            blockers,
            more: None,
            records: Vec::new(),
        };
        let said = [None, Some(0), Some(1), Some(2)].map(|blockers| blockers_said(&list(blockers)));
        assert_eq!(said, [None, None, Some("1 blocker".into()), Some("2 blockers".into())]);
    }
}
