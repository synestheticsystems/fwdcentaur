//! One record of the companion view: a small quiet mark for the kind of thing it is, its title,
//! which opens it, under the title the lozenge of the task it is about, where it is about one, and
//! its tags, smaller, at the right of the title's last line, or of the lozenge's; opened, its
//! lines, an intention's attribution at the right, smaller and quieter (Daniel, D227: "the Name and
//! the date of any citations should be to the right side, smaller, subtler. Attribution is
//! secondary to the context, not primary"), then what the person can do with it: with an intention,
//! what `intention.rs` offers; with a question, its Answer where the document offers one
//! (`answer.rs`); and a link to its page in the app, in a new tab, where it has one. A title cut
//! from the text the first line holds gives way to that line when the record opens, so that nothing
//! is said twice (Daniel: "we need to be extremely efficient with layout, ergonomics, and
//! non-repetition"), and no tag says again what the heading above it says ([`shown_tags`]). A task
//! on hold reads in one direction: under its title, the first words of the reason of its hold, and
//! its tags at the right of the reason's last line ([`hold_reason`]); opened, its lines give the
//! reason whole, and its line does not say it. Every record opens, so that its short id, which
//! copies its whole id, shows in the opened record and never in the list, which stays titles alone,
//! for the person to name the record to an agent or to the CLI.

use super::answer::Answer;
use super::follow::ReadCount;
use super::intention::{Intention, RemovalReceipt, Removals};
use super::markdown;
use super::section::SectionAt;
use super::Minute;
use crate::fmt::{self, CopyId};
use crate::lozenges;
use ankurah::EntityId;
use fwd_core::rules::ShownStatus;
use fwd_core::session_view::{
    status_words, About, Act, Byline, Document, Freshness, Input, ListKind, Row, RowKind, Tag, Tone, TOUCHED,
};
use leptos::prelude::*;
use wasm_bindgen::JsCast;

/// What a link to a record's page says: the word the app's lozenge preview has for that link. An
/// arrow after it says the page opens in a new tab.
const OPEN: &str = "open";

/// The record `id` of the section `at` of the document `doc` shows, open from the start when
/// `opened`: an intention with what the person can do with it (`intention.rs`), a question or a
/// task with its Answer or the link to its page, or, where the person removed an intention from
/// this session, the removal, in the row's place (`intention/removals.rs`).
#[component]
pub fn Record(doc: Signal<Option<Document>>, at: SectionAt, id: EntityId, opened: bool) -> impl IntoView {
    let removals = expect_context::<RwSignal<Removals>>();
    let count = expect_context::<Signal<ReadCount>>();
    let row = Memo::new(move |_| doc.with(|d| d.as_ref().and_then(|d| at.row(d, id)).cloned()));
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
            view! { <Intention doc=doc at=at id=id row=row opened=opened/> }.into_any()
        }
        (false, Some(RowKind::Ask | RowKind::Task)) => {
            view! { <QuestionOrTask doc=doc at=at id=id row=row opened=opened/> }.into_any()
        }
        // Gone from the document, and no removal keeps its place.
        (false, None) => ().into_any(),
    }
}

