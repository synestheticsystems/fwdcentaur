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
//! words by then, or, left unconfirmed, where that has sent others since. The page, not the box, keeps
//! what is typed in it and a reply from the moment it is sent (`replies.rs`), so that neither goes with
//! the question's row before the daemon has it.

use super::replies::{Replies, RepliesBesideAnswer, SentReply};
use super::this_page::OpenLink;
use super::Connected;
use crate::fmt::CopyId;
use crate::keys;
use crate::session;
use crate::thread::SENT_ALREADY;
use ankurah::EntityId;
use fwd_core::session_view::Input;
use leptos::prelude::*;
use leptos::task::spawn_local;
use std::fmt;
use wasm_bindgen::JsCast;

/// Why a reply is not sent again now: a write of the page is under way, which may be the same reply, sent from
/// the box that still has its words, and the page hears that it arrived only as the write ends.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct StillSending;

impl fmt::Display for StillSending {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("This page is still sending something. You can send this again once that is done.")
    }
}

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
    // Whether it is held for a reply that is being sent from elsewhere, beneath it or from its thread.
    let sent_from_elsewhere = Memo::new(move |_| held.get() && !replies.with(|r| r.is_answer_being_sent(question)));
    let why = Memo::new(move |_| replies.with(|r| r.reply_in_answer(question)?.why_unconfirmed()));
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
                            <button type="submit" class="btn primary" disabled=move || held.get() || !connected.get()
                                title=move || sent_from_elsewhere.get().then_some(SENT_ALREADY)>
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
            <RepliesBesideAnswer question=question/>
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

/// Sends the reply `sent`, which `replies` keeps as unconfirmed, again, as [`send`] sends one, and as that sends
/// nothing from a page that acts as no one; refused while a write of the page is under way.
pub(super) fn send_again(replies: RwSignal<Replies>, sent: SentReply) -> Result<(), StillSending> {
    if session::write_under_way() {
        return Err(StillSending);
    }
    let Some(me) = session::me() else { return Ok(()) };
    if replies.try_update(|r| r.start_again(sent)) == Some(true) {
        post(replies, me, sent);
    }
    Ok(())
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::companion::replies::NamedBy;
    use crate::companion::this_page::tests::{id, page};
    use crate::session::PageWrites;
    use crate::thread::{ReplyBox, ReplyEnded, Sending};
    use any_spawner::Executor;
    use anyhow::anyhow;
    use fwd_core::project_graph::ProjectGraphError;
    use std::sync::{Arc, Mutex};

    const ATLAS: &str = "Which shelf takes the atlas?";

    /// What the page draws of the Answer to question 1 while it keeps `replies`.
    fn drawn(replies: Replies) -> String {
        let _writes = PageWrites::hold();
        Owner::new().with(|| {
            provide_context(RwSignal::new(replies));
            provide_context(Connected(Signal::stored(true)));
            provide_context(page());
            let input = Input { prompt: "Your answer".into(), multiline: true, default: None };
            let title = Signal::stored(ATLAS.to_string());
            view! { <Answer question=id(1) title=title label="Answer".into() input=input writing=true/> }.to_html()
        })
    }

    /// A reply was left unconfirmed and a write of the page is under way, which may be the same reply: whatever
    /// asks for it to be sent again is refused, with why, and the reply stands as it did. It is not refused once
    /// that write is over.
    #[test]
    fn a_reply_is_refused_to_be_sent_again_while_a_write_is_under_way() {
        let writes = PageWrites::hold();
        Owner::new().with(|| {
            let mut replies = Replies::default();
            let reply = replies.start(id(1), ATLAS.into(), "The bottom one.".into()).unwrap();
            replies.end(reply, Err(anyhow!("it may or may not have reached the daemon")));
            let replies = RwSignal::new(replies);
            assert_eq!(writes.during_one(|| send_again(replies, reply)), Err(StillSending));
            assert!(replies.with(|r| r.get(reply)?.why_unconfirmed()).is_some(), "it is being sent");
            assert_eq!(send_again(replies, reply), Ok(()));
        });
    }

    /// Question 1 is open in the panel, and the person answers message 2 of its thread there, which was left
    /// unconfirmed: sent again from the page, it goes to message 2, and not to the question.
    #[test]
    fn a_reply_to_another_message_than_the_one_opened_is_sent_again_to_the_one_it_was_written_beneath() {
        static SENT: Mutex<Vec<(EntityId, EntityId, String)>> = Mutex::new(Vec::new());
        fn send(me: EntityId, to: EntityId, words: String) -> Sending {
            SENT.lock().unwrap().push((me, to, words));
            Box::pin(async { Err(anyhow!("refused")) })
        }
        let _ = Executor::init_futures_executor();
        let owner = Owner::new();
        owner.set();
        let mut replies = Replies::default();
        let sent_from = ReplyBox { id: "box".into(), holds: Arc::new(|| true), empty: Arc::new(|| ()) };
        let outcome = Err(ProjectGraphError::MayNotHaveReached(None).into());
        let ended = ReplyEnded { to: id(2), words: "The bottom one.".into(), outcome, send, sent_from };
        assert!(replies.ended_in_panel(id(1), || NamedBy::Answered("The top one?".into()), ended), "it is kept");
        let [reply] = replies.kept_from_panel()[..] else { panic!("it is kept once") };
        assert!(replies.start_again(reply));
        post(RwSignal::new(replies), id(5), reply);
        Executor::poll_local();
        assert_eq!(*SENT.lock().unwrap(), [(id(5), id(2), "The bottom one.".to_string())]);
    }

    /// "The bottom one." stands beneath the Answer, which holds the same words again: while it is sent again from
    /// there the Answer does not send them, and its button says why. It says nothing where the Answer holds other
    /// words, which it sends, or where they are its own that are being sent.
    #[test]
    fn an_answer_says_that_its_words_are_being_sent_from_beneath_it() {
        let button = |typed: &str, again: bool| {
            let mut replies = Replies::default();
            let reply = replies.start(id(1), ATLAS.into(), "The bottom one.".into()).unwrap();
            if again {
                replies.type_answer(id(1), ATLAS.into(), "The top one.".into());
                replies.end(reply, Err(anyhow!("nothing was sent")));
                assert!(replies.start_again(reply));
            }
            replies.type_answer(id(1), ATLAS.into(), typed.into());
            let html = drawn(replies);
            let button = html.split("<button").find(|button| button.contains("submit")).expect("the button");
            (button.contains(" disabled"), button.contains(SENT_ALREADY))
        };
        assert_eq!(button("The bottom one.", true), (true, true));
        assert_eq!(button("The top one.", true), (false, false));
        assert_eq!(button("The bottom one.", false), (true, false));
    }

    /// A reply was left unconfirmed, for a reason that has the library's words beneath the page's sentence: in the
    /// Answer, beneath it once that holds other words, the page says its own sentence alone.
    #[test]
    fn why_a_reply_was_not_confirmed_is_said_in_the_pages_own_sentence() {
        for typed in ["The bottom one.", "The top one."] {
            let mut replies = Replies::default();
            let reply = replies.start(id(1), ATLAS.into(), "The bottom one.".into()).unwrap();
            replies.type_answer(id(1), ATLAS.into(), typed.into());
            replies.end(reply, Err(anyhow!("Internal channel closed").context("look before sending it again")));
            let html = drawn(replies);
            assert!(html.contains(">look before sending it again<") && !html.contains("channel"), "{typed}: {html}");
        }
    }
}
