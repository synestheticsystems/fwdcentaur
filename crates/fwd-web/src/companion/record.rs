//! One record of the companion view: a small quiet mark for the kind of thing it is, its title,
//! which opens it, under the title the lozenge of the task it is about, where it is about one, and
//! its tags, smaller, the first of them, where the document says whose row it is, the agent's name
//! in a small muted lozenge. The title takes the row's whole width, and the tags stand at the right
//! of the last line the title and its lozenge take where they fit there, and else on the next line,
//! by one rule for every row (the stylesheet's, at `.record-head`). A question that waits on the
//! person has the mark of how soon it wants its answer (`mark.rs`) in the place of its kind's and,
//! opened, the word for it first among its tags. A closed task on hold says under its title the
//! first words of the reason of its hold, as the document gives them (`Row::hold_reason`); opened,
//! its lines give the reason whole, and its line does not say it.
//! Opened, a record shows its lines, the attribution of an intention or a memory at the right,
//! smaller and quieter (Daniel, D227: "the Name and the date of any citations should be to the
//! right side, smaller, subtler. Attribution is secondary to the context, not primary"), then the
//! agents a memory is attached to, all by name, where its line cuts one's or only counts several
//! ([`attached_to`]), then what the person can do with it: with an intention, what `intention.rs`
//! offers; with a question, its Answer where the document offers one (`answer.rs`); with a memory,
//! nothing yet; and a link to its page in the app, in a new tab, where it has one. A title cut from
//! the text the first line holds gives way to that line when the record opens, so that nothing is
//! said twice (Daniel: "we need to be extremely efficient with layout, ergonomics, and
//! non-repetition"), and no tag says again what the heading above it says ([`shown_tags`]). Every
//! record opens, so that its short id, which copies its whole id, shows in the opened record and
//! never in the list, which stays titles alone, for the person to name the record to an agent or to
//! the CLI.

use super::answer::Answer;
use super::follow::ReadCount;
use super::intention::{Intention, RemovalReceipt, Removals};
use super::mark::row_mark;
use super::markdown;
use super::Minute;
use crate::fmt::{self, CopyId};
use ankurah::EntityId;
use fwd_core::model::TaskStatus;
use fwd_core::session_view::{
    status_words, About, Act, Byline, Document, Freshness, Input, ListKind, Row, RowAgent, RowKind, Tag, Tone, TOUCHED,
};
use leptos::prelude::*;
use wasm_bindgen::JsCast;

/// What a link to a record's page says: the word the app's lozenge preview has for that link. An
/// arrow after it says the page opens in a new tab.
const OPEN: &str = "open";

/// The record `id` of the section `section` of the document `doc` shows, open from the start when
/// `opened`: an intention with what the person can do with it (`intention.rs`), a question, a
/// task or a memory with its Answer or the link to its page, where it has one, or, where the person
/// removed an intention from this session, the removal, in the row's place
/// (`intention/removals.rs`).
#[component]
pub fn Record(doc: Signal<Option<Document>>, section: ListKind, id: EntityId, opened: bool) -> impl IntoView {
    let removals = expect_context::<RwSignal<Removals>>();
    let count = expect_context::<Signal<ReadCount>>();
    let row = Memo::new(move |_| doc.with(|d| row_in(d.as_ref()?, section, id).cloned()));
    let kind = Memo::new(move |_| row.with(|r| r.as_ref().map(|r| r.kind)));
    // The read that gave the document the row is looked up in.
    let read = Memo::new(move |_| count.with(|c| c.shown));
    let removed = Memo::new(move |_| removals.with(|r| r.stands_for(id, kind.with(Option::is_some), read.get())));
    // A removal the daemon has learns whether a read since lists its row.
    let made = Memo::new(move |_| removals.with(|r| r.made(id)));
    Effect::new(move |_| {
        let lists = kind.with(Option::is_some);
        if made.get() {
            removals.maybe_update(|r| r.saw(id, lists, read.get()));
        }
    });
    move || match (removed.get(), kind.get()) {
        (true, _) => view! { <RemovalReceipt intention=id/> }.into_any(),
        (false, Some(RowKind::Intention)) => {
            view! { <Intention doc=doc section=section id=id row=row opened=opened/> }.into_any()
        }
        (false, Some(RowKind::Ask | RowKind::Task | RowKind::Memory)) => {
            view! { <QuestionTaskOrMemory doc=doc section=section id=id row=row opened=opened/> }.into_any()
        }
        // Gone from the document, and no removal keeps its place.
        (false, None) => ().into_any(),
    }
}

