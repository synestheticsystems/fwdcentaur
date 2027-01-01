//! One section of the companion view: its heading, what is said of it, and its records, each looked
//! up by its id ([`Record`]), under the name of the agent whose work they are where the document
//! divides the section by agent. The session's Active Intentions are one plain list, and its other
//! sections lists whose records stand apart, as the document's prominence says. A section the
//! document marks collapsed, the backlog and the tasks on hold, is its heading with the count of
//! what it holds until the person expands it ([`CollapsibleHeading`]), and stays as they left it for
//! as long as the page shows it; the page remembers nothing of it beyond that. Where the two together
//! hold more than a session should, a heading shows it ([`OverMark`]).

use super::intention::Removals;
use super::mark::decorative_blocker_mark;
use super::markdown;
use super::record::Record;
use super::this_page::ThisPage;
use crate::{accordion, keys};
use ankurah::EntityId;
use fwd_core::ops::and_list;
use fwd_core::session_view::{AgentWork, Document, List, ListKind, Prominence};
use leptos::prelude::*;
use std::collections::BTreeSet;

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

/// The collapsible sections the person has expanded, for every section to know which of them says
/// what they say together ([`lines_above_rows`]).
#[derive(Clone, Debug, Default)]
pub struct Expanded(BTreeSet<ListKind>);

impl Expanded {
    fn has(&self, section: ListKind) -> bool {
        self.0.contains(&section)
    }

