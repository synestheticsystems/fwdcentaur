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

/// What is written in a comment box, and what became of a comment sent from it.
#[derive(Clone, Copy)]
struct Written {
    text: RwSignal<String>,
    /// Why the write failed of a comment that the box held again as it did.
    error: RwSignal<Option<Reason>>,
    unsent: Apart,
}

impl Written {
    fn new() -> Written {
        Written { text: RwSignal::new(String::new()), error: RwSignal::new(None), unsent: Apart::new() }
    }

    /// The box `id`, which sends `comment`, for the page that keeps it.
    fn reply_box(self, id: String, comment: String) -> ReplyBox {
        let Written { text, error, unsent } = self;
        let words = comment.clone();
        let holds = Arc::new(move || text.try_with(|held| held.trim() == words) == Some(true));
        ReplyBox { id, holds, empty: Arc::new(move || unsent.take_out(text, error, &comment)) }
    }

    /// Sends `comment`, taken out of the box, as `me`'s beneath `to` by `send_comment`, and tells the `page` that
    /// keeps it, where one does, how it ended, with the box it is sent from. The view may be gone by then, with
    /// the box and all that was made for it: nothing after the write may ask it for more than it may still have.
    async fn send(
        self,
        me: EntityId,
        (to, send_comment): (EntityId, Sender),
        comment: String,
        page: Option<(ReplyKeeper, ReplyBox)>,
    ) {
        let outcome = send_comment(me, to, comment.clone()).await.map(drop);
        match &outcome {
            Ok(()) => session::wrote(me),
            // One set beside the box has its reason there, and what the box says is of the text it holds.
            Err(why) => {
                if let Some(why) = self.unsent.put_back(Some(self.text), comment.clone(), why.to_string()) {
                    self.error.try_set(Some(Reason::of(comment.clone(), why)));
                }
            }
        }
        if let Some((keeper, sent_from)) = page {
            let words = comment.clone();
            if keeper.tell(ReplyEnded { to, words, outcome, send: send_comment, sent_from }) {
                self.unsent.leave_to_page(self.error, &comment);
            }
        }
    }
}

#[component]
pub fn CommentBox(about: Subject) -> impl IntoView {
    let written = Written::new();
    let Written { text, error, unsent } = written;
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
        let page = keeper.map(|keeper| {
            keeper.starts(to, comment.clone());
            (keeper, written.reply_box(box_id.get_value(), comment.clone()))
        });
        spawn_local(written.send(me, (to, send_comment), comment, page));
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

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::anyhow;
    use futures::channel::oneshot;
    use futures::FutureExt;
    use std::sync::Mutex;

    /// A comment is on its way as the person leaves the page, and its write fails then: nothing stops, whether the
    /// view is gone with the page that keeps its replies, or alone. That page is told how it ended, with the box it
    /// was sent from, which no longer holds it.
    #[test]
    fn a_comment_whose_view_is_gone_as_its_write_ends_stops_nothing() {
        static UNDER_WAY: Mutex<Option<oneshot::Sender<anyhow::Error>>> = Mutex::new(None);
        fn send_comment(_: EntityId, _: EntityId, _: String) -> Sending {
            let (end, ended) = oneshot::channel();
            *UNDER_WAY.lock().unwrap() = Some(end);
            Box::pin(async { Err(ended.await.unwrap()) })
        }
        let task = EntityId::from_bytes([1; 32]);
        for page_stands in [true, false] {
            let (page, told) = (Owner::new(), Arc::new(Mutex::new(Vec::new())));
            let keeper = page.with(|| {
                let told = told.clone();
                let tell = move |ended: ReplyEnded| {
                    let ReplyEnded { words, sent_from, .. } = ended;
                    told.lock().unwrap().push((words, sent_from.id, (sent_from.holds)()));
                    true
                };
                ReplyKeeper::new(|_, _| (), tell, |_, _| false, |_| ().into_any())
            });
            let view = page.with(Owner::new);
            let sent = view.with(|| {
                let written = Written::new();
                let sent_from = written.reply_box("the box".into(), "Ship it.".into());
                written.send(task, (task, send_comment), "Ship it.".into(), Some((keeper, sent_from)))
            });
            let mut sent = Box::pin(sent);
            assert!(sent.as_mut().now_or_never().is_none(), "it has ended");

            if page_stands {
                view.cleanup()
            } else {
                page.cleanup()
            }
            UNDER_WAY.lock().unwrap().take().unwrap().send(anyhow!("lost")).unwrap();
            assert!(sent.now_or_never().is_some(), "it has not ended");
            let heard = if page_stands { vec![("Ship it.".into(), "the box".into(), false)] } else { vec![] };
            assert_eq!(*told.lock().unwrap(), heard);
        }
    }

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
