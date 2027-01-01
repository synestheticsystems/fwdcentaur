//! Answering a question that waits on the person, from its opened record: the document's Answer
//! action, which asks for the person's words with its own prompt, in the box while it is empty and
//! as the box's name for a screen reader, made as a reply in the question's thread through the
//! app's own write path, as the Inbox's reply box makes one (`ops::post_message`, at the priority
//! of what it answers, as the person the page acts as), never by running the command the action
//! names for the pane. Enter sends and Shift+Enter starts a new line, as in every box on the page
//! that sends something. The box empties only once the daemon has the reply
//! (`session::while_writing`), and the question then leaves Waiting On You as the view reads it
//! again; until then the box keeps its words, and a reply that fails, or that a drop of the
//! connection left unconfirmed, says so beside them, or stands beneath the box where that holds other
//! words by then, or has sent others since. The page, not the box, keeps what is typed in it and a reply from the moment it is
//! sent (`replies.rs`), so that neither goes with the question's row before the daemon has it.

use super::replies::{BesideAnswer, Replies, SentReply};
use super::this_page::OpenLink;
use super::Connected;
use crate::fmt::CopyId;
use crate::keys;
use crate::session;
use ankurah::EntityId;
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
    let words = Memo::new(move |_| replies.with(|r| r.in_answer(question).to_string()));
    // The box of a row drawn anew stands open on what was written in it before.
    let writing = RwSignal::new(writing || words.with_untracked(|words| !words.trim().is_empty()));
    let held = Memo::new(move |_| replies.with(|r| r.is_answer_held(question, r.in_answer(question))));
    let why =
        Memo::new(move |_| replies.with(|r| r.reply_in_answer(question)?.ended.as_ref().map(|why| format!("{why:#}"))));
    // Nothing is sent while the connection to the daemon is lost; the words stay in the box.
    let Connected(connected) = expect_context::<Connected>();
    let field_id = format!("answer-{}", question.to_base64());
    let submit = move || {
        let text = words.get_untracked().trim().to_string();
        if text.is_empty() || !connected.get_untracked() {
            return;
        }
        send(replies, question, title.get_untracked(), text);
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
                            <button type="submit" class="btn primary" disabled=move || held.get() || !connected.get()>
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
            <BesideAnswer question=question/>
        </div>
    }
}

/// Sends `words` as the person's reply to `question`, titled `title`, which `replies` keeps until the daemon
/// confirms it or the person dismisses it. Nothing is sent while the box is held
/// ([`Replies::is_answer_held`]), or from a page that acts as no one.
fn send(replies: RwSignal<Replies>, question: EntityId, title: String, words: String) {
    let Some(me) = session::me() else { return };
    if let Some(sent) = replies.try_update(|r| r.start(question, title, words)).flatten() {
        post(replies, me, sent);
    }
}

/// Sends the reply `sent`, which `replies` keeps as unconfirmed, again, as [`send`] sends one.
pub(super) fn send_again(replies: RwSignal<Replies>, sent: SentReply) {
    let Some(me) = session::me() else { return };
    if replies.try_update(|r| r.start_again(sent)) == Some(true) {
        post(replies, me, sent);
    }
}

/// Posts `me`'s reply `sent`, which `replies` keeps as being sent, and tells it how that ended.
fn post(replies: RwSignal<Replies>, me: EntityId, sent: SentReply) {
    let Some(sending) = replies.with_untracked(|r| Some(r.get(sent)?.sending_to(me, sent.to))) else { return };
    spawn_local(async move {
        let outcome = sending.await;
        let confirmed = outcome.is_ok();
        replies.try_update(|r| r.end(sent, outcome.map(drop)));
        if confirmed {
            session::wrote(me);
        }
    });
}

/// Puts the keyboard in the box whose id is `id`.
fn focus(id: &str) {
    let field = web_sys::window().and_then(|w| w.document()).and_then(|d| d.get_element_by_id(id));
    if let Some(field) = field.and_then(|f| f.dyn_into::<web_sys::HtmlElement>().ok()) {
        let _ = field.focus();
    }
}
