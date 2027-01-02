//! What the person wrote from this page that is out of sight and not with the daemon, under the page's
//! title: what the page keeps of their answers whose box it does not have ([`Replies::apart`]), and a line
//! for each thing closed over words that were typed in the panel and not sent, which stay in the panel
//! ([`Panel::closed_over_words`]). And what stands beside the Answer of a question
//! ([`Replies::beside_answer`]), with the same choices.

use super::{KeptApart, NamedBy, Replies, SentReply};
use crate::companion::answer::{send_again, StillSending};
use crate::companion::overlay::{ClosedOverWords, Panel};
use crate::companion::this_page::OpenLink;
use crate::companion::Connected;
use crate::{fmt, route, session};
use ankurah::EntityId;
use fwd_core::session_view::Document;
use leptos::prelude::*;

/// What is kept here whose box the page does not have, under its title, so that the person sees each, with
/// its words, and decides what becomes of it; then what was typed in the panel and not sent, which they
/// would find only by opening the same thing again.
#[component]
pub fn RepliesApart(doc: Signal<Option<Document>>, panel: Panel) -> impl IntoView {
    let replies = expect_context::<RwSignal<Replies>>();
    let apart = Memo::new(move |_| {
        let page = route::session_page();
        let open = page.as_ref().map_or(&[][..], |page| page.open());
        doc.with(|d| replies.with(|r| r.apart(d.as_ref(), open)))
    });
    let closed = Memo::new(move |_| panel.closed_over_words());
    let any = Memo::new(move |_| !apart.with(Vec::is_empty) || !closed.with(Vec::is_empty));
    move || {
        any.get().then(|| {
            view! {
                <section class="replies-apart" role="status">
                    <For each=move || apart.get() key=|apart| *apart children=move |apart| match apart {
                        KeptApart::Typed(question) => view! { <TypedApart question=question/> }.into_any(),
                        KeptApart::Sent(reply) => view! { <ReplyApart reply=reply writing=is_writing()/> }.into_any(),
                    }/>
                    <For each=move || closed.get() key=|closed| closed.thing children=|closed| {
                        view! { <TypedInPanel closed=closed/> }
                    }/>
                </section>
            }
        })
    }
}

/// The replies that stand beside the Answer of `question`.
#[component]
pub fn RepliesBesideAnswer(question: EntityId) -> impl IntoView {
    let replies = expect_context::<RwSignal<Replies>>();
    let beside = Memo::new(move |_| replies.with(|r| r.beside_answer(question)));
    view! {
        <For each=move || beside.get() key=|reply| *reply children=|reply| {
            view! { <ReplyBesideBox reply=reply writing=is_writing()/> }
        }/>
    }
}

/// Whether a write of the page is under way.
pub(super) fn is_writing() -> Signal<bool> {
    Signal::derive(|| session::writes_under_way().get() > 0)
}

/// The reply `reply`, apart from its box ([`kept_reply`]).
#[component]
fn ReplyApart(reply: SentReply, writing: Signal<bool>) -> impl IntoView {
    kept_reply(reply, writing, move |named, became, words, choices| {
        apart_article(named, became, words, choices, reply.opened()).into_any()
    })
}

/// The reply `reply`, beside the box it was sent from ([`kept_reply`]): the Answer of its question, whose row names
/// that and has its "open", or a box of the thing open in the panel, or above what that shows where the box is not
/// drawn.
#[component]
pub(super) fn ReplyBesideBox(reply: SentReply, writing: Signal<bool>) -> impl IntoView {
    kept_reply(reply, writing, |_, became, words, choices| {
        view! {
            <article class="reply-apart reply-beside" role="status">
                {became}
                <p class="reply-apart-words">{words}</p>
                <div class="record-footer">
                    <span class="reply-apart-actions">{choices}</span>
                </div>
            </article>
        }
        .into_any()
    })
}

