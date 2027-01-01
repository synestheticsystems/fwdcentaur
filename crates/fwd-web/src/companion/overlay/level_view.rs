//! One thing open in the panel over a companion view: its read, what is said where that failed or where
//! the page's own copy may be all it gives, and its drawing.

use super::failed_read::FailedRead;
use super::levels::PanelLevel;
use super::{thing, Panel};
use crate::app::ReloadPage;
use crate::companion::replies::Replies;
use crate::companion::Connected;
use crate::followed::Answer;
use crate::thread::unsent::UNSENT;
use crate::thread::ReplyEnded;
use crate::{empty, keys, message_row, session, store};
use ankurah::EntityId;
use leptos::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::spawn_local;

/// One thing open in the panel: read as it is mounted, for its name and its present id, and drawn once it
/// first shows, so that a page loaded with several things open draws the one it shows. A read that
/// failed is made again once the connection to the daemon is back, by mounting the thing anew; where the
/// level is held back, by words the person has not sent among others, it offers to reload the page
/// instead, as it does wherever nothing else would read it again.
#[component]
pub fn LevelView(panel: Panel, level: PanelLevel) -> impl IntoView {
    let Panel { levels, things, app_store, .. } = panel;
    spawn_local(async move {
        let thing = thing::read(level.thing).await;
        if levels.try_with_untracked(|levels| levels.mounted().contains(&level)) == Some(true) {
            things.try_update(|things| things.insert(level, thing));
        }
    });
    // The page keeps a reply that the connection left unconfirmed, for when the panel is closed over its box.
    let replies = expect_context::<RwSignal<Replies>>();
    provide_context(Callback::new(move |ended: ReplyEnded| {
        let title = untrack(|| message_row::title(ended.to));
        replies.try_update(|r| r.ended_in_panel(level.thing, title, ended));
    }));
    let thing = Memo::new(move |_| things.with(|things| things.get(&level).cloned()));
    let shows = Memo::new(move |_| panel.shown.get() == Some(level.thing));
    let drawn = Memo::new(move |was: Option<&bool>| was == Some(&true) || shows.get());
    // Drawn by the id it was opened by, which is the one it has once the address names it so.
    let to_draw = move || {
        let thing = thing.get()?.ok()?;
        (drawn.get() && thing.id == level.thing).then_some(thing)
    };
    // Whether the app's store is open for what is drawn; none where nothing is drawn from it.
    let store_opened = Memo::new(move |_| to_draw()?.model().map(|_| app_store.open()));
    let is_store_open = move || matches!(store_opened.get(), Some(Ok(())));
    let note = move || thing.get()?.ok()?.note();
    let content = move || {
        let Some(thing) = to_draw() else {
            let answer = match thing.get() {
                Some(Err(answer)) => answer,
                _ => Answer::Waiting,
            };
            // Why a read failed is said above.
            return (!matches!(answer, Answer::Failed(_)))
                .then(|| view! { <p class="empty">{empty::says_absent(None, &answer)}</p> }.into_any());
        };
        Some(match store_opened.get() {
            Some(Err(why)) => {
                view! { <p class="error">{format!("What fwd holds could not be opened: {why}")}</p> }.into_any()
            }
            Some(Ok(())) | None => thing.view(),
        })
    };
    let connected = expect_context::<Connected>().0;
    let failed_read = Memo::new(move |before: Option<&Option<FailedRead>>| match thing.get()? {
        Err(_) => panel.failed_reads.with(|failed| failed.get(&level).cloned()),
        Ok(_) => {
            let thing = to_draw()?;
            let model = thing.model().filter(|_| is_store_open())?;
            let why = store::read_failure(thing.id, model)?;
            Some(FailedRead::standing(why, connected.get(), before.and_then(Option::as_ref)))
        }
    });
    let lists_failure = Memo::new(move |_| is_store_open().then(store::standing_failure).flatten());
    Effect::new(move |was: Option<bool>| {
        let now = connected.get();
        if now && was == Some(false) && failed_read.with_untracked(Option::is_some) {
            levels.update(|levels| levels.mount_anew(level, session::write_under_way(), holds_words));
        }
        now
    });
    let unread = move || {
        let this = failed_read.get().map(|failed| failed.note(connected.get()));
        let says = this.or_else(|| Some(format!("Not all of this could be read: {}", lists_failure.get()?)))?;
        Some(view! {
            <p class="reading-note" role="status">
                {says}
                {move || connected.get().then(|| view! { " " <ReloadPage/> })}
            </p>
        })
    };
    view! {
        <div class="overlay-level" id=level.element_id() class:shown=move || shows.get()>
            {note}
            {unread}
            <UnconfirmedReply thing=level.thing/>
            {content}
        </div>
    }
}