/// The record `id`, a question or a task, as `row` says it: opened, its words, then a question's
/// Answer where the document offers one, its short id, and the link to its page where it has one.
#[component]
fn QuestionOrTask(
    doc: Signal<Option<Document>>,
    at: SectionAt,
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
    let answer = Memo::new(move |_| {
        row.with(|r| r.as_ref().and_then(answer_of).map(|(label, input)| (label.clone(), input.clone())))
    });
    view! {
        <li class="record">
            <details open=opened>
                <Head doc=doc row=row at=at hidden=false/>
                <div class="record-body">
                    <Words row=row/>
                    {move || match answer.get() {
                        // The Answer's own footer holds the link to the question's page.
                        Some((label, input)) => view! {
                            <Answer question=id title=title.into() label=label input=input writing=opened link=link.into()/>
                            <div class="record-footer"><CopyId id=id/></div>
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

/// A record's line, which opens and closes it: its caret, the mark of its kind, its title, the
/// lozenge of the task it is about, and its tags, in the section `at`, as `row` says them, the
/// lozenge leading into the page `doc` names; out of sight while something takes its place, as
/// `hidden` says. Under On Hold the reason of a task's hold is an element of its own, after the
/// title, which the stylesheet puts under the title, with the tags at its right, and hides once the
/// record is opened.
#[component]
pub(super) fn Head(
    doc: Signal<Option<Document>>,
    row: Memo<Option<Row>>,
    at: SectionAt,
    #[prop(into)] hidden: Signal<bool>,
) -> impl IntoView {
    let kind = Memo::new(move |_| row.with(|r| r.as_ref().map(|r| r.kind)));
    let about = Memo::new(move |_| {
        let about = row.with(|r| r.as_ref().and_then(|r| r.about.clone()))?;
        Some((about, doc.with(|d| d.as_ref().and_then(|d| d.page.clone()))))
    });
    let title = Memo::new(move |_| row.with(|r| r.as_ref().map(|r| r.title.clone()).unwrap_or_default()));
    let tags = Memo::new(move |_| row.with(|r| r.as_ref().map(|r| shown_tags(at.kind, r)).unwrap_or_default()));
    let reason = Memo::new(move |_| row.with(|r| r.as_ref().and_then(|r| hold_reason(at.kind, r)).map(str::to_string)));
    let cut = Memo::new(move |_| row.with(|r| r.as_ref().is_some_and(|r| r.title_is_cut)));
    // The first line takes the title's place once the record opens, where the title is cut from it.
    let full = Memo::new(move |_| {
        row.with(|r| r.as_ref().filter(|r| r.title_is_cut).and_then(|r| r.lines.first()).map(|l| markdown::html(l)))
    });
    view! {
        <summary class="record-head" class:with-reason=move || reason.with(Option::is_some)
            hidden=move || hidden.get() on:click=keep_selection>
            <span class="chevron" aria-hidden="true"></span>
            {move || kind.get().map(kind_mark)}
            <span class="record-title">
                <span class="closed-title" class:cut=cut>{title}</span>
                {move || full.get().map(|html| view! { <span class="open-title md" inner_html=html></span> })}
                {move || about.get().map(|(about, page)| about_lozenge(&about, page.as_deref()))}
            </span>
            {move || reason.get().map(|reason| view! { <span class="hold-reason">{reason}</span> })}
            <Tags tags=tags.into()/>
        </summary>
    }
}

/// The small quiet mark that says what kind of thing a row is, before its title, so that a list of
/// questions and tasks tells them apart without a word in front of each: the mark, with the word
/// it stands for on hover and for a screen reader.
pub(super) fn kind_mark(kind: RowKind) -> impl IntoView {
    let (class, word) = match kind {
        RowKind::Ask => ("kind-mark ask", "question"),
        RowKind::Task => ("kind-mark task", "task"),
        RowKind::Intention => ("kind-mark intention", "intention"),
    };
    view! { <span class=class role="img" aria-label=word title=word></span> }
}

/// The task a row is about, as that task's lozenge (`lozenges.rs`): its title, cut as a lozenge
/// cuts one and whole on hover, in the look and leading where [`about_look`] says, in a new tab,
/// as the view's other links do.
fn about_lozenge(about: &About, page: Option<&str>) -> impl IntoView {
    let (tone, href) = about_look(about, page);
    view! {
        <a class=format!("loz alone {tone}") href=href target="_blank" rel="noopener noreferrer" title=about.title.clone()>
            <span class="loz-name">{lozenges::task_words(&about.title)}</span>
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

/// A record's words, as `row` says them: its lines, less one its title gave way to, and an
/// intention's attribution at the right.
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

/// A row's tags, smaller, at the right of its title's last line, or of what stands under the title,
/// the lozenge of the task it is about or, under On Hold, the reason of its hold: each one's words
/// and, for one that dates something, how long ago, by this page's clock, the time itself on hover.
#[component]
fn Tags(tags: Signal<Vec<Shown>>) -> impl IntoView {
    view! {
        <span class="row-tags">
            {move || {
                tags.get()
                    .into_iter()
                    .enumerate()
                    .map(|(n, tag)| {
                        let at = tag.at.as_deref().map(instant_ms);
                        view! {
                            {(n > 0).then_some(" · ")}
                            {tag.text.clone()}
                            {(tag.text.is_some() && at.is_some()).then_some(" · ")}
                            {at.flatten().map(|ms| view! { <Age ms=ms/> })}
                        }
                    })
                    .collect::<Vec<_>>()
            }}
        </span>
    }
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

/// Whose words an intention holds and when they were last written down, at the right, smaller.
#[component]
fn Attribution(byline: Byline) -> impl IntoView {
    view! {
        <p class="attribution">
            <span>{byline.by}</span>
            <span class="attribution-at">{byline.at}</span>
        </p>
    }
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

/// What the page shows of a tag: its words, unless the heading says them, and when it dates.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Shown {
    text: Option<String>,
    at: Option<String>,
}

/// The first words of the reason a task is on hold for, where `row` stands in the section `kind`,
/// On Hold: there the document tags a task first, in the place of its status, with those words
/// (`fwd_core::session_view`), and the page shows them under the row's title, apart from its tags.
/// None for a row of any other section. A hold an earlier build stored with a blank reason has no
/// tag in its status's place, and none is read where the row's first tag dates it; the document
/// does not mark the reason's tag, so where such a hold's task is of another project than its
/// agent's, the tag that names that project is read as the reason.
fn hold_reason(kind: ListKind, row: &Row) -> Option<&str> {
    row.tags.first().filter(|tag| kind == ListKind::OnHold && tag.at.is_none()).map(|tag| tag.text.as_str())
}

/// The tags `row` shows in the section `kind`, less what the section's heading says already, what
/// an age says by itself and what stands elsewhere on its line: under Waiting On You, that a
/// question waits on the person, whose time stays where it gives one, as it does until the
/// question's text is edited; under Active Tasks and under Backlog, a task's usual state there, in
/// progress and open; of the tag that says when a row was last touched, its words; and under On
/// Hold, the reason of the hold ([`hold_reason`]).
fn shown_tags(kind: ListKind, row: &Row) -> Vec<Shown> {
    let usual = match (kind, row.kind) {
        (ListKind::ActiveTasks, RowKind::Task) => Some(status_words(ShownStatus::InProgress)),
        (ListKind::Backlog, RowKind::Task) => Some(status_words(ShownStatus::Open)),
        _ => None,
    };
    let apart = usize::from(hold_reason(kind, row).is_some());
    row.tags
        .iter()
        .skip(apart)
        .filter(|tag| usual.as_ref() != Some(&tag.text) || tag.at.is_some())
        .map(|tag: &Tag| {
            let waits_on_you = kind == ListKind::WaitsOnYou && tag.tone == Some(Tone::Attention);
            let age_alone = waits_on_you || (tag.at.is_some() && tag.text == TOUCHED);
            Shown { text: (!age_alone).then(|| tag.text.clone()), at: tag.at.clone() }
        })
        .filter(|shown| shown.text.is_some() || shown.at.is_some())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use fwd_core::session_view::Action;

    fn tag(text: &str, tone: Option<Tone>, at: Option<&str>) -> Tag {
        Tag { text: text.into(), tone, at: at.map(str::to_string) }
    }

    fn row(kind: RowKind, tags: Vec<Tag>) -> Row {
        Row {
            id: EntityId::from_bytes([1; 32]),
            kind,
            title: "A title".into(),
            title_is_cut: false,
            about: None,
            tags,
            lines: Vec::new(),
            attribution: None,
            path: None,
            actions: Vec::new(),
        }
    }

    fn shown(text: Option<&str>, at: Option<&str>) -> Shown {
        Shown { text: text.map(str::to_string), at: at.map(str::to_string) }
    }

    const AT: &str = "2026-11-13T21:52:49Z";

    /// A question waiting on the person keeps its time and loses "asked", which its heading says,
    /// and one edited since it was asked, whose "asked" gives no time, shows the age of its last
    /// touch alone; a task in progress under Active Tasks says nothing of its state, nor an open
    /// one under Backlog, and one in another state says it; a row's last touch shows as its age
    /// alone; every other tag stands as it is, a project's name that happens to be the word of a
    /// last touch among them.
    #[test]
    fn no_tag_says_again_what_its_heading_says_and_a_last_touch_is_its_age_alone() {
        let asked = row(RowKind::Ask, vec![tag("asked", Some(Tone::Attention), Some(AT)), tag("in beta", None, None)]);
        assert_eq!(shown_tags(ListKind::WaitsOnYou, &asked), [shown(None, Some(AT)), shown(Some("in beta"), None)]);
        let touched = || tag(TOUCHED, None, Some(AT));
        let edited = row(RowKind::Ask, vec![tag("asked", Some(Tone::Attention), None), touched()]);
        assert_eq!(shown_tags(ListKind::WaitsOnYou, &edited), [shown(None, Some(AT))]);
        let edited = row(RowKind::Ask, vec![tag("to impl-sam", None, None), touched()]);
        assert_eq!(
            shown_tags(ListKind::WaitsOnOthers, &edited),
            [shown(Some("to impl-sam"), None), shown(None, Some(AT))]
        );
        let task = |state| row(RowKind::Task, vec![tag(state, None, None), tag("in beta", None, None), touched()]);
        let (elsewhere, age) = (shown(Some("in beta"), None), shown(None, Some(AT)));
        assert_eq!(shown_tags(ListKind::ActiveTasks, &task("in progress")), [elsewhere.clone(), age.clone()]);
        assert_eq!(
            shown_tags(ListKind::ActiveTasks, &task("in review")),
            [shown(Some("in review"), None), elsewhere.clone(), age.clone()]
        );
        assert_eq!(shown_tags(ListKind::Backlog, &task("open")), [elsewhere.clone(), age.clone()]);
        assert_eq!(
            shown_tags(ListKind::Backlog, &task("proposed")),
            [shown(Some("proposed"), None), elsewhere.clone(), age.clone()]
        );
        let intention = row(RowKind::Intention, vec![tag("fulfilled", Some(Tone::Ended), None), touched()]);
        assert_eq!(shown_tags(ListKind::ActiveIntentions, &intention), [shown(Some("fulfilled"), None), age.clone()]);
        // A project that happens to be named by the word is a project's name: it dates nothing.
        let of_touched = row(RowKind::Intention, vec![tag(TOUCHED, None, None), touched()]);
        assert_eq!(shown_tags(ListKind::ActiveIntentions, &of_touched), [shown(Some(TOUCHED), None), age]);
        let from = row(RowKind::Ask, vec![tag("from lead-sam", None, Some(AT))]);
        assert_eq!(shown_tags(ListKind::ActiveTasks, &from), [shown(Some("from lead-sam"), Some(AT))]);
        let to = row(RowKind::Ask, vec![tag("to no one in particular", None, Some(AT))]);
        assert_eq!(shown_tags(ListKind::WaitsOnOthers, &to), [shown(Some("to no one in particular"), Some(AT))]);
    }

    /// Under On Hold the first of a task's tags is the first words of the reason of its hold, which
    /// stand under its title and so are none of the tags the row shows at their right, whatever
    /// they say; a hold an earlier build stored with a blank reason has none, and its row shows its
    /// tags as any row does. In any other section a task's first tag is its state, which stays
    /// among its tags: a proposed task under Backlog says so beside its age.
    #[test]
    fn the_reason_of_a_hold_stands_apart_from_its_rows_tags_and_under_on_hold_alone() {
        let touched = || tag(TOUCHED, None, Some(AT));
        let (elsewhere, age) = (shown(Some("in beta"), None), shown(None, Some(AT)));
        let held =
            row(RowKind::Task, vec![tag("waits for the merge", None, None), tag("in beta", None, None), touched()]);
        assert_eq!(hold_reason(ListKind::OnHold, &held), Some("waits for the merge"));
        assert_eq!(shown_tags(ListKind::OnHold, &held), [elsewhere, age.clone()]);
        // A reason that happens to be the word of a last touch is a reason: it dates nothing.
        let held_for = row(RowKind::Task, vec![tag(TOUCHED, None, None), touched()]);
        assert_eq!(hold_reason(ListKind::OnHold, &held_for), Some(TOUCHED));
        assert_eq!(shown_tags(ListKind::OnHold, &held_for), [age.clone()]);
        let blank = row(RowKind::Task, vec![touched()]);
        assert_eq!(hold_reason(ListKind::OnHold, &blank), None);
        assert_eq!(shown_tags(ListKind::OnHold, &blank), [age.clone()]);
        let proposed = row(RowKind::Task, vec![tag("proposed", None, None), touched()]);
        assert_eq!(hold_reason(ListKind::Backlog, &proposed), None);
        assert_eq!(shown_tags(ListKind::Backlog, &proposed), [shown(Some("proposed"), None), age]);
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
