//! A message as a row: who wrote it, whom it asks when it asks someone (a question, or a forward),
//! when, and when it was edited if it was (and by whom, when an agent that succeeded its author
//! edited it), what it says (each reference in its text drawn as the lozenge of what it names:
//! `references.rs`), the lozenges of what it is on and what it is joined to (the task filed from
//! it, a ruling it cites or one decided in its context: `lozenges.rs`; not what its text names,
//! which shows where the text names it), with reply and resolve, and, on a message the acting
//! principal wrote or whose author it succeeded, edit, which opens its text in a box in place of
//! the text (`thread::edit_box`). Beneath it hang its replies and the forwards of it (messages
//! whose `reply_to` is this message), each drawn as the row of its own models. That row is the
//! message's embedded mode; its list item is who wrote it and how it begins, and its full mode the
//! thread it is in, open at its row, with its references. Every place that shows a message with its
//! author names them as [`author`] does.

mod author;
mod in_thread;

pub use author::{author, author_beside};
pub use in_thread::is_in_thread_of;

use crate::companion::mark::decorative_mark;
use crate::followed::Answer;
use crate::lozenges::{self, Target};
use crate::modes::LineParts;
use crate::referents::{Child, Listing, Models};
use crate::session::{self, graph};
use crate::thread::opens_at::OpensAt;
use crate::thread::{self, Actions, Editor, Hooks, Link, Model, Query, ReplyKeeper, RowAt, Sending, ThreadState};
use crate::{empty, fmt, navigation, references, steps, store};
use ankurah::property::PropertyAccessError;
use ankurah::EntityId;
use ankurah_commons::messaging::MessageView;
use anyhow::{bail, Context as _};
use fwd_core::messages::{self, LastEdit};
use fwd_core::model::{MessagePriority, MessageRoutingView, MessageStatus, PlacementView};
use fwd_core::ops::{self, MessageContext};
use fwd_core::project_graph::Followed;
use fwd_core::{routing, rules};
use leptos::prelude::*;
use serde_json::Value;
use wasm_bindgen_futures::spawn_local;

/// The links a message follows to the messages beneath it: its replies and forwards.
pub const FOLLOWS: &[Link] = &[Link::Replies];

/// The live query behind a message's replies.
pub fn open(parent: EntityId, link: Link) -> Option<Query> {
    (link == Link::Replies).then(|| thread::messages_about("reply_to", parent))
}

/// The messages beneath the message `parent` through `link`.
pub fn listing(parent: EntityId, link: Link, query: Option<&Query>) -> Listing<EntityId, Model, Link> {
    match link {
        Link::Replies => thread::from_messages(query, |(placement, (message, written, _))| {
            // From the member's own state: a member whose `reply_to` moved on can linger in the
            // query's results.
            // A forward is a reply addressed to someone; its row says to whom.
            (message.reply_to().ok().flatten().and_then(|r| r.id().ok()) == Some(parent)).then(|| Child {
                id: placement.id(),
                models: Models::one(Model::Message),
                link,
                label: String::new(),
                created: messages::written_at(written).unwrap_or(0),
            })
        }),
        other => Listing::refused(format!("a message does not follow {other:?}")),
    }
}

/// Whom a message asks, as its routing says, when it asks someone: a principal's handle; for a
/// question asked of no one in particular (`asks: project`), "the scope" and the name of the scope
/// it asks, whose triage agent answers it (`asks_scope`), or "the project" for one that asks no
/// scope, which the triage agent that serves the whole project answers (docs/DECISIONS.md, D122). A
/// `to` that is no principal's id is shown as the word it holds.
pub fn addressee(routing: &MessageRoutingView) -> Option<String> {
    let context: Value = routing.context().map(Into::into).unwrap_or(Value::Null);
    if context[ops::ASKS_KEY].as_str() == Some(ops::ASKS_PROJECT) {
        return Some(match context[ops::ASKS_SCOPE_KEY].as_str().and_then(|s| s.parse::<EntityId>().ok()) {
            Some(scope) => format!("the scope {}", store::scope_label(scope)),
            None => "the project".to_string(),
        });
    }
    let to = context["to"].as_str()?;
    Some(to.parse::<EntityId>().map(store::handle_of).unwrap_or_else(|_| to.to_string()))
}