/// What stands over the thread of `thing` while the page keeps a reply of the person's in it that the
/// daemon has not confirmed: the thread is read through this page's own store, which may hold the reply
/// though the daemon never had it. Reloading is offered once the daemon can answer, with what it costs:
/// the page's copy of the reply may be the only one.
#[component]
fn UnconfirmedReply(thing: EntityId) -> impl IntoView {
    let replies = expect_context::<RwSignal<Replies>>();
    let connected = expect_context::<Connected>().0;
    let stands = Memo::new(move |_| replies.with(|r| r.unconfirmed_in(thing)));
    move || {
        stands.get().then(|| {
            view! {
                <p class="reading-note" role="status">
                    "A reply you sent from here was not confirmed, so what stands below may be this page's own copy."
                    {move || connected.get().then(|| view! {
                        " A reload shows what fwd holds and drops what this page keeps: copy your reply first. "
                        <ReloadPage/>
                    })}
                </p>
            }
        })
    }
}

/// Whether `level` holds words the person typed and has not sent: a text box in it is not empty, or a text
/// whose write failed stands apart in it (`thread/unsent.rs`). The page is asked, so that a box of any
/// of the app's views counts without telling anyone.
pub fn holds_words(level: PanelLevel) -> bool {
    let Some(element) =
        web_sys::window().and_then(|w| w.document()).and_then(|d| d.get_element_by_id(&level.element_id()))
    else {
        return false;
    };
    if element.query_selector(&format!(".{UNSENT}")).ok().flatten().is_some() {
        return true;
    }
    let Ok(boxes) = element.query_selector_all("textarea, input") else { return false };
    (0..boxes.length()).filter_map(|at| boxes.item(at)).any(|text_box| {
        let written = match text_box.dyn_into::<web_sys::HtmlTextAreaElement>() {
            Ok(text_box) => text_box.value(),
            Err(other) => match other.dyn_into::<web_sys::HtmlInputElement>() {
                Ok(input) if keys::is_text_field(&input) => input.value(),
                _ => return false,
            },
        };
        !written.trim().is_empty()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::companion::replies::SentReply;
    use crate::companion::this_page::tests::id;
    use anyhow::anyhow;
    use fwd_core::project_graph::ProjectGraphError;

    /// The note over the thread of the question `thing` on a page that keeps `replies` and is `connected`.
    fn note(replies: Replies, connected: bool, thing: EntityId) -> String {
        Owner::new().with(|| {
            provide_context(RwSignal::new(replies));
            provide_context(Connected(Signal::stored(connected)));
            view! { <UnconfirmedReply thing=thing/> }.to_html()
        })
    }

    /// An answer sent from the row of question 1 may not have reached the daemon: its thread has the note,
    /// with what reloads the page once the connection is back. The thread of question 2 has none, and neither
    /// has that of a question whose reply is being sent or was refused.
    #[test]
    fn a_question_has_the_note_over_its_thread_while_a_reply_to_it_is_unconfirmed() {
        let answered = |ended: Option<anyhow::Error>| {
            let mut replies = Replies::default();
            let reply = SentReply::from_row(id(1));
            replies.start(reply, "Which shelf takes the atlas?".into(), "The top one.".into());
            if let Some(why) = ended {
                replies.end(reply, Err(why));
            }
            replies
        };
        let unconfirmed = || answered(Some(ProjectGraphError::MayNotHaveReached(None).into()));
        let says = "was not confirmed, so what stands below may be this page's own copy.";
        let back = note(unconfirmed(), true, id(1));
        let costs = "A reload shows what fwd holds and drops what this page keeps: copy your reply first.";
        assert!(back.contains(says) && back.contains(costs) && back.contains("Reload page</button>"), "{back}");
        let lost = note(unconfirmed(), false, id(1));
        assert!(lost.contains(says) && !lost.to_lowercase().contains("reload"), "{lost}");
        for (what, replies, thing) in [
            ("another question", unconfirmed(), id(2)),
            ("being sent", answered(None), id(1)),
            ("refused", answered(Some(anyhow!("this page finds no such message to answer"))), id(1)),
        ] {
            let none = note(replies, true, thing);
            assert!(!none.contains("reading-note"), "{what}: {none}");
        }
    }
}
