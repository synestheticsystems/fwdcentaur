//! A decision as a row: its number (`D12`) and short id (a click copies the whole id), its title
//! linked to its card on the Decisions page, its status and area, the scope it governs as that
//! scope's lozenge or "project-wide" (docs/DECISIONS.md, D93), who ruled on it and when, the
//! lozenges of what it is joined to (what cites it, what it cites and where it was decided, what
//! supersedes it: `lozenges.rs`), and one line of the ruling, each reference in it named in words
//! ([`opening`]). On a card's own row that line opens onto the whole record, its references drawn as
//! lozenges, where why it closed is the note of the comment its closing move wrote
//! ([`why_it_closed`]), and beneath its line the row offers the moves its status allows ([`moves`]).
//! Beneath a decision hang its comments.

pub mod moves;

use crate::fmt::CopyId;
use crate::lozenges::{self, Target};
use crate::modes::LineParts;
use crate::referents::{Child, Listing, Mode, Models};
use crate::session::{self, graph};
use crate::thread::retold::Retold;
use crate::thread::{self, Actions, Editor, Link, Model, Query, RowAt, Sending, ThreadState};
use crate::{empty, fmt, modes, references, store};
use ankurah::EntityId;
use fwd_core::decision_log;
use fwd_core::messages;
use fwd_core::model::{DecisionStatus, DecisionView, MessagePriority};
use fwd_core::ops::{self, DecisionComment, MessageContext};
use leptos::prelude::*;

/// The links a decision follows to the messages beneath it: its comments.
pub const FOLLOWS: &[Link] = &[Link::DecisionComments];

/// The live query behind a decision's comments.
pub fn open(parent: EntityId, link: Link) -> Option<Query> {
    (link == Link::DecisionComments).then(|| thread::messages_about("decision", parent))
}

/// The messages beneath the decision `parent` through `link`: its comments, each one that answers
/// no other message (a reply belongs under what it answers).
pub fn listing(parent: EntityId, link: Link, query: Option<&Query>) -> Listing<EntityId, Model, Link> {
    match link {
        Link::DecisionComments => thread::from_messages(query, |(placement, (message, written, routing))| {
            let on_decision = routing.decision().ok().flatten().and_then(|r| r.id().ok()) == Some(parent);
            let answers_another = message.reply_to().ok().flatten().is_some();
            (on_decision && !answers_another).then(|| Child {
                id: placement.id(),
                models: Models::one(Model::Message),
                link,
                label: String::new(),
                created: messages::written_at(written).unwrap_or(0),
            })
        }),
        other => Listing::refused(format!("a decision does not follow {other:?}")),
    }
}

/// `D12` and the decision's title, to name it where it shows again.
pub fn name(id: EntityId) -> Option<String> {
    let (d, title) = store::decision(id)?;
    Some(store::named(format!("D{} {}", d.number().unwrap_or(0), title.title().unwrap_or_default()), &d))
}

/// The lozenge mode: `D12` and its title, a fallen ruling in the warning colour.
pub fn lozenge(id: EntityId) -> AnyView {
    lozenges::single(Target::Decision(id))
}

/// The list item mode: `D12`, its title (leading to its panel) and its status, as the Decisions
/// page's line begins.
pub fn list_item(id: EntityId) -> AnyView {
    (move || {
        let Some(LineParts { name, state }) = line_parts(id) else {
            let absent = format!("{}: {}", fmt::short(id), empty::absent(id, Some(Model::Decision)));
            return view! { <span class="list-item muted">{absent}</span> }.into_any();
        };
        view! { <span class="list-item decision-item">{name}" "{state}</span> }.into_any()
    })
    .into_any()
}

/// The parts of the list item: its number and its title; its status.
pub fn line_parts(id: EntityId) -> Option<LineParts> {
    let (d, title) = store::decision(id)?;
    let name = view! {
        <span class="decision-number">{format!("D{}", d.number().unwrap_or(0))}</span>
        " "
        <a href=move || lozenges::href(Target::Decision(id))>{store::named(title.title().unwrap_or_default(), &d)}</a>
    };
    let status = d.status().ok();
    let state = status.map(|s| view! { <span class=format!("pill decision-{s}")>{s.to_string()}</span> }.into_any());
    Some(LineParts { name: name.into_any(), state })
}