/// Whether the message `id` asks someone, as its row says ([`addressee`]); not while the page does not hold it.
pub fn is_question(id: EntityId) -> bool {
    store::message(id).is_some_and(|(_, (_, _, routing))| addressee(&routing).is_some())
}

/// Who wrote the message and how it begins, to name it where it shows again, with its project's
/// name after it when it is another project's, which its author's does not tell, and the author's
/// own only when it is another still (`store::handle_beside`).
pub fn name(id: EntityId) -> Option<String> {
    let m = store::message(id)?;
    let author = author_beside(&m);
    let (placement, (message, ..)) = &m;
    let text = references::plain(&ops::text(message.content()).unwrap_or_default());
    Some(store::named(format!("{author} “{}”", fmt::truncate(&text, 60)), placement))
}

/// The lozenge mode: its author and its first words.
pub fn lozenge(id: EntityId) -> AnyView {
    lozenges::single(Target::Message(id))
}

/// The list item mode: who wrote it and the first line of what it says (references named in
/// words), "resolved" once it is.
pub fn list_item(id: EntityId) -> AnyView {
    (move || {
        let Some(LineParts { name, state }) = line_parts(id) else {
            let absent = format!("{}: {}", fmt::short(id), empty::absent(id, Some(Model::Message)));
            return view! { <span class="list-item muted">{absent}</span> }.into_any();
        };
        view! { <span class="list-item message-item">{name}" "{state}</span> }.into_any()
    })
    .into_any()
}

/// How the message `said` begins: its first line, cut where it is long.
fn first_line(said: &MessageView) -> String {
    let text = references::plain(&ops::text(said.content()).unwrap_or_default());
    fmt::truncate(text.lines().map(str::trim).find(|line| !line.is_empty()).unwrap_or(""), 100)
}

/// What the message `id` is called where only its own words name it, as a question's row does.
pub fn title(id: EntityId) -> String {
    store::message(id).map_or_else(|| fmt::short(id), |(_, (said, ..))| first_line(&said))
}

/// The parts of the list item: its author and its first line; that it is resolved, once it is.
pub fn line_parts(id: EntityId) -> Option<LineParts> {
    let m = store::message(id)?;
    let author = author(&m);
    let (_, (message, _, routing)) = &m;
    let name = view! {
        <span class="author">{author}</span>
        " "
        <span class="message-first">{first_line(message)}</span>
    };
    let resolved = routing.status().ok() == Some(MessageStatus::Resolved);
    let state = resolved.then(|| view! { <span class="pill">"resolved"</span> }.into_any());
    Some(LineParts { name: name.into_any(), state })
}

/// The embedded mode: the message's row, its replies beneath it.
pub fn embedded(state: ThreadState, at: RowAt) -> AnyView {
    view! { <MessageRow state=state at=at/> }.into_any()
}

/// The first message of the thread that the message `said` is in; none for one that is the first itself.
pub fn thread_root(said: &MessageView) -> Option<EntityId> {
    said.thread().ok().flatten().or(said.reply_to().ok().flatten()).and_then(|r| r.id().ok())
}

/// What a message in full says above it where it is drawn by itself, out of its thread.
const UNREACHED: &str = "The messages this answers could not be read.";

