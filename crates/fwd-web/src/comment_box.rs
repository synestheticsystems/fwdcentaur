//! The box beneath a panel's thread (a task's on the Tasks page, a decision's on the Decisions
//! page) that comments on the thing the panel shows, so a comment needs no row chosen first.
//! Enter sends, Shift+Enter starts a new line, as in every box on the page that sends something;
//! an `@` opens the mention search (`mentions.rs`). A page that keeps the replies sent from a thread is told
//! of these as well (`thread::OnReplyEnded`).

use crate::mentions::{MentionList, Mentions};
use crate::session::{self, graph};
use crate::thread::unsent::Apart;
use crate::thread::{OnReplyEnded, ReplyEnded, Sender, Sending};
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
    let error = RwSignal::new(None::<String>);
    let unsent = Apart::new();
    let field = NodeRef::<leptos::html::Textarea>::new();
    let mentions = Mentions::new(field);
    let reply_ended = OnReplyEnded::given();
    let send = move || {
        let comment = text.get_untracked().trim().to_string();
        let Some(me) = session::me().filter(|_| !comment.is_empty()) else { return };
        text.set(String::new());
        spawn_local(async move {
            let (to, send) = about.sends_to();
            let outcome = send(me, to, comment.clone()).await.map(drop);
            let reason = outcome.as_ref().err().map(ToString::to_string);
            match reason.clone() {
                None => {
                    session::wrote(me);
                    error.set(None);
                }
                Some(reason) => error.set(unsent.put_back(Some(text), comment.clone(), reason)),
            }
            if let Some(ended) = reply_ended {
                let words = comment.clone();
                let empty_box = Arc::new(move || {
                    if unsent.take_out(text, &words) || error.try_get_untracked().flatten() == reason {
                        error.try_set(None);
                    }
                });
                ended.tell(ReplyEnded { to, words: comment, outcome, send, empty_box });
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
                <button class="btn primary" on:click=move |_| send()>"Comment"</button>
                {move || error.get().map(|e| view! { <span class="error">{e}</span> })}
            </div>
            {unsent.view()}
        </div>
    }
}