/// The row of the record `id` in the section `section` of `document`, under whichever agent it
/// stands there.
fn row_in(document: &Document, section: ListKind, id: EntityId) -> Option<&Row> {
    document.section(section)?.rows().find(|r| r.id == id)
}

/// The record `id`, a question, a task or a memory, as `row` says it: opened, its words, then whom
/// a memory is attached to, where its line says so ([`attached_to`]), a question's Answer where the
/// document offers one, and, on the line of the Answer's button where it has one, its short id and
/// the link to its page.
#[component]
fn QuestionTaskOrMemory(
    doc: Signal<Option<Document>>,
    section: ListKind,
    id: EntityId,
    row: Memo<Option<Row>>,
    opened: bool,
) -> impl IntoView {
    let page = Memo::new(move |_| doc.with(|d| d.as_ref().and_then(|d| d.page.clone())));
    let title = Memo::new(move |_| row.with(|r| r.as_ref().map(|r| r.title.clone()).unwrap_or_default()));
    let link = Memo::new(move |_| {
        let path = row.with(|r| r.as_ref().and_then(|r| r.path.clone()))?;
        page.get().map(|page| format!("{page}{path}"))
    });
    let agents = Memo::new(move |_| row.with(|r| r.as_ref().and_then(attached_to)));
    let answer = Memo::new(move |_| {
        row.with(|r| r.as_ref().and_then(answer_of).map(|(label, input)| (label.clone(), input.clone())))
    });
    view! {
        <li class="record">
            <details open=opened>
                <Head doc=doc row=row section=section hidden=false/>
                <div class="record-body">
                    <Words row=row/>
                    {move || agents.get().map(|agents| view! { <p class="attached-to">{agents}</p> })}
                    {move || match answer.get() {
                        // The Answer's own footer holds the question's short id and the link to its
                        // page.
                        Some((label, input)) => view! {
                            <Answer question=id title=title.into() label=label input=input writing=opened link=link.into()/>
                        }
                        .into_any(),
                        None => view! {
                            <div class="record-footer"><CopyId id=id/><PageLink link=link.into()/></div>
                        }
                        .into_any(),
                    }}
                </div>
            </details>
        </li>
    }
}

/// A record's line, which opens and closes it: its caret, its mark ([`row_mark`]), its title, the
/// lozenge of the task it is about, and its tags, in the section `section`, as `row` says them, the
/// task's lozenge leading into the page `doc` names; out of sight while something takes its place,
/// as `hidden` says. The first words of the reason of a task's hold, where the row carries them
/// (`Row::hold_reason`), stand after the tags, which float, so that the tags keep to the title's
/// last line; the stylesheet hides them once the record is opened.
#[component]
pub(super) fn Head(
    doc: Signal<Option<Document>>,
    row: Memo<Option<Row>>,
    section: ListKind,
    #[prop(into)] hidden: Signal<bool>,
) -> impl IntoView {
    let kind = Memo::new(move |_| row.with(|r| r.as_ref().map(|r| r.kind)));
    let about = Memo::new(move |_| {
        let about = row.with(|r| r.as_ref().and_then(|r| r.about.clone()))?;
        Some((about, doc.with(|d| d.as_ref().and_then(|d| d.page.clone()))))
    });
    let priority = Memo::new(move |_| row.with(|r| r.as_ref().and_then(|r| r.priority)));
    let title = Memo::new(move |_| row.with(|r| r.as_ref().map(|r| r.title.clone()).unwrap_or_default()));
    let tags =
        Memo::new(move |_| row.with(|r| r.as_ref().map(|r| shown_tags(section, r, instant_ms)).unwrap_or_default()));
    let reason = Memo::new(move |_| row.with(|r| r.as_ref().and_then(|r| r.hold_reason.clone())));
    let cut = Memo::new(move |_| row.with(|r| r.as_ref().is_some_and(|r| r.title_is_cut)));
    // The first line takes the title's place once the record opens, where it holds the title's text.
    let full = Memo::new(move |_| {
        row.with(|r| r.as_ref().filter(|r| r.title_is_cut).and_then(|r| r.lines.first()).map(|l| markdown::html(l)))
    });
    view! {
        <summary class="record-head" hidden=move || hidden.get() on:click=keep_selection>
            <span class="chevron" aria-hidden="true"></span>
            {move || kind.get().map(|kind| row_mark(kind, priority.get()))}
            <span class="record-title">
                <span class="closed-title" class:cut=cut>{title}</span>
                {move || full.get().map(|html| view! { <span class="open-title md" inner_html=html></span> })}
                {move || about.get().map(|(about, page)| about_lozenge(&about, page.as_deref()))}
            </span>
            <Tags tags=tags.into()/>
            {move || reason.get().map(|reason| view! { <span class="hold-reason">{reason}</span> })}
        </summary>
    }
}