/// The full mode: the thread the message is in, from its first message, open at the message, whose
/// reply box stands open, since an answer to the thread's first message would leave a question forwarded in it
/// waiting; then what the message is joined to, among them the messages that mention it. A message that the
/// thread's rows cannot lead to, since one it answers cannot be read or the answers go round in a loop, is
/// drawn by itself with its replies and its box, and a line says why.
pub fn full(id: EntityId) -> AnyView {
    let reply_keeper = ReplyKeeper::given();
    // The page may still be reading the message. Once it has, this changes no more, so that what the
    // person writes in the thread is not drawn away.
    let first = Memo::new(move |_| store::message(id).map(|(_, (said, ..))| thread_root(&said).unwrap_or(id)));
    let answered = |id| store::message(id).and_then(|(_, (said, ..))| said.reply_to().ok().flatten()?.id().ok());
    let under = Memo::new(move |_| first.get().map(|top| navigation::way_up(id, top, answered)).unwrap_or_default());
    let waits = |id| store::message(id).is_none() && store::answer(id, Some(Model::Message)) == Answer::Waiting;
    // While the way up is still being read, the thread is drawn from its first message.
    let head = Memo::new(move |headed: Option<&Option<EntityId>>| {
        let headed = headed.copied().flatten();
        first.get().map(|top| under.with(|way| navigation::heads(headed, id, top, way, waits)))
    });
    let thread = move || {
        let me = session::acting().get()?.id();
        let Some(head) = head.get() else {
            return Some(view! { <p class="empty">{empty::absent(id, Some(Model::Message))}</p> }.into_any());
        };
        let opens_at = Some(OpensAt { message: id, under });
        let hooks = Hooks { strip_above: true, opens_at, reply_keeper, ..Hooks::default() };
        Some(thread::card_row(ThreadState::new(me), head, head, Models::one(Model::Message), hooks))
    };
    let by_itself = move || (head.get()? == id && first.get()? != id).then_some(UNREACHED);
    view! {
        <div class="detail">
            {move || by_itself().map(|why| view! { <p class="empty">{why}</p> })}
            {thread}
            {lozenges::section(id, "References", &[])}
        </div>
    }
    .into_any()
}

/// Whether a message's row offers to edit it: to its author and to an agent that succeeded its
/// author, as the acting principal, since they alone edit a message (`rules::can_edit_message`,
/// given `successors`, the principals that took over the author's job in turn); not while its
/// author cannot be read, and not for a message of another project, which the core lets this page change
/// in nothing (`is_this_projects`).
fn offers_edit(is_this_projects: bool, author: Option<EntityId>, successors: &[EntityId], me: EntityId) -> bool {
    is_this_projects && author.is_some_and(|author| rules::can_edit_message(author, successors, me).is_ok())
}

/// Whether a message in `status` is offered to be resolved: an active one of the page's project, as
/// [`offers_edit`] says.
fn offers_resolve(is_this_projects: bool, status: Option<MessageStatus>) -> bool {
    is_this_projects && status == Some(MessageStatus::Active)
}

/// The principals that took over `author`'s job in turn, as the page's principals record them
/// (`routing::Successors::chain`), which a successor's offer to edit reads, and which follow a
/// succession as the page's query receives it.
fn successors_of(author: EntityId) -> Vec<EntityId> {
    routing::Successors::of(&store::principals()).chain(author)
}

/// The last edit of the message `message`; none for one never edited. A message carries what says so only from its first edit on,
/// after the page has drawn it, and no query of the page names it. So it is looked for at each drawing,
/// with no wait, since a drawing cannot wait and a component of the Commons is known by the ids it was
/// minted with; and the closure this is read in runs again at any change to the message, its first edit
/// among them.
fn last_edit(message: &PlacementView) -> Result<Option<LastEdit>, PropertyAccessError> {
    message.track();
    messages::last_edit_found(message.cast())
}

/// How soon a question wants its answer, as its row says it after when it was asked: the flag that a
/// companion view has before the question, and the word.
fn wanted(priority: MessagePriority) -> impl IntoView {
    view! {
        <span class="before-flag">" · "</span>
        <span class="question-priority">{decorative_mark(priority)}{fmt::question_priority_label(priority)}</span>
    }
}

/// The last edit of a message by `author`, as its row says it after when the message was written; none
/// for one never edited. Its text changed after it was sent, so a reader who saw it before knows to
/// look again; and when an agent that succeeded its author changed it, the row names that agent
/// (`name`), since the words are no longer all the author's. Where the edit could not be read it says
/// that, so that nobody takes the words for the author's own, unchanged. `when` words the time.
fn edited(
    author: Option<EntityId>,
    edit: Result<Option<LastEdit>, PropertyAccessError>,
    name: impl FnOnce(EntityId) -> String,
    when: impl FnOnce(i64) -> String,
) -> Option<String> {
    let (edited, by) = match edit {
        Ok(edit) => edit?,
        Err(_) => return Some(" · its edit could not be read".into()),
    };
    Some(match by.filter(|by| Some(*by) != author) {
        Some(by) => format!(" · edited by {}, {}", name(by), when(edited)),
        None => format!(" · edited, {}", when(edited)),
    })
}

