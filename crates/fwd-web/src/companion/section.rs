//! One section of the companion view: its heading, what is said of it, and its records, each looked
//! up by its id ([`Record`]), under the name of the agent whose work they are where the document
//! divides the section by agent. The session's Active Intentions are one plain list, and its other
//! sections lists whose records stand apart, as the document's prominence says. A section the
//! document marks collapsed, the backlog and the tasks on hold, is its heading with the count of
//! what it holds until the person expands it ([`Toggle`]), and stays as they left it for as long as
//! the page shows it; the page remembers nothing of it beyond that.

use super::intention::Removals;
use super::mark::decorative_blocker_mark;
use super::markdown;
use super::record::Record;
use crate::{accordion, keys};
use ankurah::EntityId;
use fwd_core::session_view::{AgentWork, Document, List, ListKind, Prominence};
use leptos::prelude::*;

/// What stands in a section's list, one under the other. The agents' names stand in one list with
/// the records rather than each over a list of its own, so that a record stays drawn, open or
/// closed as the person left it, when another agent takes up work and the section is divided.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum ListItem {
    /// The name of the agent whose entry in the document has this id, over its records.
    Agent(EntityId),
    Record(EntityId),
}

/// What stands in the list of the section `list`: its records, with an intention the person removed
/// from it where its row stood (`removals`), and, where it is divided by agent, each agent's name
/// and then its records.
fn items_of(list: &List, removals: &Removals) -> Vec<ListItem> {
    let records = removals.in_place(list.section, list.records.iter().map(|r| r.id).collect());
    let work = |agent: &AgentWork| {
        let records = agent.records.iter().map(|r| ListItem::Record(r.id)).collect::<Vec<_>>();
        std::iter::once(ListItem::Agent(agent.id)).chain(records)
    };
    records.into_iter().map(ListItem::Record).chain(list.agents.iter().flat_map(work)).collect()
}

/// The id on the page of the section Waiting On You, by which [`show_waiting_on_you`] finds it.
const WAITING_ON_YOU: &str = "waiting-on-you";

/// Scrolls the page to its section Waiting On You. The page's route stands after the `#` of its
/// address, so a link to the section's id would leave the page.
pub fn show_waiting_on_you() {
    let section = web_sys::window().and_then(|w| w.document()).and_then(|d| d.get_element_by_id(WAITING_ON_YOU));
    if let Some(section) = section {
        section.scroll_into_view();
    }
}

/// The section `section` of the document `doc` shows, with `first`, the question opened ready to
/// answer at the page's first draw.
#[component]
pub fn Section(doc: Signal<Option<Document>>, section: ListKind, first: Signal<Option<EntityId>>) -> impl IntoView {
    // Its title, how it stands beside the others, and how many records it holds.
    let head = Memo::new(move |_| {
        doc.with(|d| d.as_ref().and_then(|d| d.section(section)).map(|s| (s.title.clone(), s.prominence, s.of)))
    });
    let title = Memo::new(move |_| head.with(|h| h.as_ref().map(|(title, ..)| title.clone()).unwrap_or_default()));
    let holds = Memo::new(move |_| head.with(|h| h.as_ref().map_or(0, |(.., of)| *of)));
    let blockers =
        Memo::new(move |_| doc.with(|d| d.as_ref().and_then(|d| d.section(section)).and_then(blockers_said)));
    let prominence = Memo::new(move |_| head.with(|h| h.as_ref().map(|(_, prominence, _)| *prominence)));
    // Collapsed until the person expands it, where the document says so. The section says both of
    // itself on the page, that it is collapsible and whether it is collapsed now: the stylesheet
    // sets the room above its heading by the first and never by the second, so that a click on
    // the heading leaves the heading under the pointer.
    let collapsible = Memo::new(move |_| prominence.get() == Some(Prominence::Collapsed));
    let expanded = RwSignal::new(false);
    let shown = Memo::new(move |_| !collapsible.get() || expanded.get());
    // What is said of it: the records that could not be read, or that it holds none.
    let lines = Memo::new(move |_| {
        doc.with(|d| d.as_ref().and_then(|d| d.section(section)).map(|s| s.lines.clone()).unwrap_or_default())
    });
    let removals = expect_context::<RwSignal<Removals>>();
    let items = Memo::new(move |_| {
        doc.with(|d| {
            let list = d.as_ref().and_then(|d| d.section(section));
            removals.with(|r| list.map(|list| items_of(list, r)).unwrap_or_default())
        })
    });
    let primary = move || prominence.get() == Some(Prominence::Primary);
    view! {
        <section id=(section == ListKind::WaitsOnYou).then_some(WAITING_ON_YOU) class="companion-section"
            class:primary=primary class:collapsible=collapsible class:collapsed=move || !shown.get()>
            <h2>
                {move || {
                    if collapsible.get() {
                        view! { <Toggle title=title holds=holds expanded=expanded/> }.into_any()
                    } else {
                        view! {
                            {move || title.get()}
                            {move || blockers.get().map(|said| view! { " " <span class="badge blocker-count">{decorative_blocker_mark()}{said}</span> })}
                        }
                        .into_any()
                    }
                }}
            </h2>
            {move || shown.get().then(|| view! {
                <Lines class="section-lines" lines=lines.into()/>
                <ul class="records">
                    <For each=move || items.get() key=|item| *item children=move |item| match item {
                        ListItem::Agent(id) => view! { <AgentHeading doc=doc section=section id=id/> }.into_any(),
                        ListItem::Record(id) => {
                            view! { <Record doc=doc section=section id=id opened=first.get_untracked() == Some(id)/> }.into_any()
                        }
                    }/>
                </ul>
            })}
        </section>
    }
}