/// The task a row is about, as that task's lozenge: its whole title, which the stylesheet cuts
/// where the row's room ends, and whole on hover, in the look and leading where [`about_look`]
/// says, in a new tab, as the view's other links do.
fn about_lozenge(about: &About, page: Option<&str>) -> impl IntoView {
    let (tone, href) = about_look(about, page);
    view! {
        <a class=format!("loz alone {tone}") href=href target="_blank" rel="noopener noreferrer" title=about.title.clone()>
            <span class="loz-name">{about.title.clone()}</span>
        </a>
    }
}

/// How the lozenge of the task a row is about looks, by the name the page's styles give a
/// lozenge's tone, and where it leads: a task that has ended is struck through, as a finished task
/// is wherever the page draws its lozenge, and one fwd could not find, which the document names
/// no page for, is quiet. It leads to the task's page, after the page's address `page`, and
/// nowhere for a task with no page and while the document names no address, the daemon out of
/// reach.
fn about_look(about: &About, page: Option<&str>) -> (&'static str, Option<String>) {
    let tone = match (&about.path, about.tone) {
        (None, _) => "quiet",
        (Some(_), Some(Tone::Ended)) => "done",
        (Some(_), _) => "link",
    };
    (tone, about.path.as_ref().zip(page).map(|(path, page)| format!("{page}{path}")))
}

/// A record's words, as `row` says them: its lines, less one its title gave way to, and the
/// attribution of an intention or a memory, which the stylesheet sets at the right of their last line.
#[component]
pub(super) fn Words(row: Memo<Option<Row>>) -> impl IntoView {
    let lines = Memo::new(move |_| {
        row.with(|r| {
            r.as_ref()
                .map(|r| {
                    r.lines.iter().skip(usize::from(r.title_is_cut)).map(|l| markdown::html(l)).collect::<Vec<_>>()
                })
                .unwrap_or_default()
        })
    });
    let byline = Memo::new(move |_| row.with(|r| r.as_ref().and_then(|r| r.attribution.clone())));
    view! {
        <div class="record-words" class:attributed=move || byline.with(Option::is_some)>
            <div class="record-lines">
                {move || lines.get().into_iter().map(|html| view! { <div class="md" inner_html=html></div> }).collect::<Vec<_>>()}
            </div>
            {move || byline.get().map(|byline| view! { <Attribution byline=byline/> })}
        </div>
    }
}

/// A row's tags, smaller, where the stylesheet puts them (this module's head), as [`shown_tags`]
/// gives them; out of the way while the row is closed where that would draw none of them.
#[component]
fn Tags(tags: Signal<Vec<Shown>>) -> impl IntoView {
    view! {
        <span class="row-tags" class:priority-alone=move || tags.with(|tags| priority_alone(tags))>
            {move || {
                let tags = tags.get();
                (0..tags.len()).map(|n| view_of_tag(&tags[n], joined_to_the_next(&tags[n..]))).collect::<Vec<_>>()
            }}
        </span>
    }
}