/// What a message's row says: its text, as `content` draws it, or in place of that the quiet words of a row
/// whose text the page says elsewhere (`in_its_place`, `thread::Hooks::retold`).
fn said(in_its_place: Option<String>, content: impl Fn() -> AnyView + Send + 'static) -> AnyView {
    match in_its_place {
        Some(says) => view! { <p class="content muted">{says}</p> }.into_any(),
        None => view! { <p class="content">{content}</p> }.into_any(),
    }
}

#[component]
pub fn MessageRow(state: ThreadState, at: RowAt) -> impl IntoView {
    let (id, row) = (at.id, at.appearance);
    // Changes only when the message arrives or goes: each field below is read inside its own
    // closure, which redraws when the message changes.
    let message = Memo::new(move |_| store::message(id));
    let author_id = move || message.get().and_then(|(_, (_, written, _))| written.by().ok()).and_then(|r| r.id().ok());
    let author = move || message.get().map(|m| author(&m));
    let to = move || message.get().and_then(|(_, (_, _, routing))| addressee(&routing));
    let meta = move || {
        message.get().map(|(placement, (_, written, routing))| {
            let ago = fmt::ago(messages::written_at(&written).unwrap_or(0));
            // A question's priority says how soon it wants an answer; a reply only repeats it.
            let priority = addressee(&routing).and_then(|_| routing.priority().ok());
            let author = written.by().ok().and_then(|r| r.id().ok());
            let edited = edited(author, last_edit(&placement), store::handle_of, fmt::clock);
            view! { {ago} {priority.map(wanted)} {edited} }
        })
    };
    let status = move || message.get().and_then(|(_, (_, _, routing))| routing.status().ok());
    let open = move || status() == Some(MessageStatus::Active);
    let is_this_projects =
        Memo::new(move |_| message.get().is_some_and(|(placement, _)| store::is_this_projects(&placement)));
    let content = move || {
        let text = message.get().map(|(_, (said, ..))| ops::text(said.content()).unwrap_or_default());
        references::content(&text.unwrap_or_default())
    };
    let (reply, report, me) = (state.edit(&at), state.report(row), state.me);
    let editing = state.editing(row);
    // The box opens on the text as its author would type it again: names, not ids.
    let start_edit = move || {
        let stored = message.get_untracked().map(|(_, (said, ..))| ops::text(said.content()).unwrap_or_default());
        let text = references::editable(&stored.unwrap_or_default(), store::current, references::as_typed);
        state.start_edit(row, text);
    };
    let in_its_place = at.in_place_of_its_text();
    let text = move || {
        if editing.get() {
            thread::edit_box(state, row, EDIT)
        } else {
            said(in_its_place(), content)
        }
    };
    let strip = at.strip();
    let line = view! {
        <div class="msg" class:resolved=move || !open()>
            <span class="author">{author}</span>
            {move || to().map(|to| view! { <span class="muted">" to "</span> <span class="addressee">{to}</span> })}
            // So that the age and the status each read apart from what precedes them, on the line
            // and in the row's text, a space goes before each, as between every row's other
            // parts: without it a question's row read "to dnormanjust now".
            " "
            <span class="meta">{meta}</span>
            {move || status().filter(|_| !open()).map(|s| view! { " " <span class="pill">{s.to_string()}</span> })}
            " "
            {strip}
            {text}
            // Beneath the text, each highlight it names, as a step shows beneath its task.
            {crate::attachments::beneath(state, &at)}
            <span class="row-actions">
                <button class="btn subtle tiny" on:click=move |_| reply.run(())>"reply"</button>
                {move || {
                    offers_resolve(is_this_projects.get(), status()).then(|| {
                        let (label, title) = resolve_words(&steps::checked_by_resolving(id));
                        view! {
                            <button class="btn subtle tiny" title=title on:click=move |_| resolve(me, id, report)>{label}</button>
                        }
                    })
                }}
                {move || {
                    let successors = author_id().map(successors_of).unwrap_or_default();
                    let offered = offers_edit(is_this_projects.get(), author_id(), &successors, me);
                    (offered && !editing.get()).then(|| {
                        view! { <button class="btn subtle tiny" on:click=move |_| start_edit()>"edit"</button> }
                    })
                }}
            </span>
        </div>
    }
    .into_any();
    thread::frame(state, at, line, Actions { editor: Some(REPLY), activate: None })
}

