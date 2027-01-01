//! The box beneath a panel's thread (a task's on the Tasks page, a decision's on the Decisions
//! page) that comments on the thing the panel shows, so a comment needs no row chosen first.
//! Enter sends, Shift+Enter starts a new line, as in every box on the page that sends something;
//! an `@` opens the mention search (`mentions.rs`). A page that keeps the replies sent from a thread is
//! told of these comments as well (`thread::ReplyKeeper`).

use crate::mentions::{MentionList, Mentions};
use crate::session::{self, graph};
use crate::thread::unsent::{Apart, Reason};
use crate::thread::{ReplyBox, ReplyEnded, ReplyKeeper, Sender, Sending, SENT_ALREADY};
use crate::{decision_row, keys};
use ankurah::EntityId;
use fwd_core::model::MessagePriority;
use fwd_core::ops::{self, MessageContext};
use leptos::prelude::*;
use leptos::task::spawn_local;
use std::sync::Arc;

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
        let mc = comment_on_task(task);
        session::while_writing(ops::post_message(&graph(), me, &text, MessagePriority::Next, mc)).await
    })
}

/// What a comment on `task` is on, as its message says it.
pub fn comment_on_task(task: EntityId) -> MessageContext {
    MessageContext { task_id: Some(task), ..Default::default() }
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

    /// Whether what is written in the box, beneath `to`, is a comment that is being sent already, which the page
    /// that keeps it says.
    fn is_sent_already(self, to: EntityId, keeper: Option<ReplyKeeper>) -> bool {
        keeper.is_some_and(|keeper| self.text.with(|written| keeper.is_sending(to, written)))
    }

    /// Takes what is written out of the box `id` and sends it as `me`'s beneath `to` by `send_comment`; the page that
    /// keeps it hears of it first, so that no other box sends it meanwhile. Blanks are not sent, nor are words that
    /// are being sent already, which stay in the box.
    fn send_written(
        self,
        id: String,
        me: EntityId,
        (to, send_comment): (EntityId, Sender),
        keeper: Option<ReplyKeeper>,
    ) {
        let comment = self.text.get_untracked().trim().to_string();
        if comment.is_empty() || untrack(|| self.is_sent_already(to, keeper)) {
            return;
        }
        self.text.set(String::new());
        self.error.set(None);
        let page = keeper.map(|keeper| {
            keeper.starts(to, comment.clone());
            (keeper, self.box_for_page(id, comment.clone()))
        });
        spawn_local(self.send(me, (to, send_comment), comment, page));
    }

    /// The box `id`, which sends `comment`, for the page that keeps it.
    fn box_for_page(self, id: String, comment: String) -> ReplyBox {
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
    let sends_to = about.sends_to();
    let box_id = StoredValue::new(format!("comment-on-{}", sends_to.0.to_base64()));
    let why_failed = Memo::new(move |_| error.with(|reason| text.with(|held| reason.as_ref()?.said_over(held))));
    let sent_already = Memo::new(move |_| written.is_sent_already(sends_to.0, keeper));
    let send = move || {
        if let Some(me) = session::me() {
            written.send_written(box_id.get_value(), me, sends_to, keeper);
        }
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
            {keeper.map(|keeper| keeper.replies_beside_box(box_id.get_value()))}
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use any_spawner::Executor;
    use anyhow::anyhow;
    use futures::channel::oneshot;
    use futures::FutureExt;
    use std::sync::Mutex;

    /// The box beneath a task comments on the task, and that beneath a ruling on the ruling, each by what posts a
    /// comment on a thing of its kind.
    #[test]
    fn a_comment_goes_to_what_its_box_stands_beneath_as_a_comment_on_a_thing_of_that_kind() {
        let [task, ruling] = [1, 2].map(|n| EntityId::from_bytes([n; 32]));
        let senders: [(Subject, EntityId, Sender); 2] = [
            (Subject::Task(task), task, send_task_comment),
            (Subject::Decision(ruling), ruling, decision_row::send_comment),
        ];
        for (about, thing, sender) in senders {
            let (to, sends_by) = about.sends_to();
            assert!(to == thing && std::ptr::fn_addr_eq(sends_by, sender), "{}", about.placeholder());
        }
    }

    /// "Ship it." is written in the box beneath a task and sent: the page that keeps the replies hears of it before
    /// it goes, once. Blanks are nothing to send, and a page that keeps none has its comments sent all the same.
    #[test]
    fn the_page_is_told_of_a_comment_before_its_box_sends_it() {
        static HAPPENED: Mutex<Vec<String>> = Mutex::new(Vec::new());
        fn send_comment(_: EntityId, _: EntityId, text: String) -> Sending {
            HAPPENED.lock().unwrap().push(format!("sent: {text}"));
            Box::pin(async { Err(anyhow!("refused")) })
        }
        let _ = Executor::init_futures_executor();
        let task = EntityId::from_bytes([1; 32]);
        for page_keeps_replies in [true, false] {
            let owner = Owner::new();
            owner.set();
            let written = Written::new();
            let started = move |to, words: String| {
                assert_eq!((to, written.text.get_untracked().as_str()), (task, ""), "it is in the box yet");
                HAPPENED.lock().unwrap().push(format!("told: {words}"));
            };
            let keeper = ReplyKeeper::new(started, |_| false, |_, _| false, |_| ().into_any());
            let happened = |text: &str| {
                written.text.set(text.into());
                written.send_written(
                    "box".into(),
                    task,
                    (task, send_comment),
                    Some(keeper).filter(|_| page_keeps_replies),
                );
                Executor::poll_local();
                std::mem::take(&mut *HAPPENED.lock().unwrap())
            };
            let sent = ["told: Ship it.", "sent: Ship it."];
            assert_eq!(happened(" Ship it.\n"), sent[usize::from(!page_keeps_replies)..]);
            assert!(happened(" \n").is_empty());
        }
    }

    /// The page is sending "Ship it." beneath the task from elsewhere, and the task's comment box has those words in
    /// it: neither Enter nor "Comment", which both send what is written by the one way, sends them, and they stay. Other
    /// words go meanwhile, as the same ones do beneath another task, and once the page is done with them.
    #[test]
    fn a_comment_box_does_not_send_words_that_are_being_sent_already_and_keeps_them() {
        static SENT: Mutex<Vec<String>> = Mutex::new(Vec::new());
        fn send_comment(_: EntityId, _: EntityId, text: String) -> Sending {
            SENT.lock().unwrap().push(text);
            Box::pin(std::future::pending())
        }
        let _ = Executor::init_futures_executor();
        let owner = Owner::new();
        owner.set();
        let [task, another] = [1, 2].map(|n| EntityId::from_bytes([n; 32]));
        let sending = RwSignal::new(Some("Ship it."));
        let is_sending = move |to, words: &str| to == task && sending.get() == Some(words);
        let keeper = ReplyKeeper::new(|_, _| (), |_| false, is_sending, |_| ().into_any());
        let written = Written::new();
        let send = |to, text: &str| {
            written.text.set(text.into());
            written.send_written("box".into(), task, (to, send_comment), Some(keeper));
            Executor::poll_local();
            (std::mem::take(&mut *SENT.lock().unwrap()), written.text.get())
        };
        let sent = |text: &str| (vec![text.to_string()], String::new());
        assert_eq!(send(task, " Ship it.\n"), (vec![], " Ship it.\n".into()));
        assert_eq!(send(task, "Not yet."), sent("Not yet."));
        assert_eq!(send(another, "Ship it."), sent("Ship it."));
        sending.set(None);
        assert_eq!(send(task, "Ship it."), sent("Ship it."));
    }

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
                let sent_from = written.box_for_page("the box".into(), "Ship it.".into());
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