/// `tag` among a row's tags, with what joins it to the next where it is `joined`: the word for a
/// priority, for the eye alone, since a screen reader has it from the row's mark; the agent's name,
/// or how many agents a memory is attached to, in a small muted lozenge, and on hover how the row is
/// theirs, in the document's words; or a tag's words and, for one that dates something, how long
/// ago, by this page's clock, the time itself on hover.
fn view_of_tag(tag: &Shown, joined: bool) -> impl IntoView {
    // A line the tags are broken over ends with the dot and never begins with it.
    const JOIN: &str = "\u{a0}· ";
    let join = joined.then_some(JOIN);
    match tag {
        Shown::Priority(word) => {
            view! { <span class="priority-word" aria-hidden="true">{*word}{join}</span> }.into_any()
        }
        Shown::Agent(agent) => {
            view! { <span class="row-agent" title=agent.whose.clone()>{agent.name.clone()}</span> }.into_any()
        }
        Shown::Tag { text, at } => {
            let dated = (text.is_some() && at.is_some()).then_some(JOIN);
            view! { {text.clone()}{dated}{at.map(|ms| view! { <Age ms=ms/> })}{join} }.into_any()
        }
    }
}

/// Whether the first of `tags` is joined to the one after it by a dot, as two tags are; the agent's
/// lozenge has an edge of its own.
fn joined_to_the_next(tags: &[Shown]) -> bool {
    matches!(tags, [Shown::Priority(_) | Shown::Tag { .. }, Shown::Tag { .. }, ..])
}

/// Whether `tags` hold the word for a priority and nothing else, so that a closed row, which does
/// not draw that word, has no tag to draw.
fn priority_alone(tags: &[Shown]) -> bool {
    matches!(tags, [Shown::Priority(_)])
}

/// How long ago `ms` was, with the time itself on hover, in the colour of how fresh that makes
/// its row, the step the view's one rule gives (`Freshness::since`); both kept current by the
/// page's minute.
#[component]
fn Age(ms: i64) -> impl IntoView {
    let Minute(minute) = expect_context::<Minute>();
    let freshness = {
        let minute = minute.clone();
        move || {
            minute.track();
            Freshness::since(ms).to_string()
        }
    };
    view! {
        <time class=freshness title=fmt::clock(ms)>
            {move || {
                minute.track();
                fmt::ago(ms)
            }}
        </time>
    }
}

/// Whose words an intention holds and when they were last written down, or who wrote a memory down and
/// when, smaller.
#[component]
fn Attribution(byline: Byline) -> impl IntoView {
    view! {
        <p class="attribution">
            <span>{byline.by}</span>
            <span class="attribution-at">{byline.at}</span>
        </p>
    }
}

/// Whom the memory `row` is attached to, by every one's name, as the opened row says it, where its
/// line has the lozenge that cuts a long name and only counts several; nothing for any other record.
fn attached_to(row: &Row) -> Option<String> {
    let agent = row.agent.as_ref().filter(|_| row.kind == RowKind::Memory)?;
    let mut words = agent.whose.chars();
    let first = words.next()?;
    Some(first.to_uppercase().chain(words).collect())
}

/// The document's Answer on `row`, a question it offers to answer: the label of its action, and the
/// words it asks for.
pub(super) fn answer_of(row: &Row) -> Option<(&String, &Input)> {
    let answer = row.actions.iter().find(|a| a.act == Act::Answer)?;
    Some((&answer.label, answer.input.as_ref()?))
}

/// The link to a record's page, in a new tab, so that the view stays beside the chat.
#[component]
pub(super) fn PageLink(link: Signal<Option<String>>) -> impl IntoView {
    move || {
        link.get().map(|href| {
            view! {
                <a class="page-link" href=href target="_blank" rel="noopener noreferrer">
                    {OPEN}
                    <span aria-hidden="true">" ↗"</span>
                </a>
            }
        })
    }
}