/// A message's reply box: what is written in it becomes a reply to the message.
const REPLY: Editor = Editor { placeholder: "your reply", send: send_reply };

/// Posts `text` as `me`'s reply to `parent`, at the priority of what it answers ([`reply_priority`]),
/// as `fwd reply` does, once the daemon has it. The page's store lets go of a message of another project with
/// the rows that show it, and a reply kept since then may be sent again: the daemon is asked for that one.
fn send_reply(me: EntityId, parent: EntityId, text: String) -> Sending {
    Box::pin(async move {
        match store::message(parent) {
            Some((_, (_, _, routing))) => post_reply(me, parent, &text, Some(routing.priority())).await,
            None => send_followed_reply(me, parent, text).await,
        }
    })
}

/// Posts `text` as `me`'s reply to `parent` as [`send_reply`] does, for a page that may not hold `parent`
/// in its store: the daemon is asked for it, and the reply counts as a write under way meanwhile.
pub fn send_followed_reply(me: EntityId, parent: EntityId, text: String) -> Sending {
    Box::pin(session::counted_as_writing(async move {
        let followed = graph()
            .follow::<(PlacementView, MessageRoutingView)>(parent)
            .await
            .context("the message this answers could not be read, so nothing was sent")?;
        let answered = match followed {
            Followed::Held { found: (_, routing), .. } => Some(routing.priority()),
            Followed::NotHeld => None,
        };
        post_reply(me, parent, &text, answered).await
    }))
}

/// Posts `text` as `me`'s reply to `parent`, whose priority was read as `answered` ([`reply_priority`]), and
/// succeeds only once the daemon has it.
async fn post_reply(
    me: EntityId,
    parent: EntityId,
    text: &str,
    answered: Option<Result<MessagePriority, PropertyAccessError>>,
) -> anyhow::Result<EntityId> {
    let priority = reply_priority(answered)?;
    let mc = MessageContext { reply_to: Some(parent), ..Default::default() };
    session::while_writing(ops::post_message(&graph(), me, text, priority, mc)).await
}

/// The priority a reply is posted at, that of the message it answers: `answered` is that message's
/// as it was read, none where the page finds no such message. One that could not be read refuses the
/// reply before anything is sent, since a reply at a priority made up for it would misstate it.
fn reply_priority(answered: Option<Result<MessagePriority, PropertyAccessError>>) -> anyhow::Result<MessagePriority> {
    match answered {
        Some(read) => read.context("the priority of what this answers could not be read, so nothing was sent"),
        None => bail!("this page finds no such message to answer, so nothing was sent"),
    }
}

/// The resolve button's label and title: on the first message of a step's highlight's first thread,
/// resolving checks the step on each task in `tasks` too (docs/DECISIONS.md, D99, "Checking a step
/// resolves its highlight's first thread, and resolving that thread checks the step; each control
/// says it does both"), so the button says so and names the tasks.
fn resolve_words(tasks: &[EntityId]) -> (&'static str, Option<String>) {
    if tasks.is_empty() {
        return ("resolve", None);
    }
    let names: Vec<String> = tasks.iter().map(|t| store::task_title(*t)).collect();
    (
        "resolve and check the step",
        Some(format!("resolves this thread and checks its highlight's step of {}", names.join(", "))),
    )
}

/// A message's edit box: what is written in it replaces the message's text, as `fwd message edit`
/// does (`ops::edit_message`), which keeps the message's id, thread and place.
const EDIT: Editor = Editor { placeholder: "what the message should say", send: save_edit };

/// Saves `text` as `me`'s new text of `message`; a refusal (another's message, a name that fits
/// nothing, a blank text) comes back in the words `ops::edit_message` gives it.
fn save_edit(me: EntityId, message: EntityId, text: String) -> Sending {
    Box::pin(
        async move { session::while_writing(ops::edit_message(&graph(), me, message, &text)).await.map(|()| message) },
    )
}