/// What `draw` makes of the reply `reply`, which is kept: of what it is named by, that it is being sent or why
/// the daemon has not confirmed it, its words, and the person's three choices: to send it again, once they have
/// looked at the thread it was sent to; to copy it, as before a reload of the page, which drops it; or to
/// dismiss it. It is not sent again while a write of the page is under way, which `writing` says
/// ([`StillSending`]).
fn kept_reply(
    reply: SentReply,
    writing: Signal<bool>,
    draw: impl Fn(NamedBy, AnyView, String, AnyView) -> AnyView + Send + 'static,
) -> impl IntoView {
    let replies = expect_context::<RwSignal<Replies>>();
    let Connected(connected) = expect_context::<Connected>();
    // Nothing once the reply is gone, confirmed or dismissed.
    let shown = Memo::new(move |_| {
        replies.with(|r| {
            let reply = r.get(reply)?;
            Some((reply.named.clone(), reply.words.clone(), reply.why_unconfirmed()))
        })
    });
    // The button is held, and says why, for as long as `send_again` would refuse.
    let send_it_again = move |_| {
        if let Err(why) = send_again(replies, reply) {
            tracing::warn!("a reply was not sent again: {why}");
        }
    };
    move || {
        shown.get().map(|(named, words, why)| {
            let sending = why.is_none();
            let became = match why {
                Some(why) => view! { <p class="error">{why}</p> }.into_any(),
                None => view! { <p class="muted">"being sent…"</p> }.into_any(),
            };
            let choices = view! {
                <button type="button" class="btn primary"
                    disabled=move || sending || writing.get() || !connected.get()
                    title=move || writing.get().then(|| StillSending.to_string())
                    on:click=send_it_again>
                    "Send again"
                </button>
                <CopyWords words=words.clone()/>
                <button type="button" class="btn subtle" disabled=sending
                    on:click=move |_| replies.update(|r| r.dismiss(KeptApart::Sent(reply)))>
                    "Dismiss"
                </button>
            };
            draw(named, became, words, choices.into_any())
        })
    }
}

/// What was typed in the Answer of `question`, apart from it: that it was not sent, and the person's two
/// choices, to copy it or to dismiss it. Whatever became of the question, its thread takes a reply.
#[component]
fn TypedApart(question: EntityId) -> impl IntoView {
    let replies = expect_context::<RwSignal<Replies>>();
    // Nothing once it is dismissed.
    let shown = Memo::new(move |_| {
        replies.with(|r| r.typed.get(&question).map(|typed| (typed.title.clone(), typed.words.clone())))
    });
    move || {
        shown.get().map(|(title, words)| {
            let became = view! { <p class="muted">"You typed this and did not send it."</p> };
            let choices = view! {
                <CopyWords words=words.clone()/>
                <button type="button" class="btn subtle"
                    on:click=move |_| replies.update(|r| r.dismiss(KeptApart::Typed(question)))>
                    "Dismiss"
                </button>
            };
            apart_article(NamedBy::Answered(title), became.into_any(), words, choices.into_any(), question)
        })
    }
}

/// The line for a thing in the panel that is closed over words the person typed there, with "open", which
/// shows them where they were left.
#[component]
fn TypedInPanel(closed: ClosedOverWords) -> impl IntoView {
    view! {
        <article class="reply-apart typed-in-panel">
            <p>{typed_in_panel(&closed.name)}</p>
            <OpenLink thing=closed.thing/>
        </article>
    }
}

/// What the page says of words that stand in the thing that a sentence calls `name`. Not that they were not
/// sent: a form keeps the reason of a move, or the text of an edit, that was sent and not confirmed.
fn typed_in_panel(name: &str) -> String {
    format!("What you typed in {name} is still there.")
}

/// The button that copies `words`, which stand apart.
#[component]
fn CopyWords(words: String) -> impl IntoView {
    let (copy, outcome) = fmt::copying(words);
    view! { <button type="button" class="btn" on:click=copy>"Copy" {outcome}</button> }
}