/// A selection made in a record's title, to copy its words, neither opens nor closes the record.
fn keep_selection(ev: web_sys::MouseEvent) {
    if ev.detail() == 0 {
        // Enter or Space, which open and close it.
        return;
    }
    let Some(selection) = web_sys::window().and_then(|w| w.get_selection().ok().flatten()) else { return };
    let Some(summary) = ev.current_target().and_then(|t| t.dyn_into::<web_sys::Node>().ok()) else { return };
    if !selection.is_collapsed()
        && selection.contains_node_with_allow_partial_containment(&summary, true).unwrap_or(false)
    {
        ev.prevent_default();
    }
}

/// The instant a tag dates, in milliseconds since the epoch, as the document writes it in UTC
/// (`2026-11-13T21:52:49Z`); none for one the browser cannot read.
fn instant_ms(at: &str) -> Option<i64> {
    let ms = js_sys::Date::parse(at);
    ms.is_finite().then_some(ms as i64)
}

/// One of what a row shows among its tags.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Shown {
    /// The word for how soon a question that waits on the person wants its answer. The stylesheet
    /// draws it in an opened row alone: a closed one has its mark.
    Priority(&'static str),
    /// Whose row it is: the agent, or how many a memory is attached to.
    Agent(RowAgent),
    /// A tag of the document's: its words, unless the heading says them, and the instant it dates,
    /// in milliseconds since the epoch, unless the browser cannot read it.
    Tag { text: Option<String>, at: Option<i64> },
}