fn resolve(me: EntityId, message: EntityId, report: Callback<String>) {
    spawn_local(async move {
        match session::while_writing(ops::resolve_message(&graph(), me, message)).await {
            Ok(_) => session::wrote(me),
            Err(e) => {
                report.try_run(e.to_string());
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use ankurah::property::PropertyError;

    #[test]
    fn a_reply_takes_the_priority_of_what_it_answers_and_one_that_cannot_be_read_refuses_it() {
        for priority in [MessagePriority::Now, MessagePriority::Next, MessagePriority::Later] {
            assert_eq!(reply_priority(Some(Ok(priority))).unwrap(), priority);
        }
        for unread in [Some(Err(PropertyError::Missing.into())), None] {
            let refusal = reply_priority(unread).unwrap_err().to_string();
            assert!(refusal.ends_with("so nothing was sent"), "{refusal}");
        }
    }

    #[test]
    fn its_author_and_the_agents_that_succeeded_its_author_are_offered_to_edit_a_message() {
        let [me, you, them] = [1, 2, 3].map(|b| EntityId::from_bytes([b; 32]));
        let offers_edit = |author, successors: &[EntityId], me| offers_edit(true, author, successors, me);
        assert!(offers_edit(Some(me), &[], me), "one's own message");
        assert!(!offers_edit(Some(you), &[], me), "someone else's");
        assert!(offers_edit(Some(you), &[me], me), "one whose author one succeeded");
        assert!(offers_edit(Some(you), &[them, me], me), "one whose author one succeeded through another");
        assert!(!offers_edit(Some(you), &[them], me), "one whose author another agent succeeded");
        assert!(!offers_edit(None, &[me], me), "a message whose author cannot be read");
    }

    #[test]
    fn a_message_of_another_project_is_offered_neither_to_be_resolved_nor_to_be_edited() {
        use MessageStatus::*;
        let me = EntityId::from_bytes([1; 32]);
        for ours in [true, false] {
            assert_eq!(offers_resolve(ours, Some(Active)), ours);
            assert_eq!(super::offers_edit(ours, Some(me), &[], me), ours);
        }
        assert!(!offers_resolve(true, Some(Resolved)), "one resolved already");
        assert!(!offers_resolve(true, None), "one whose status cannot be read");
    }

    #[test]
    fn a_questions_row_has_the_flag_of_its_priority_and_the_word_beside_it() {
        for (priority, flag, word) in [
            (MessagePriority::Now, "priority-mark blocker", "Blocker"),
            (MessagePriority::Next, "priority-mark soon", "Soon"),
            (MessagePriority::Later, "priority-mark someday", "Someday"),
        ] {
            let html = wanted(priority).to_html();
            let mark = html.find(&format!("class=\"{flag}\"")).expect("the flag of its priority");
            assert!(html[mark..].contains(&format!("></span>{word}<")), "the word right after it: {html}");
        }
    }

    /// The comment of the move that closed a ruling, whose reason the ruling's panel says above; and any
    /// other message.
    #[test]
    fn a_row_whose_text_the_page_says_elsewhere_says_what_it_is_in_place_of_it() {
        let text = || view! { "Superseded by D3: jitter is better" }.into_any();
        let html = said(Some("superseded this decision".into()), text).to_html();
        assert!(html.contains(">superseded this decision<") && !html.contains("jitter"), "{html}");
        let html = said(None, text).to_html();
        assert!(html.contains("Superseded by D3: jitter is better") && !html.contains("muted"), "{html}");
    }

    #[test]
    fn a_row_says_when_and_by_whom_its_message_was_edited_and_that_an_edit_could_not_be_read() {
        let [me, you] = [1, 2].map(|b| EntityId::from_bytes([b; 32]));
        let said = |edit| edited(Some(me), edit, |by| format!("@{}", by.to_bytes()[0]), |at| format!("at {at}"));
        assert_eq!(said(Ok(None)), None);
        assert_eq!(said(Ok(Some((7, Some(me))))).as_deref(), Some(" · edited, at 7"), "by its author");
        assert_eq!(said(Ok(Some((7, None)))).as_deref(), Some(" · edited, at 7"), "by no one it names");
        assert_eq!(said(Ok(Some((7, Some(you))))).as_deref(), Some(" · edited by @2, at 7"));
        let unread = Err(PropertyAccessError::Property(PropertyError::Missing));
        assert_eq!(said(unread).as_deref(), Some(" · its edit could not be read"));
    }
}