/// Something that stands apart: what it is named by, what became of it, its words, the
/// person's `choices`, and "open", which opens `thing`.
fn apart_article(named: NamedBy, became: AnyView, words: String, choices: AnyView, thing: EntityId) -> impl IntoView {
    let named = match named {
        NamedBy::Answered(title) => view! { <p>"Your answer to " <q>{title}</q></p> }.into_any(),
        NamedBy::Opened(name) => view! { <p>{format!("Your reply in {name}")}</p> }.into_any(),
    };
    view! {
        <article class="reply-apart">
            {named}
            {became}
            <p class="reply-apart-words">{words}</p>
            <div class="record-footer reply-apart-footer">
                <span class="reply-apart-actions">{choices}</span>
                <OpenLink thing=thing/>
            </div>
        </article>
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::companion::this_page::tests::{id, page};
    use crate::session::{counted_as_writing, PageWrites};
    use anyhow::anyhow;
    use futures::channel::oneshot;
    use futures::FutureExt;

    /// What stands apart as typed says so, with its question, its words, the ways to copy and to dismiss
    /// them, and "open"; it cannot be sent from there.
    #[test]
    fn what_was_typed_says_that_it_was_not_sent_and_offers_to_copy_it_dismiss_it_and_open_its_question() {
        let html = Owner::new().with(|| {
            let mut replies = Replies::default();
            replies.type_answer(id(1), "Which shelf takes the atlas?".into(), "The bottom one.".into());
            provide_context(RwSignal::new(replies));
            provide_context(page());
            view! { <TypedApart question=id(1)/> }.to_html()
        });
        for said in [
            "Which shelf takes the atlas?",
            "You typed this and did not send it.",
            "The bottom one.",
            ">Copy",
            ">Dismiss<",
            ">open<",
        ] {
            assert!(html.contains(said), "no `{said}`: {html}");
        }
        assert!(!html.contains("Send"), "{html}");
    }

    /// An answer to a question is named by the question, and a comment on a task by the task it was sent in, whose
    /// name stands in its quotation marks already.
    #[test]
    fn what_stands_apart_is_named_by_what_it_answers_or_by_what_it_was_sent_in() {
        let named = |named| {
            let drawn = move || apart_article(named, ().into_any(), "Yes.".into(), ().into_any(), id(1)).to_html();
            Owner::new().with(|| {
                provide_context(page());
                drawn()
            })
        };
        let answer = named(NamedBy::Answered("Which shelf takes the atlas?".into()));
        assert!(answer.contains(">Your answer to <q>Which shelf takes the atlas?</q><"), "{answer}");
        let comment = named(NamedBy::Opened("“Ship it” in beta".into()));
        assert!(comment.contains(">Your reply in “Ship it” in beta<"), "{comment}");
    }

    /// A task closed over words: the line says that they are still there and leads to the task, and says nothing
    /// of whether they were sent.
    #[test]
    fn a_thing_closed_over_words_has_one_line_that_says_so_and_opens_it() {
        assert_eq!(typed_in_panel("“Ship it” in beta"), "What you typed in “Ship it” in beta is still there.");
        let html = Owner::new().with(|| {
            provide_context(page());
            let closed = ClosedOverWords { thing: id(1), name: "“Ship it”".into() };
            view! { <TypedInPanel closed=closed/> }.to_html()
        });
        assert!(html.contains(">What you typed in “Ship it” is still there.<"), "{html}");
        let to = format!("href=\"{}\"", page().link_to(id(1)));
        assert!(html.contains(&to) && html.contains(">open<") && !html.contains("<button"), "{html}");
    }

    /// What the page draws of an answer that the daemon has not confirmed, while a write of the page is under way
    /// or while none is.
    fn unconfirmed(writing: bool) -> String {
        Owner::new().with(|| {
            let mut replies = Replies::default();
            let reply = replies.start(id(1), "Which shelf takes the atlas?".into(), "The bottom one.".into()).unwrap();
            let of_the_library = anyhow!("retrieval error: Request error: Internal channel closed");
            replies.end(reply, Err(of_the_library.context("it may or may not have reached the daemon")));
            provide_context(RwSignal::new(replies));
            provide_context(Connected(Signal::stored(true)));
            provide_context(page());
            view! { <ReplyApart reply=reply writing=Signal::stored(writing)/> }.to_html()
        })
    }

    /// A reply that the daemon has not confirmed says why, in the page's sentence without the library's words
    /// beneath it, and offers, in this order, to send it again, to copy it and to dismiss it, and then "open".
    #[test]
    fn a_reply_set_apart_says_why_and_offers_to_send_it_again_to_copy_it_and_to_dismiss_it() {
        let html = unconfirmed(false);
        let at = |said: &str| html.find(said).unwrap_or_else(|| panic!("no `{said}`: {html}"));
        let why = ">it may or may not have reached the daemon<";
        let order = [why, "The bottom one.", ">Send again", ">Copy", ">Dismiss", ">open<"].map(at);
        assert!(order.is_sorted(), "{html}");
    }

    /// Beside an Answer that holds other words, a reply says why it was not sent, with its words and the same
    /// three choices; the Answer's own line names the question and opens it.
    #[test]
    fn a_reply_beside_an_answer_has_its_reason_its_words_and_the_same_choices() {
        let _writes = PageWrites::hold();
        let html = Owner::new().with(|| {
            let mut replies = Replies::default();
            let reply = replies.start(id(1), "Which shelf takes the atlas?".into(), "The bottom one.".into()).unwrap();
            replies.type_answer(id(1), "Which shelf takes the atlas?".into(), "The top one.".into());
            replies.end(reply, Err(anyhow!("nothing was sent")));
            provide_context(RwSignal::new(replies));
            provide_context(Connected(Signal::stored(true)));
            view! { <RepliesBesideAnswer question=id(1)/> }.to_html()
        });
        let at = |said: &str| html.find(said).unwrap_or_else(|| panic!("no `{said}`: {html}"));
        let order = ["nothing was sent", "The bottom one.", ">Send again", ">Copy", ">Dismiss"].map(at);
        assert!(order.is_sorted(), "{html}");
        assert!(!html.contains("The top one.") && !html.contains("atlas") && !html.contains(">open<"), "{html}");
    }

    /// "Send again" reads the message it answers, and then writes: the page is writing from the press until the
    /// write has ended, the read included, and not before or after. What stands apart asks the page's one count,
    /// whichever view made the write.
    #[test]
    fn the_page_is_writing_from_the_read_before_a_reply_is_written_until_the_write_has_ended() {
        let _writes = PageWrites::hold();
        Owner::new().with(|| {
            let writing = is_writing();
            let (read, is_read) = oneshot::channel::<()>();
            let (write, is_written) = oneshot::channel::<()>();
            let mut sending = Box::pin(counted_as_writing(async {
                is_read.await?;
                counted_as_writing(async { Ok(is_written.await?) }).await
            }));
            assert!(!writing.get(), "before");
            assert!(sending.as_mut().now_or_never().is_none() && writing.get(), "during the read");
            read.send(()).unwrap();
            assert!(sending.as_mut().now_or_never().is_none() && writing.get(), "during the write");
            write.send(()).unwrap();
            assert!(sending.now_or_never().is_some_and(|ended| ended.is_ok()) && !writing.get(), "after");
        });
    }

    /// The person sends a reply from the box that has its words back, and closes the panel at once: where the
    /// reply stands apart, "Send again" is held until that write is over, and says why. It is free then, where
    /// the reply stands apart yet.
    #[test]
    fn a_reply_is_not_sent_again_while_a_write_is_under_way() {
        for writing in [true, false] {
            let html = unconfirmed(writing);
            let button = html.split("<button").find(|button| button.contains("Send again")).expect("the button");
            assert_eq!(button.contains(" disabled"), writing, "{button}");
            assert_eq!(button.contains(&StillSending.to_string()), writing, "{button}");
        }
    }
}