/// The embedded mode: the decision's row, its comments beneath it.
pub fn embedded(state: ThreadState, at: RowAt) -> AnyView {
    view! { <DecisionRow state=state at=at/> }.into_any()
}

/// So that the references in a closed decision's note read as the lozenges of what they name, not
/// as the ids or handles typed (task b6bAAF57, "Show a decision's closing note as its comment, with
/// names drawn, not the raw text"), what its record says under "Why it closed": the note the move
/// that closed a decision in `status` gave in its comment, found among `comments`, the decision's
/// comments (`ops::closing_note`), which keeps each reference as the move resolved it; else, for a
/// decision closed before its moves wrote comments, `closed_reason`, the note as it was typed.
/// None when neither says anything, as for a decision still open.
pub fn why_it_closed(
    status: Option<DecisionStatus>,
    closed_reason: Option<String>,
    comments: &[DecisionComment],
) -> Option<String> {
    let from_comment = status.and_then(|status| ops::closing_note(status, comments)).map(str::to_string);
    from_comment.or(closed_reason).filter(|note| !note.trim().is_empty())
}

/// The "Why it closed" section of the record of the decision `id`: [`why_it_closed`], its comments
/// being the page's messages on it, drawn as its other texts are (`references::labelled`); nothing
/// while there is nothing to say. A memo holds the note, so the section redraws when the note
/// changes, not whenever any message of the project does.
pub fn closing_section(id: EntityId) -> impl IntoView {
    let note = Memo::new(move |_| {
        let (d, _) = store::decision(id)?;
        why_it_closed(d.status().ok(), d.closed_reason().ok().flatten(), &comments_on(id))
    });
    move || note.get().and_then(|note| references::labelled("Why it closed", note))
}

/// The comments on the decision `id` among the page's messages, as the core reads them.
fn comments_on(id: EntityId) -> Vec<DecisionComment> {
    store::messages()
        .iter()
        .filter(|(_, (_, _, routing))| routing.decision().ok().flatten().and_then(|r| r.id().ok()) == Some(id))
        .filter_map(|m| DecisionComment::of(m).ok())
        .collect()
}

/// The row among the comments of the decision `id` that [`closing_section`] takes the reason from, and what
/// it says in its place where both are drawn ([`closing_row`]).
pub fn closing_row_of(id: EntityId) -> Memo<Option<Retold>> {
    Memo::new(move |_| {
        let (d, _) = store::decision(id)?;
        closing_row(d.status().ok()?, &comments_on(id))
    })
}

/// The comment of the move that closed a decision in `status`, among its `comments`
/// (`ops::closing_comment`), and the move in words: "superseded this decision". None where no move wrote a
/// comment that says why, whose reason "Why it closed" then does not take from a row ([`why_it_closed`]).
fn closing_row(status: DecisionStatus, comments: &[DecisionComment]) -> Option<Retold> {
    ops::closing_note(status, comments).filter(|note| !note.trim().is_empty())?;
    let (mv, comment) = ops::closing_comment(status, comments)?;
    Some(Retold { id: comment.id, says: format!("{} this decision", mv.participle()) })
}

/// Who ruled on a decision and when, or who proposed it: "decided by dnorman, 2026-09-24".
pub fn ruled(d: &DecisionView) -> String {
    let author = d.author().ok().and_then(|r| r.id().ok());
    let decider = d.decided_by().ok().flatten().and_then(|r| r.id().ok());
    let name = |p: Option<EntityId>| p.map(store::handle_of).unwrap_or_default();
    let day = d.decided().ok().flatten().or(d.created().ok()).map(decision_log::date).unwrap_or_default();
    match (d.status().ok(), decider) {
        (Some(DecisionStatus::Proposed), _) | (_, None) => format!("proposed by {}, {day}", name(author)),
        (Some(DecisionStatus::Rejected), _) => format!("rejected by {}, {day}", name(decider)),
        _ if author != decider => format!("decided by {}, {day}, recorded by {}", name(decider), name(author)),
        _ => format!("decided by {}, {day}", name(decider)),
    }
}