/// What `row` shows among its tags in the section `section`, in order. First the word for its
/// priority, where the document says one. Then, where the document says whose row it is, its agent
/// or, of a memory, how many: beside what the list is read by, never before it (D309, "On the
/// Current Session page Waiting On You and Working On are top-level sections: questions are listed
/// by priority with a muted lozenge for who asks, and only Working On may be divided by agent").
/// Then the document's tags, less what the section's heading says already and what an age says by
/// itself: under Waiting On You, that a question waits on the person, whose time stays where it
/// gives one, as it does until the question's text is edited; under Active Tasks and under Backlog,
/// a task's usual state there, in progress and open; and of the tag that says when a row was last
/// touched, its words. `instant` reads the time a tag gives; a tag left with neither words nor a
/// time it could read is not shown, so that no tag before it is joined to nothing.
fn shown_tags(section: ListKind, row: &Row, instant: impl Fn(&str) -> Option<i64>) -> Vec<Shown> {
    let usual = match (section, row.kind) {
        (ListKind::ActiveTasks, RowKind::Task) => Some(status_words(TaskStatus::InProgress)),
        (ListKind::Backlog, RowKind::Task) => Some(status_words(TaskStatus::Open)),
        _ => None,
    };
    // The word beside the row's mark: who reads the page by touch, with nothing to hover, learns from it
    // what the mark means.
    let priority = row.priority.map(|priority| Shown::Priority(fmt::question_priority_label(priority)));
    let tags = row
        .tags
        .iter()
        .filter(|tag| usual.as_ref() != Some(&tag.text) || tag.at.is_some())
        .map(|tag: &Tag| {
            let waits_on_you = section == ListKind::WaitsOnYou && tag.tone == Some(Tone::Attention);
            let age_alone = waits_on_you || (tag.at.is_some() && tag.text == TOUCHED);
            Shown::Tag { text: (!age_alone).then(|| tag.text.clone()), at: tag.at.as_deref().and_then(&instant) }
        })
        .filter(|shown| *shown != Shown::Tag { text: None, at: None });
    priority.into_iter().chain(row.agent.clone().map(Shown::Agent)).chain(tags).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use fwd_core::model::MessagePriority;
    use fwd_core::session_view::{Action, AgentWork, List, Prominence, WAITING_THRESHOLD};

    fn tag(text: &str, tone: Option<Tone>, at: Option<&str>) -> Tag {
        Tag { text: text.into(), tone, at: at.map(str::to_string) }
    }

    fn row(kind: RowKind, tags: Vec<Tag>) -> Row {
        Row {
            id: EntityId::from_bytes([1; 32]),
            kind,
            title: "A title".into(),
            title_is_cut: false,
            priority: None,
            about: None,
            agent: None,
            hold_reason: None,
            tags,
            lines: Vec::new(),
            attribution: None,
            holders: None,
            path: None,
            actions: Vec::new(),
        }
    }

    fn shown(text: Option<&str>, at: Option<&str>) -> Shown {
        Shown::Tag { text: text.map(str::to_string), at: at.and_then(instant) }
    }

    const AT: &str = "2026-11-13T21:52:49Z";

    /// Reads [`AT`] and no other time, in the browser's place.
    fn instant(at: &str) -> Option<i64> {
        (at == AT).then_some(1_794_606_769_000)
    }

    /// The tags `row` shows in the section `section`, their times read by [`instant`].
    fn tags_shown_in(section: ListKind, row: &Row) -> Vec<Shown> {
        super::shown_tags(section, row, instant)
    }

    /// An opened memory names every agent that its line only counts; one whose line names no agent, and
    /// a question, whose line's name says who asks it, say nothing of the kind.
    #[test]
    fn an_opened_memory_names_the_agents_it_is_attached_to() {
        let of_agents = |kind| {
            let whose = "attached to impl-sam and impl-tide".into();
            Row { agent: Some(RowAgent { name: "2 agents".into(), whose }), ..row(kind, Vec::new()) }
        };
        let said = attached_to(&of_agents(RowKind::Memory));
        assert_eq!(said.as_deref(), Some("Attached to impl-sam and impl-tide"));
        assert_eq!(attached_to(&row(RowKind::Memory, Vec::new())), None);
        assert_eq!(attached_to(&of_agents(RowKind::Ask)), None);
    }

    /// A question waiting on the person keeps its time and loses "asked", which its heading says,
    /// and one edited since it was asked, whose "asked" gives no time, shows the age of its last
    /// touch alone; a task in progress under Active Tasks says nothing of its state, nor an open
    /// one under Backlog, and one in another state says it; a row's last touch shows as its age
    /// alone; every other tag stands as it is, a project's name that happens to be the word of a
    /// last touch among them.
    #[test]
    fn no_tag_says_again_what_its_heading_says_and_a_last_touch_is_its_age_alone() {
        let asked = row(RowKind::Ask, vec![tag("asked", Some(Tone::Attention), Some(AT)), tag("in beta", None, None)]);
        assert_eq!(tags_shown_in(ListKind::WaitsOnYou, &asked), [shown(None, Some(AT)), shown(Some("in beta"), None)]);
        let touched = || tag(TOUCHED, None, Some(AT));
        let edited = row(RowKind::Ask, vec![tag("asked", Some(Tone::Attention), None), touched()]);
        assert_eq!(tags_shown_in(ListKind::WaitsOnYou, &edited), [shown(None, Some(AT))]);
        let edited = row(RowKind::Ask, vec![tag("to impl-sam", None, None), touched()]);
        assert_eq!(
            tags_shown_in(ListKind::WaitsOnOthers, &edited),
            [shown(Some("to impl-sam"), None), shown(None, Some(AT))]
        );
        let task = |state| row(RowKind::Task, vec![tag(state, None, None), tag("in beta", None, None), touched()]);
        let (elsewhere, age) = (shown(Some("in beta"), None), shown(None, Some(AT)));
        assert_eq!(tags_shown_in(ListKind::ActiveTasks, &task("in progress")), [elsewhere.clone(), age.clone()]);
        assert_eq!(
            tags_shown_in(ListKind::ActiveTasks, &task("in review")),
            [shown(Some("in review"), None), elsewhere.clone(), age.clone()]
        );
        assert_eq!(tags_shown_in(ListKind::Backlog, &task("open")), [elsewhere.clone(), age.clone()]);
        assert_eq!(
            tags_shown_in(ListKind::Backlog, &task("proposed")),
            [shown(Some("proposed"), None), elsewhere.clone(), age.clone()]
        );
        let intention = row(RowKind::Intention, vec![tag("fulfilled", Some(Tone::Ended), None), touched()]);
        assert_eq!(
            tags_shown_in(ListKind::ActiveIntentions, &intention),
            [shown(Some("fulfilled"), None), age.clone()]
        );
        // A project that happens to be named by the word is a project's name: it dates nothing.
        let of_touched = row(RowKind::Intention, vec![tag(TOUCHED, None, None), touched()]);
        assert_eq!(tags_shown_in(ListKind::ActiveIntentions, &of_touched), [shown(Some(TOUCHED), None), age.clone()]);
        let memory = row(RowKind::Memory, vec![tag("in beta", None, None), touched()]);
        assert_eq!(tags_shown_in(ListKind::Memories, &memory), [elsewhere, age]);
        let from = row(RowKind::Ask, vec![tag("from lead-sam", None, Some(AT))]);
        assert_eq!(tags_shown_in(ListKind::ActiveTasks, &from), [shown(Some("from lead-sam"), Some(AT))]);
        let to = row(RowKind::Ask, vec![tag("to no one in particular", None, Some(AT))]);
        assert_eq!(tags_shown_in(ListKind::WaitsOnOthers, &to), [shown(Some("to no one in particular"), Some(AT))]);
    }

    /// A record is found in its section by its id whether the section is one list or is divided by
    /// agent, whichever agent's it is and wherever it stands among that agent's, so that its row
    /// stays drawn when the section becomes the other; and in no other section.
    #[test]
    fn a_record_is_found_in_its_section_whichever_agents_it_is_divided_by() {
        let task = |n: u8| Row { id: EntityId::from_bytes([n; 32]), ..row(RowKind::Task, Vec::new()) };
        let listing = |records: Vec<Row>, agents: Vec<AgentWork>| Document {
            title: String::new(),
            page: None,
            companion: None,
            lines: Vec::new(),
            sections: vec![List {
                section: ListKind::ActiveTasks,
                prominence: Prominence::Secondary,
                title: String::new(),
                lines: Vec::new(),
                shown: 4,
                of: 4,
                over: false,
                threshold: WAITING_THRESHOLD,
                blockers: None,
                more: (),
                records,
                agents,
            }],
        };
        let work = |agent: u8, tasks: [u8; 2]| AgentWork {
            id: EntityId::from_bytes([agent; 32]),
            title: String::new(),
            tags: Vec::new(),
            records: tasks.map(task).into(),
        };
        let whole = listing([1, 2, 3, 4].map(task).into(), Vec::new());
        let divided = listing(Vec::new(), vec![work(20, [1, 2]), work(21, [3, 4])]);
        for document in [whole, divided] {
            for n in [1, 2, 3, 4] {
                let id = EntityId::from_bytes([n; 32]);
                assert_eq!(row_in(&document, ListKind::ActiveTasks, id), Some(&task(n)), "task {n}");
                assert_eq!(row_in(&document, ListKind::Backlog, id), None);
            }
        }
    }

    /// The lozenge of the task a row is about looks as what the task is, whether or not the page has
    /// an address to lead to: a task under way leads to its page, a finished one is struck through,
    /// and one fwd could not find is quiet and leads nowhere.
    #[test]
    fn the_lozenge_of_the_task_a_row_is_about_looks_as_the_task_is_and_leads_to_its_page() {
        let about = |tone, path: Option<&str>| About { title: "Retry".into(), tone, path: path.map(str::to_string) };
        let (page, path) = ("http://127.0.0.1:7878/", "?p=1#/tasks/2");
        let leads = Some(format!("{page}{path}"));
        assert_eq!(about_look(&about(None, Some(path)), Some(page)), ("link", leads.clone()));
        assert_eq!(about_look(&about(Some(Tone::Ended), Some(path)), Some(page)), ("done", leads));
        assert_eq!(about_look(&about(None, None), Some(page)), ("quiet", None));
        // The daemon out of reach, the document names no address: the look stays, the link goes.
        assert_eq!(about_look(&about(Some(Tone::Ended), Some(path)), None), ("done", None));
        assert_eq!(about_look(&about(None, Some(path)), None), ("link", None));
    }

    /// The word for a question's priority stands once in its row, first of all, before the asker's
    /// lozenge and every tag, joined to a tag that stands directly after it as the tags are to each
    /// other; and the stylesheet draws it in an opened row alone.
    #[test]
    fn a_prioritys_word_is_first_among_the_tags_of_an_opened_row_and_a_closed_one_has_none() {
        let asked = tag("asked", Some(Tone::Attention), Some(AT));
        let mut waits = Row { priority: Some(MessagePriority::Next), ..row(RowKind::Ask, vec![asked]) };
        let alone = tags_shown_in(ListKind::WaitsOnYou, &waits);
        assert_eq!(alone, [Shown::Priority("Soon"), shown(None, Some(AT))]);
        assert!(joined_to_the_next(&alone));
        let agent = RowAgent { name: "impl-sam".into(), whose: "asked by impl-sam".into() };
        waits.agent = Some(agent.clone());
        let beside_the_asker = tags_shown_in(ListKind::WaitsOnYou, &waits);
        assert_eq!(beside_the_asker, [Shown::Priority("Soon"), Shown::Agent(agent), shown(None, Some(AT))]);
        assert!(!joined_to_the_next(&beside_the_asker) && !joined_to_the_next(&beside_the_asker[1..]));
        let styles = include_str!("../app.css");
        assert!(styles.contains("\n.priority-word { display: none;"));
        assert!(styles.contains("\ndetails[open] > summary .priority-word { display: inline; }"));
    }

    /// Two tags that stand side by side are joined by a dot, and the last tag is joined to nothing.
    #[test]
    fn a_dot_joins_a_tag_to_the_tag_after_it() {
        let tags = [shown(Some("in lead-mira's words"), None), shown(None, Some(AT))];
        assert!(joined_to_the_next(&tags) && !joined_to_the_next(&tags[1..]));
    }

    /// A time the browser cannot read, such as one after the year 9999, is not shown: a tag keeps
    /// its words without it, and one that shows its age alone goes, so that nothing is joined to it.
    #[test]
    fn a_tag_whose_time_cannot_be_read_shows_its_words_or_is_not_shown() {
        let unreadable = Some("10000-01-01T00:00:00Z");
        let to = row(RowKind::Ask, vec![tag("to impl-sam", None, unreadable)]);
        assert_eq!(tags_shown_in(ListKind::WaitsOnOthers, &to), [shown(Some("to impl-sam"), None)]);
        let asked = tag("asked", Some(Tone::Attention), unreadable);
        let waits = Row { priority: Some(MessagePriority::Next), ..row(RowKind::Ask, vec![asked]) };
        assert_eq!(tags_shown_in(ListKind::WaitsOnYou, &waits), [Shown::Priority("Soon")]);
    }

    /// Tags that hold a priority's word alone take no room in a closed row, which does not draw the
    /// word; beside any other tag, or the asker, they do.
    #[test]
    fn a_priority_alone_among_the_tags_takes_no_room_in_a_closed_row() {
        let agent = Shown::Agent(RowAgent { name: "impl-sam".into(), whose: "asked by impl-sam".into() });
        assert!(priority_alone(&[Shown::Priority("Soon")]));
        assert!(!priority_alone(&[Shown::Priority("Soon"), agent]));
        assert!(!priority_alone(&[Shown::Priority("Soon"), shown(None, Some(AT))]));
        assert!(!priority_alone(&[shown(None, Some(AT))]));
        let styles = include_str!("../app.css");
        assert!(styles.contains("\ndetails:not([open]) > summary > .row-tags.priority-alone { display: none; }"));
    }

    /// A row's Answer is the document's action to answer it, whatever else on it asks for words:
    /// an intention's Respond asks for them too, and is no Answer.
    #[test]
    fn only_the_documents_answer_is_a_rows_answer() {
        let asking = |act, label: &str| Action {
            label: label.into(),
            args: Vec::new(),
            input: Some(Input { prompt: String::new(), multiline: true, default: None }),
            act,
            by: EntityId::from_bytes([2; 32]),
        };
        let mut question = row(RowKind::Ask, Vec::new());
        question.actions = vec![asking(Act::Answer, "Answer")];
        assert_eq!(answer_of(&question).map(|(label, _)| label.as_str()), Some("Answer"));
        let mut intention = row(RowKind::Intention, Vec::new());
        intention.actions = vec![asking(Act::Respond, "Respond")];
        assert_eq!(answer_of(&intention), None);
    }
}
