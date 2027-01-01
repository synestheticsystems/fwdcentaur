//! Answering a question that waits on the person, from its opened record: the document's Answer
//! action, which asks for the person's words with its own prompt, in the box while it is empty and
//! as the box's name for a screen reader, made as a reply in the question's thread through the
//! app's own write path, as the Inbox's reply box makes one (`ops::post_message`, at the priority
//! of what it answers, as the person the page acts as), never by running the command the action
//! names for the pane. Enter sends and Shift+Enter starts a new line, as in every box on the page
//! that sends something. The box empties only once the daemon has the reply
//! (`session::while_writing`), and the question then leaves Waiting On You as the view reads it
//! again; until then the box keeps its words, and a reply that fails, or that a drop of the
//! connection left unconfirmed, says so beside them. The page, not the box, keeps what is typed in it
//! and a reply from the moment it is sent (`replies.rs`), so that neither goes with the question's row
//! before the daemon has it.

use super::replies::{Replies, Reply, SentReply};
use super::this_page::OpenLink;
use super::Connected;
use crate::fmt::CopyId;
use crate::keys;
use crate::message_row::reply_priority;
use crate::session::{self, graph};
use ankurah::EntityId;
use anyhow::Context as _;
use fwd_core::model::{MessageRoutingView, PlacementView};
use fwd_core::ops::{self, MessageContext};
use fwd_core::project_graph::Followed;
use fwd_core::session_view::Input;
use leptos::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::spawn_local;

/// The box that answers the question `question`, titled `title`, with the document's action, its
/// `label` and what it asks for, `input`, open from the start when `writing`, with the question's
/// short id and its "open" at the right of its button's line.
#[component]
pub fn Answer(question: EntityId, title: Signal<String>, label: String, input: Input, writing: bool) -> impl IntoView {
    let replies = expect_context::<RwSignal<Replies>>();
    let reply = SentReply::from_row(question);
    let words = Memo::new(move |_| replies.with(|r| r.in_answer(question).to_string()));
    // The box of a row drawn anew stands open on what was written in it before.
    let writing = RwSignal::new(writing || words.with_untracked(|words| !words.trim().is_empty()));
    let sending = Memo::new(move |_| replies.with(|r| r.get(reply).is_some_and(Reply::sending)));
    let why = Memo::new(move |_| replies.with(|r| r.get(reply)?.ended.as_ref().map(|why| format!("{why:#}"))));
    // Nothing is sent while the connection to the daemon is lost; the words stay in the box.
    let Connected(connected) = expect_context::<Connected>();
    let field_id = format!("answer-{}", question.to_base64());
    let submit = move || {
        let text = words.get_untracked().trim().to_string();
        if text.is_empty() || !connected.get_untracked() {
            return;
        }
        send(replies, reply, title.get_untracked(), text);
    };
    let write = move |ev| {
        replies.update(|r| r.type_answer(question, title.get_untracked(), event_target_value(&ev)));
    };
    let start = {
        let field_id = field_id.clone();
        move |_| {
            writing.set(true);
            let field_id = field_id.clone();
            request_animation_frame(move || focus(&field_id));
        }
    };
    let on_key = move |ev: web_sys::KeyboardEvent| {
        if keys::is_send(&ev) {
            ev.prevent_default();
            submit();
        }
    };
    view! {
        <div class="answer to-question">
            {move || {
                if !writing.get() {
                    return view! {
                        <div class="record-footer">
                            <button type="button" class="btn" on:click=start.clone()>{label.clone()}</button>
                            <CopyId id=question/>
                            <OpenLink thing=question/>
                        </div>
                    }
                    .into_any();
                }
                let prompt = input.prompt.clone();
                let field = if input.multiline {
                    view! {
                        <textarea id=field_id.clone() rows=3 placeholder=prompt.clone() aria-label=prompt
                            prop:value=move || words.get()
                            on:input=write on:keydown=on_key></textarea>
                    }
                    .into_any()
                } else {
                    view! {
                        <input id=field_id.clone() type="text" placeholder=prompt.clone() aria-label=prompt
                            prop:value=move || words.get()
                            on:input=write/>
                    }
                    .into_any()
                };
                view! {
                    <form class="answer-form" on:submit=move |ev| {
                        ev.prevent_default();
                        submit();
                    }>
                        {field}
                        <div class="record-footer">
                            <button type="submit" class="btn primary" disabled=move || sending.get() || !connected.get()>
                                {label.clone()}
                            </button>
                            <CopyId id=question/>
                            <OpenLink thing=question/>
                        </div>
                        {move || why.get().map(|why| view! { <p class="error" role="status">{why}</p> })}
                    </form>
                }
                .into_any()
            }}
        </div>
    }
}

/// Sends `words` as the person's reply `sent`, to a question titled `title`, which `replies` keeps until
/// the daemon confirms it or the person dismisses it. Nothing is sent while a reply from the same box is
/// being sent, or from a page that acts as no one.
fn send(replies: RwSignal<Replies>, sent: SentReply, title: String, words: String) {
    let Some(me) = session::me() else { return };
    if replies.try_update(|r| r.start(sent, title, words.clone())) == Some(true) {
        post(replies, me, sent, words);
    }
}

/// Sends the reply `sent`, which `replies` keeps as unconfirmed, again, as [`send`] sends one.
pub(super) fn send_again(replies: RwSignal<Replies>, sent: SentReply) {
    let Some(me) = session::me() else { return };
    if let Some(words) = replies.try_update(|r| r.start_again(sent)).flatten() {
        post(replies, me, sent, words);
    }
}

/// Posts `words` as `me`'s reply `sent`, which `replies` keeps as being sent, and tells it how that ended.
fn post(replies: RwSignal<Replies>, me: EntityId, sent: SentReply, words: String) {
    spawn_local(async move {
        let outcome = reply(me, sent.question, &words).await;
        let confirmed = outcome.is_ok();
        replies.try_update(|r| r.end(sent, outcome));
        if confirmed {
            session::wrote(me);
        }
    });
}

/// Posts `text` as `me`'s reply in the thread of `question`, at the priority of what it answers,
/// as the Inbox's reply box posts one ([`reply_priority`], which refuses a question whose priority
/// cannot be read), and succeeds only once the daemon has it.
async fn reply(me: EntityId, question: EntityId, text: &str) -> anyhow::Result<()> {
    let followed = graph()
        .follow::<(PlacementView, MessageRoutingView)>(question)
        .await
        .context("the question this answers could not be read, so nothing was sent")?;
    let priority = match followed {
        Followed::Held { found: (_, routing), .. } => reply_priority(Some(routing.priority()))?,
        Followed::NotHeld => reply_priority(None)?,
    };
    let mc = MessageContext { reply_to: Some(question), ..Default::default() };
    session::while_writing(ops::post_message(&graph(), me, text, priority, mc)).await?;
    Ok(())
}

/// Puts the keyboard in the box whose id is `id`.
fn focus(id: &str) {
    let field = web_sys::window().and_then(|w| w.document()).and_then(|d| d.get_element_by_id(id));
    if let Some(field) = field.and_then(|f| f.dyn_into::<web_sys::HtmlElement>().ok()) {
        let _ = field.focus();
    }
}
