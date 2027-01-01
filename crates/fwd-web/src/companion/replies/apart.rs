//! What the page keeps of the person's answers whose box it does not have ([`Replies::apart`]), under the
//! page's title.

use super::{KeptApart, Replies, SentReply};
use crate::companion::answer::send;
use crate::companion::this_page::OpenLink;
use crate::companion::Connected;
use crate::{fmt, route};
use ankurah::EntityId;
use fwd_core::session_view::Document;
use leptos::prelude::*;

/// What is kept here whose box the page does not have, under its title, so that the person sees each, with
/// its words, and decides what becomes of it.
#[component]
pub fn RepliesApart(doc: Signal<Option<Document>>) -> impl IntoView {
    let replies = expect_context::<RwSignal<Replies>>();
    let apart = Memo::new(move |_| {
        let page = route::session_page();
        let open = page.as_ref().map_or(&[][..], |page| page.open());
        doc.with(|d| replies.with(|r| r.apart(d.as_ref(), open)))
    });
    move || {
        (!apart.with(Vec::is_empty)).then(|| {
            view! {
                <section class="replies-apart" role="status">
                    <For each=move || apart.get() key=|apart| *apart children=move |apart| match apart {
                        KeptApart::Typed(question) => view! { <TypedApart question=question/> }.into_any(),
                        KeptApart::Sent(reply) => view! { <ReplyApart reply=reply/> }.into_any(),
                    }/>
                </section>
            }
        })
    }
}

/// The reply `reply`, apart from its box: that it is being sent or why the daemon has not confirmed it, and
/// the person's three choices: to send it again, once they have looked at the question's thread; to copy
/// it, as before a reload of the page, which drops it; or to dismiss it.
#[component]
fn ReplyApart(reply: SentReply) -> impl IntoView {
    let replies = expect_context::<RwSignal<Replies>>();
    let Connected(connected) = expect_context::<Connected>();
    // Nothing once the reply is gone, confirmed or dismissed.
    let shown = Memo::new(move |_| {
        replies.with(|r| {
            let reply = r.get(reply)?;
            let why = reply.ended.as_ref().map(|why| format!("{why:#}"));
            Some((reply.title.clone(), reply.words.clone(), why))
        })
    });
    move || {
        shown.get().map(|(title, words, why)| {
            let sending = why.is_none();
            let again = {
                let (title, words) = (title.clone(), words.clone());
                move |_| send(replies, reply, title.clone(), words.clone())
            };
            let became = match why {
                Some(why) => view! { <p class="error">{why}</p> }.into_any(),
                None => view! { <p class="muted">"being sent…"</p> }.into_any(),
            };
            let choices = view! {
                <button type="button" class="btn primary" disabled=move || sending || !connected.get() on:click=again>
                    "Send again"
                </button>
                <CopyWords words=words.clone()/>
                <button type="button" class="btn subtle" disabled=sending
                    on:click=move |_| replies.update(|r| r.dismiss(KeptApart::Sent(reply)))>
                    "Dismiss"
                </button>
            };
            apart_article(title, became, words, choices.into_any(), reply.opened())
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
            apart_article(title, became.into_any(), words, choices.into_any(), question)
        })
    }
}

/// The button that copies `words`, which stand apart.
#[component]
fn CopyWords(words: String) -> impl IntoView {
    let (copy, outcome) = fmt::copying(words);
    view! { <button type="button" class="btn" on:click=copy>"Copy" {outcome}</button> }
}

/// Something that stands apart: the title of the question it answers, what became of it, its words, the
/// person's `choices`, and "open", which opens `thing`.
fn apart_article(title: String, became: AnyView, words: String, choices: AnyView, thing: EntityId) -> impl IntoView {
    view! {
        <article class="reply-apart">
            <p>"Your answer to " <q>{title}</q></p>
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
    use anyhow::anyhow;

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

    /// A reply that the daemon has not confirmed offers, in this order, to send it again, to copy it and to
    /// dismiss it, and then "open".
    #[test]
    fn a_reply_set_apart_offers_to_send_it_again_to_copy_it_and_to_dismiss_it() {
        let html = Owner::new().with(|| {
            let (mut replies, reply) = (Replies::default(), SentReply::from_row(id(1)));
            replies.start(reply, "Which shelf takes the atlas?".into(), "The bottom one.".into());
            replies.end(reply, Err(anyhow!("it may or may not have reached the daemon")));
            provide_context(RwSignal::new(replies));
            provide_context(Connected(Signal::stored(true)));
            provide_context(page());
            view! { <ReplyApart reply=reply/> }.to_html()
        });
        let at = |said: &str| html.find(said).unwrap_or_else(|| panic!("no `{said}`: {html}"));
        let order = ["The bottom one.", ">Send again", ">Copy", ">Dismiss", ">open<"].map(at);
        assert!(order.is_sorted(), "{html}");
    }
}