/// How a ruling begins, for one line of its row: `named` puts each reference in words
/// (`references::plain`) before the text is cut, so that no id is cut in half.
fn opening(ruling: &str, named: impl Fn(&str) -> String) -> String {
    fmt::truncate(&named(ruling), 160)
}

#[component]
pub fn DecisionRow(state: ThreadState, at: RowAt) -> impl IntoView {
    let id = at.id;
    let card = at.is_card_row();
    // Changes only when the decision arrives or goes; each field below redraws on its own.
    let decision = Memo::new(move |_| store::decision(id));
    let number = move || decision.get().and_then(|(d, _)| d.number().ok()).map(|n| format!("D{n}")).unwrap_or_default();
    let title = move || match decision.get() {
        Some((d, title)) => store::named(title.title().unwrap_or_default(), &d),
        None => empty::absent(id, Some(Model::Decision)),
    };
    let status = move || decision.get().and_then(|(d, _)| d.status().ok());
    let area = move || decision.get().and_then(|(d, _)| d.area().ok().flatten());
    let governs = move || match decision.get() {
        None => ().into_any(),
        Some((d, _)) => match ops::governs(&d).ok().flatten() {
            Some(scope) => modes::draw(Mode::Embedded, Mode::Lozenge, scope, &Models::one(Model::Scope)),
            None => view! { <span class="governs muted">"project-wide"</span> }.into_any(),
        },
    };
    let prose = move |field: fn(&DecisionView) -> String| decision.get().map(|(d, _)| field(&d)).unwrap_or_default();
    let ruling = move || prose(|d| ops::text(d.decision()).unwrap_or_default());
    let begins = move || opening(&ruling(), references::plain);
    let edit = state.edit(&at);
    let strip = at.strip();

    let full = move || {
        let parts = [
            ("Context", prose(|d| ops::text(d.context()).unwrap_or_default())),
            ("Ruling", ruling()),
            ("Consequences", prose(|d| ops::text(d.consequences()).unwrap_or_default())),
        ];
        parts.map(|(label, text)| references::labelled(label, text))
    };
    let line = view! {
        <div class="decision-ref">
            <span class="decision-number">{number}</span>
            " "
            <CopyId id=id/>
            " "
            <a href=move || lozenges::href(Target::Decision(id))>{title}</a>
            " "
            {move || status().map(|s| view! { <span class=format!("pill decision-{s}")>{s.to_string()}</span> })}
            {move || area().map(|a| view! { <span class="pill area">{a}</span> })}
            {governs}
            <span class="meta">{move || decision.get().map(|(d, _)| ruled(&d))}</span>
            " "
            {strip}
            {(!card).then(|| view! { <p class="content" title=move || references::plain(&ruling())>{begins}</p> })}
            // A card lists one line of the ruling too, and opens onto the whole record.
            {card.then(|| {
                view! {
                    <details class="decision-full">
                        <summary class="content">{begins}</summary>
                        {full}
                        {closing_section(id)}
                    </details>
                }
            })}
            <span class="row-actions">
                <button class="btn subtle tiny" on:click=move |_| edit.run(())>"comment"</button>
            </span>
            // A move made from a card's own row deals with what the card is about, as a reply does.
            {card.then(|| moves::controls(id, state.me, state.report(at.appearance), at.card_sent()))}
        </div>
    }
    .into_any();
    thread::frame(state, at, line, Actions { editor: Some(COMMENT), activate: Some(open_decision) })
}

/// A decision's comment box: what is written in it becomes a comment on the decision.
const COMMENT: Editor = Editor { placeholder: "comment on this decision", send: send_comment };

/// Posts `text` as `me`'s comment on `decision`, once the daemon has it.
pub fn send_comment(me: EntityId, decision: EntityId, text: String) -> Sending {
    Box::pin(async move {
        let mc = comment_on(decision);
        session::while_writing(ops::post_message(&graph(), me, &text, MessagePriority::Next, mc)).await
    })
}

/// What a comment on `decision` is on, as its message says it.
pub fn comment_on(decision: EntityId) -> MessageContext {
    MessageContext { decision_id: Some(decision), ..Default::default() }
}

