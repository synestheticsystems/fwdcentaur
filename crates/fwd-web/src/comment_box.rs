//! The box beneath a panel's thread (a task's on the Tasks page, a decision's on the Decisions
//! page) that comments on the thing the panel shows, so a comment needs no row chosen first.
//! Enter sends, Shift+Enter starts a new line, as in every box on the page that sends something;
//! an `@` opens the mention search (`mentions.rs`). A page that keeps the replies sent from a thread is told
//! of these as well (`thread::ReplyKeeper`).

use crate::mentions::{MentionList, Mentions};
use crate::session::{self, graph};
use crate::thread::unsent::{Apart, Reason};
use crate::thread::{ReplyBox, ReplyEnded, ReplyKeeper, Sender, Sending, SENT_ALREADY};
use crate::{decision_row, keys};
use ankurah::EntityId;
use fwd_core::model::MessagePriority;
use fwd_core::ops::{self, MessageContext};
use leptos::prelude::*;
use std::sync::Arc;
use wasm_bindgen_futures::spawn_local;

/// What a comment box comments on.
#[derive(Clone, Copy)]
pub enum Subject {
    Task(EntityId),
    Decision(EntityId),
}

impl Subject {
    /// What is commented on, and what posts a comment on it once the daemon has it.
    fn sends_to(self) -> (EntityId, Sender) {
        match self {
            Subject::Task(id) => (id, send_task_comment),
            Subject::Decision(id) => (id, decision_row::send_comment),
        }
    }

    fn placeholder(self) -> &'static str {
        match self {
            Subject::Task(_) => "comment on this task: Enter sends, Shift+Enter starts a new line",
            Subject::Decision(_) => "comment on this decision: Enter sends, Shift+Enter starts a new line",
        }
    }
}

/// Posts `text` as `me`'s comment on `task`, once the daemon has it.
fn send_task_comment(me: EntityId, task: EntityId, text: String) -> Sending {
    Box::pin(async move {
        let mc = MessageContext { task_id: Some(task), ..Default::default() };
        session::while_writing(ops::post_message(&graph(), me, &text, MessagePriority::Next, mc)).await
    })
}

#[component]
pub fn CommentBox(about: Subject) -> impl IntoView {
    let text = RwSignal::new(String::new());
    let error = RwSignal::new(None::<Reason>);
    let unsent = Apart::new();
    let field = NodeRef::<leptos::html::Textarea>::new();
    let mentions = Mentions::new(field);
    let keeper = ReplyKeeper::given();
    let (to, send_comment) = about.sends_to();
    let box_id = StoredValue::new(format!("comment-on-{}", to.to_base64()));
    let why_failed = Memo::new(move |_| error.with(|reason| text.with(|held| reason.as_ref()?.said_over(held))));
    // Words that are being sent already stay in the box.
    let sent_already =
        Memo::new(move |_| keeper.is_some_and(|keeper| text.with(|written| keeper.is_sending(to, written))));
    let send = move || {
        let comment = text.get_untracked().trim().to_string();
        let Some(me) = session::me().filter(|_| !comment.is_empty() && !sent_already.get_untracked()) else { return };
        text.set(String::new());
        error.set(None);
        if let Some(keeper) = keeper {
            keeper.starts(to, comment.clone());
        }
        spawn_local(async move {
            let outcome = send_comment(me, to, comment.clone()).await.map(drop);
            match &outcome {
                Ok(()) => session::wrote(me),
                // One set beside the box has its reason there, and what the box says is of the text it holds.
                Err(why) => {
                    if let Some(why) = unsent.put_back(Some(text), comment.clone(), why.to_string()) {
                        error.set(Some(Reason::of(comment.clone(), why)));
                    }
                }
            }
            if let Some(keeper) = keeper {
                let sent_from = reply_box(box_id.get_value(), text, error, unsent, comment.clone());
                let words = comment.clone();
                if keeper.tell(ReplyEnded { to, words, outcome, send: send_comment, sent_from }) {
                    unsent.leave_to_page(error, &comment);
                }
            }
        });
    };
    view! {
        <div class="reply-box">
            <textarea placeholder=about.placeholder() node_ref=field
                prop:value=move || text.get()
                on:input=move |ev| {
                    text.set(event_target_value(&ev));
                    mentions.typed();
                }
                on:keyup=move |_| mentions.moved()
                on:click=move |_| mentions.moved()
                on:blur=move |_| mentions.left()
                on:keydown=move |ev| {
                    if mentions.key(&ev, &text.get_untracked(), |t| text.set(t)) {
                        return;
                    }
                    if keys::is_send(&ev) {
                        ev.prevent_default();
                        send();
                    }
                }></textarea>
            <MentionList mentions=mentions text=text.into() write=Callback::new(move |t| text.set(t))/>
            <div class="actions">
                <button class="btn primary" disabled=move || sent_already.get()
                    title=move || sent_already.get().then_some(SENT_ALREADY) on:click=move |_| send()>
                    "Comment"
                </button>
                {move || why_failed.get().map(|why| view! { <span class="error">{why}</span> })}
            </div>
            {unsent.view()}
            {keeper.map(|keeper| keeper.beside(box_id.get_value()))}
        </div>
    }
}

/// The comment box `id`, which sent `comment`, for the page that keeps it: what it holds is `text`, what it says
/// of that `error`, and what stands beside it `unsent`.
fn reply_box(
    id: String,
    text: RwSignal<String>,
    error: RwSignal<Option<Reason>>,
    unsent: Apart,
    comment: String,
) -> ReplyBox {
    let words = comment.clone();
    let holds = Arc::new(move || text.try_with(|held| held.trim() == words) == Some(true));
    ReplyBox { id, holds, empty: Arc::new(move || unsent.take_out(text, error, &comment)) }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What stands in the box beneath a task is being sent from elsewhere on the page: "Comment" is held, and says
    /// why. It is free while no such comment is being sent, and on a page that keeps none.
    #[test]
    fn a_comment_that_is_being_sent_already_is_not_sent_from_its_box() {
        let task = EntityId::from_bytes([1; 32]);
        for sending in [Some(true), Some(false), None] {
            let html = Owner::new().with(|| {
                if let Some(sending) = sending {
                    provide_context(ReplyKeeper::new(
                        |_, _| (),
                        |_| false,
                        move |to, _| to == task && sending,
                        |_| ().into_any(),
                    ));
                }
                view! { <CommentBox about=Subject::Task(task)/> }.to_html()
            });
            let button = html.split("<button").find(|button| button.contains("Comment")).expect("the button");
            let held = sending == Some(true);
            assert_eq!((button.contains(" disabled"), button.contains(SENT_ALREADY)), (held, held), "{button}");
        }
    }
}