/// What the heading of `list` says of the blockers among the questions it holds; nothing where it
/// holds none.
fn blockers_said(list: &List) -> Option<String> {
    match list.blockers? {
        0 => None,
        1 => Some("1 blocker".into()),
        several => Some(format!("{several} blockers")),
    }
}

/// The name of the agent `id` of the section `section`, over its records, with what it is, and its
/// project where the section's agents work in several, small and quiet.
#[component]
fn AgentHeading(doc: Signal<Option<Document>>, section: ListKind, id: EntityId) -> impl IntoView {
    let head = Memo::new(move |_| {
        doc.with(|d| {
            let agent = d.as_ref()?.section(section)?.agents.iter().find(|agent| agent.id == id)?;
            let tags = agent.tags.iter().map(|t| t.text.as_str()).collect::<Vec<_>>().join(" · ");
            Some((agent.title.clone(), tags))
        })
    });
    move || {
        head.get().map(|(name, tags)| {
            view! {
                <li class="agent-heading">
                    <h3>{name}</h3>
                    <span class="agent-tags">{tags}</span>
                </li>
            }
        })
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

/// `lines`, the document's words, each a Markdown block, under `class`, and nothing at all where
/// there are none.
#[component]
pub fn Lines(class: &'static str, lines: Signal<Vec<String>>) -> impl IntoView {
    let block = |line: &String| view! { <div class="md" inner_html=markdown::html(line)></div> };
    move || {
        lines.with(|lines| {
            (!lines.is_empty()).then(|| view! { <div class=class>{lines.iter().map(block).collect::<Vec<_>>()}</div> })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fwd_core::session_view::{Row, RowKind, WAITING_THRESHOLD};

    fn id(n: u8) -> EntityId {
        EntityId::from_bytes([n; 32])
    }

    fn rows(ids: &[u8]) -> Vec<Row> {
        let row = |n: &u8| Row {
            id: id(*n),
            kind: RowKind::Task,
            title: String::new(),
            title_is_cut: false,
            priority: None,
            about: None,
            agent: None,
            hold_reason: None,
            tags: Vec::new(),
            lines: Vec::new(),
            attribution: None,
            holders: None,
            path: None,
            actions: Vec::new(),
        };
        ids.iter().map(row).collect()
    }

    /// The section `section`, of `records`, or divided by `agents`, each by its id with its records.
    fn list(section: ListKind, records: &[u8], agents: &[(u8, &[u8])]) -> List {
        let work = |(agent, records): &(u8, &[u8])| AgentWork {
            id: id(*agent),
            title: String::new(),
            tags: Vec::new(),
            records: rows(records),
        };
        let agents: Vec<AgentWork> = agents.iter().map(work).collect();
        let records = rows(records);
        let of = records.len() + agents.iter().map(|agent| agent.records.len()).sum::<usize>();
        List {
            section,
            prominence: Prominence::Secondary,
            title: String::new(),
            lines: Vec::new(),
            shown: of,
            of,
            over: false,
            threshold: WAITING_THRESHOLD,
            blockers: None,
            more: (),
            records,
            agents,
        }
    }

    fn record(n: u8) -> ListItem {
        ListItem::Record(id(n))
    }

    /// Where a section is divided by agent, its list holds each agent's name and then that agent's
    /// records, in the document's order; the list of a section that is not holds its records alone.
    #[test]
    fn a_section_divided_by_agent_lists_each_agents_name_and_then_its_records() {
        let divided = list(ListKind::ActiveTasks, &[], &[(20, &[1, 2]), (21, &[3])]);
        assert_eq!(
            items_of(&divided, &Removals::default()),
            [ListItem::Agent(id(20)), record(1), record(2), ListItem::Agent(id(21)), record(3)]
        );
        let whole = list(ListKind::ActiveTasks, &[1, 2, 3], &[]);
        assert_eq!(items_of(&whole, &Removals::default()), [record(1), record(2), record(3)]);
    }

    /// An intention the person removed from the session keeps its place in its section's list once
    /// the document lists it no more, and stands in no other section's.
    #[test]
    fn an_intention_the_person_removed_keeps_its_place_in_its_sections_list() {
        let mut removals = Removals::default();
        let place = removals.place_of(ListKind::ActiveIntentions, vec![id(1), id(2), id(3)], id(2));
        assert!(removals.start(id(2), place, "Readers keep their place".into(), None));
        let intentions = list(ListKind::ActiveIntentions, &[1, 3], &[]);
        assert_eq!(items_of(&intentions, &removals), [record(1), record(2), record(3)]);
        let backlog = list(ListKind::Backlog, &[4], &[]);
        assert_eq!(items_of(&backlog, &removals), [record(4)]);
    }

    /// The heading of Waiting On You counts its blockers and says nothing where it holds none; no
    /// other section speaks of blockers.
    #[test]
    fn a_heading_counts_the_blockers_its_section_holds_and_says_nothing_of_none() {
        let waiting = |blockers| List { blockers, ..list(ListKind::WaitsOnYou, &[1, 2, 3], &[]) };
        let said = [None, Some(0), Some(1), Some(2)].map(|blockers| blockers_said(&waiting(blockers)));
        assert_eq!(said, [None, None, Some("1 blocker".into()), Some("2 blockers".into())]);
    }
}