/// Opens the decision wherever it is: on its own project's page for a decision of another project.
fn open_decision(id: EntityId) {
    lozenges::follow(Target::Decision(id));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A ruling as it is stored names a task by its whole id, which here stands across the place where the
    /// line is cut.
    #[test]
    fn a_rulings_line_names_what_the_ruling_refers_to_before_it_is_cut() {
        let task = format!("[[{}]]", EntityId::from_bytes([7; 32]).to_base64());
        let before = "x".repeat(150);
        let begins = opening(&format!("{before} {task}, and no other"), |text| text.replace(&task, "[Ship the beta]"));
        assert_eq!(begins, format!("{before} [Ship the…"));
    }

    /// A comment on a decision written at `created`, whose `context.move` names the move that wrote
    /// it, if a move did.
    fn comment(created: u8, mv: Option<&str>, text: &str) -> DecisionComment {
        let context = mv.map_or_else(|| serde_json::json!({}), |mv| serde_json::json!({ ops::MOVE_KEY: mv }));
        DecisionComment { id: EntityId::from_bytes([created; 32]), created: created.into(), context, text: text.into() }
    }

    #[test]
    fn why_it_closed_is_the_note_of_the_closing_moves_comment_and_the_note_as_typed_only_without_one() {
        use DecisionStatus::*;
        let task = EntityId::from_bytes([7; 32]).to_base64();
        // The note as typed names a task by the start of its id; the comment the supersession wrote
        // keeps the reference as the move resolved it, the task's whole id, which draws as its
        // lozenge.
        let typed = || Some("jitter avoids stampedes, as [[BwcHBwcH]] found".to_string());
        let superseded = [
            comment(1, Some("accepted"), "Accepted: measured it"),
            comment(2, Some("superseded"), &format!("Superseded by D4: jitter avoids stampedes, as [[{task}]] found")),
            comment(3, None, "a remark after the move"),
        ];
        assert_eq!(
            why_it_closed(Some(Superseded), typed(), &superseded),
            Some(format!("jitter avoids stampedes, as [[{task}]] found")),
            "the move's comment, without the words the move opened it with"
        );
        // A decision closed before its moves wrote comments has only the note as typed.
        assert_eq!(why_it_closed(Some(Superseded), typed(), &superseded[..1]), typed(), "no supersession's comment");
        assert_eq!(why_it_closed(Some(Repealed), typed(), &[]), typed(), "no comment at all");
        assert_eq!(why_it_closed(None, typed(), &superseded), typed(), "a status that cannot be read");
        // An open decision has not closed, whatever its acceptance's comment says, and a closed one
        // with nothing to say shows nothing.
        assert_eq!(why_it_closed(Some(Accepted), None, &superseded[..1]), None);
        assert_eq!(why_it_closed(Some(Rejected), Some("  ".into()), &[]), None);
    }

    /// Each move that closes a decision, among the comment of its acceptance and a remark after it: the row
    /// of that move alone says which it was, and where no such comment says why, no row says anything but its
    /// text.
    #[test]
    fn the_row_that_why_it_closed_is_taken_from_says_which_move_it_was() {
        use DecisionStatus::*;
        for (status, mv, text, says) in [
            (Superseded, "superseded", "Superseded by D4: jitter is better", "superseded this decision"),
            (Repealed, "repealed", "Repealed: nobody retries", "repealed this decision"),
            (Rejected, "rejected", "a reason its author wrote anew", "rejected this decision"),
        ] {
            let comments = [
                comment(1, Some("accepted"), "Accepted: measured it"),
                comment(2, Some(mv), text),
                comment(3, None, "a remark after the move"),
            ];
            let row = Retold { id: comments[1].id, says: says.into() };
            assert_eq!(closing_row(status, &comments), Some(row), "{status}");
            assert_eq!(closing_row(status, &comments[..1]), None, "{status} before its moves wrote comments");
            let blank = [comment(2, Some(mv), " ")];
            assert_eq!(closing_row(status, &blank), None, "{status}, with no reason to say above");
        }
        let accepted = [comment(1, Some("accepted"), "Accepted: measured it")];
        assert_eq!(closing_row(Accepted, &accepted), None, "the note of an acceptance is in its comment alone");
    }
}