    fn set(&mut self, section: ListKind, expanded: bool) {
        if expanded {
            self.0.insert(section);
        } else {
            self.0.remove(&section);
        }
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
    let expanded = expect_context::<RwSignal<Expanded>>();
    on_cleanup(move || expanded.update(|e| e.set(section, false)));
    let shown = Memo::new(move |_| !collapsible.get() || expanded.with(|e| e.has(section)));
    let over_mark = Memo::new(move |_| doc.with(|d| d.as_ref().and_then(|d| over_mark_of(d, section))));
    // What is said of it: how its rows stand, the records that could not be read, that it holds
    // none, or what the session's agents must do of more than it should hold.
    let lines = Memo::new(move |_| {
        doc.with(|d| d.as_ref().map(|d| expanded.with(|e| lines_above_rows(d, section, e))).unwrap_or_default())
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
                        view! {
                            <CollapsibleHeading section=section title=title holds=holds over_mark=over_mark
                                expanded=expanded/>
                        }
                        .into_any()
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

/// What the section `section` of `document` says above its rows, while `expanded` are expanded: its
/// lines, but for those that a section counted with it, expanded above it, says already. What the
/// agents must do of the backlog and the tasks on hold is so said once while both are expanded.
fn lines_above_rows(document: &Document, section: ListKind, expanded: &Expanded) -> Vec<String> {
    let Some(list) = document.section(section) else { return Vec::new() };
    let above = document.counted_with(section).take_while(|above| above.section != section);
    let said: Vec<&String> = above.filter(|above| expanded.has(above.section)).flat_map(|above| &above.lines).collect();
    list.lines.iter().filter(|line| !said.contains(line)).cloned().collect()
}

/// How the heading of a collapsed section shows that it is over the threshold, since the line that
/// says so is out of sight until the person expands it.
#[derive(Clone, Debug, PartialEq, Eq)]
enum OverMark {
    /// Two sections are over together, and the first of them gives how many tasks they hold between
    /// them, which neither count beside their titles does: that many, across those of these titles.
    AcrossBoth { tasks: usize, titles: Vec<String> },
    /// The section is over by itself, and its own count, past `threshold`, stands out.
    OwnCount { threshold: usize },
}

impl OverMark {
    /// What it tells someone who cannot see it, as the description of the heading's toggle.
    fn description(&self) -> String {
        match self {
            OverMark::AcrossBoth { tasks, titles } => format!("{tasks} tasks across {}", and_list(titles)),
            OverMark::OwnCount { threshold } => format!("More than the {threshold} tasks a session should hold"),
        }
    }
}

/// The mark of the collapsed section `section` of `document`; none where it is not over, nor on a
/// section after the first of those counted with it.
fn over_mark_of(document: &Document, section: ListKind) -> Option<OverMark> {
    let threshold = document.section(section).filter(|list| list.over)?.threshold;
    let counted: Vec<&List> = document.counted_with(section).collect();
    match counted[..] {
        [_] => Some(OverMark::OwnCount { threshold }),
        [first, ..] if first.section == section => Some(OverMark::AcrossBoth {
            tasks: counted.iter().map(|list| list.of).sum(),
            titles: counted.iter().map(|list| list.title.clone()).collect(),
        }),
        _ => None,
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

/// The id on the page of what describes a heading's [`OverMark`]. The collapsed sections are counted
/// together, so one of their headings at the most has one.
const OVER_DESCRIPTION: &str = "over-threshold";

/// The heading of a section that is collapsed until the person expands it: its title and how many
/// records it holds, which a click expands or collapses, and so do the keys the Inbox's headings
/// take (`accordion::on_heading`); and its `over_mark`, the figure of two sections at its right,
/// apart from what is clicked, or its own count standing out. Whoever cannot see the mark is told it
/// once, with the control they expand the section by.
#[component]
fn CollapsibleHeading(
    section: ListKind,
    title: Memo<String>,
    holds: Memo<usize>,
    over_mark: Memo<Option<OverMark>>,
    expanded: RwSignal<Expanded>,
) -> impl IntoView {
    let is_expanded = move || expanded.with(|e| e.has(section));
    let on_key = move |ev: web_sys::KeyboardEvent| {
        if ev.default_prevented() || !keys::is_plain(&ev) {
            return;
        }
        if let Some(now) = accordion::on_heading(&ev.key(), untrack(is_expanded)) {
            ev.prevent_default();
            expanded.update(|e| e.set(section, now));
        }
    };
    let across_both = move || match over_mark.get() {
        Some(OverMark::AcrossBoth { tasks, .. }) => Some(tasks),
        Some(OverMark::OwnCount { .. }) | None => None,
    };
    let own_count = move || matches!(over_mark.get(), Some(OverMark::OwnCount { .. }));
    view! {
        <span class="section-toggle" role="button" tabindex="0" aria-expanded=move || is_expanded().to_string()
            aria-describedby=move || over_mark.with(Option::is_some).then_some(OVER_DESCRIPTION)
            on:click=move |_| expanded.update(|e| e.set(section, !e.has(section))) on:keydown=on_key>
            <span class="chevron" aria-hidden="true"></span>
            <span>{move || title.get()}</span>
            <span class="pill" class:over=own_count>{move || holds.get()}</span>
        </span>
        {move || over_mark.get().map(|mark| view! { <span id=OVER_DESCRIPTION hidden>{mark.description()}</span> })}
        {move || across_both().map(|tasks| {
            view! { <span class="across-both" aria-hidden="true">{format!("{tasks} across both")}</span> }
        })}
    }
}

/// `lines`, the document's words, each a Markdown block, under `class`, and nothing at all where
/// there are none.
#[component]
pub fn Lines(class: &'static str, lines: Signal<Vec<String>>) -> impl IntoView {
    let page = expect_context::<ThisPage>();
    move || {
        lines.with(|lines| {
            let block = |line: &String| view! { <div class="md" inner_html=markdown::html(line, &page)></div> };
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
            age: None,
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

    fn document(sections: Vec<List>) -> Document {
        Document { title: String::new(), page: None, companion: None, lines: Vec::new(), sections }
    }

    /// The section `section`, titled `title`, holding `of` records and over the threshold.
    fn over(section: ListKind, title: &str, of: usize) -> List {
        List { title: title.into(), of, shown: of, over: true, ..list(section, &[], &[]) }
    }

    /// Four tasks in the backlog and eight on hold, over the threshold together.
    fn both_over() -> Document {
        document(vec![over(ListKind::Backlog, "Backlog", 4), over(ListKind::OnHold, "On Hold", 8)])
    }

    /// Where the backlog and the tasks on hold are over, the first of their two headings gives what
    /// they hold between them and the other nothing.
    #[test]
    fn the_first_heading_of_the_backlog_and_on_hold_gives_what_both_hold_where_they_are_over() {
        let titles = vec!["Backlog".to_string(), "On Hold".to_string()];
        let across_both = OverMark::AcrossBoth { tasks: 12, titles };
        assert_eq!(over_mark_of(&both_over(), ListKind::Backlog), Some(across_both));
        assert_eq!(over_mark_of(&both_over(), ListKind::OnHold), None);
    }

    /// Where only one of the two stands and is over, whichever it is, its own count stands out and no
    /// second one is given, whatever other sections stand beside it.
    #[test]
    fn the_backlog_or_on_hold_standing_alone_has_its_own_count_stand_out_where_it_is_over() {
        for section in [ListKind::Backlog, ListKind::OnHold] {
            let one = document(vec![over(ListKind::WaitsOnYou, "Waiting On You", 9), over(section, "", 8)]);
            assert_eq!(
                over_mark_of(&one, section),
                Some(OverMark::OwnCount { threshold: WAITING_THRESHOLD }),
                "{section:?}"
            );
        }
    }

    /// The headings of sections that are not over show no more than the count of each.
    #[test]
    fn a_heading_adds_nothing_where_its_section_is_not_over() {
        let fits = document(vec![list(ListKind::Backlog, &[1, 2], &[]), list(ListKind::OnHold, &[3], &[])]);
        for section in [ListKind::Backlog, ListKind::OnHold] {
            assert_eq!(over_mark_of(&fits, section), None, "{section:?}");
        }
    }

    /// The heading of the section `section` of `document`, collapsed, as it is drawn.
    fn heading(document: &Document, section: ListKind) -> String {
        let owner = Owner::new();
        owner.with(|| {
            let list = document.section(section).expect("the section").clone();
            let mark = over_mark_of(document, section);
            let (title, holds) = (Memo::new(move |_| list.title.clone()), Memo::new(move |_| list.of));
            let (over_mark, expanded) = (Memo::new(move |_| mark.clone()), RwSignal::new(Expanded::default()));
            view! { <CollapsibleHeading section title holds over_mark expanded/> }.to_html()
        })
    }

    /// Whoever cannot see a heading's mark is told it with the control that expands the section, and
    /// once: the figure beside the first of two is not read out besides what describes it, and a
    /// count that stands out by its look alone says why. A heading with no mark describes nothing.
    #[test]
    fn a_heading_that_shows_its_section_is_over_says_so_once_to_whoever_cannot_see_it() {
        let described = format!(r#"aria-describedby="{OVER_DESCRIPTION}""#);
        let says = |words: &str| format!(r#"<span id="{OVER_DESCRIPTION}" hidden>{words}</span>"#);

        let first = heading(&both_over(), ListKind::Backlog);
        assert!(first.contains(&described) && first.contains(&says("12 tasks across Backlog and On Hold")), "{first}");
        assert!(first.contains(r#"<span aria-hidden="true" class="across-both">12 across both</span>"#), "{first}");

        let alone = heading(&document(vec![over(ListKind::OnHold, "On Hold", 9)]), ListKind::OnHold);
        let more = format!("More than the {WAITING_THRESHOLD} tasks a session should hold");
        assert!(alone.contains(&described) && alone.contains(&says(&more)), "{alone}");
        assert!(alone.contains(r#"class="pill over""#) && !alone.contains("across both"), "{alone}");

        let second = heading(&both_over(), ListKind::OnHold);
        assert!(!second.contains("aria-describedby") && !second.contains(OVER_DESCRIPTION), "{second}");
        assert!(!second.contains("across both") && !second.contains("over"), "{second}");
    }

    /// While the backlog and the tasks on hold are both expanded, what they both say stands above
    /// the rows of the first alone; with one of them collapsed the other says it. What only one of
    /// them says it says in either case.
    #[test]
    fn what_the_backlog_and_on_hold_both_say_stands_once_while_both_are_expanded() {
        let says = |section, lines: &[&str]| List {
            lines: lines.iter().map(|line| line.to_string()).collect(),
            ..over(section, "", 4)
        };
        let both = document(vec![
            says(ListKind::Backlog, &["Review both."]),
            says(ListKind::OnHold, &["Of these alone.", "Review both."]),
        ]);
        let shown = |section, expanded: &[ListKind]| {
            lines_above_rows(&both, section, &Expanded(expanded.iter().copied().collect()))
        };
        let (backlog, on_hold) = (ListKind::Backlog, ListKind::OnHold);
        assert_eq!(shown(backlog, &[backlog, on_hold]), ["Review both."]);
        assert_eq!(shown(on_hold, &[backlog, on_hold]), ["Of these alone."]);
        assert_eq!(shown(backlog, &[backlog]), ["Review both."]);
        assert_eq!(shown(on_hold, &[on_hold]), ["Of these alone.", "Review both."]);
    }
}
