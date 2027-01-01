//! One thing open in the panel over a companion view: its read, what is said where that failed or where
//! the page's own copy may be all it gives, and its drawing.

use super::failed_read::FailedRead;
use super::levels::{PanelLevel, Words};
use super::{thing, Panel};
use crate::app::ReloadPage;
use crate::companion::replies::{NamedBy, Replies};
use crate::companion::Connected;
use crate::followed::Answer;
use crate::thread::unsent::UNSENT;
use crate::thread::{ReplyEnded, ReplyKeeper};
use crate::{empty, keys, message_row, session, store};
use ankurah::EntityId;
use leptos::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::spawn_local;
use web_sys::{Element, HtmlInputElement, HtmlTextAreaElement};

/// One thing open in the panel: read as it is mounted, for its name and its present id, and drawn once it
/// first shows, so that a page loaded with several things open draws the one it shows. A read that
/// failed is made again once the connection to the daemon is back, by mounting the thing anew; where the
/// level is held back, by words the person has not sent among others, it offers to reload the page
/// instead, as it does wherever nothing else would read it again.
#[component]
pub fn LevelView(panel: Panel, level: PanelLevel) -> impl IntoView {
    let Panel { levels, things, app_store, replies, .. } = panel;
    spawn_local(async move {
        let thing = thing::read(level.thing).await;
        if levels.try_with_untracked(|levels| levels.mounted().contains(&level)) == Some(true) {
            things.try_update(|things| things.insert(level, thing));
        }
    });
    // The page keeps a reply that the connection left unconfirmed, for when the panel is closed over its box.
    let ended = move |ended: ReplyEnded| {
        let opened = things.try_with_untracked(|things| things.get(&level)?.clone().ok()).flatten();
        let named = match opened.filter(|opened| !opened.is_message()) {
            Some(opened) => NamedBy::Opened(opened.name_in_a_sentence()),
            None => NamedBy::Answered(untrack(|| message_row::title(ended.to))),
        };
        replies.try_update(|r| r.ended_in_panel(level.thing, named, ended));
    };
    let sends_again = move |to, words: &str| replies.with(|r| r.sends_again_from_panel(level.thing, to, words));
    provide_context(ReplyKeeper::new(ended, sends_again));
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
            levels.update(|levels| levels.mount_anew(level, session::write_under_way(), |level| panel.words_in(level)));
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

/// What `level` holds of the person's words: those in a text box that are not what the box was opened with,
/// and a text whose write failed that stands beside its box (`thread/unsent.rs`); `is_kept` says whether
/// words are those of a reply sent from the level that the page keeps. The page is asked, so that a box of
/// any of the app's views counts without telling anyone.
pub fn words_in(level: PanelLevel, is_kept: impl Fn(&str) -> bool) -> Words {
    let Some(element) =
        web_sys::window().and_then(|w| w.document()).and_then(|d| d.get_element_by_id(&level.element_id()))
    else {
        return Words::None;
    };
    let in_boxes = within(&element, "textarea, input").into_iter().filter_map(|text_box| {
        let (written, opened_with) = match text_box.dyn_into::<HtmlTextAreaElement>() {
            Ok(text_box) => (text_box.value(), text_box.default_value().expect("a text box has one")),
            Err(other) => {
                let input = other.dyn_into::<HtmlInputElement>().ok().filter(|input| keys::is_text_field(input))?;
                (input.value(), input.default_value())
            }
        };
        was_typed(&written, &opened_with).then_some(written)
    });
    let beside = within(&element, &format!(".{UNSENT} > .content")).into_iter().filter_map(|text| text.text_content());
    told_apart(in_boxes.chain(beside), is_kept)
}

/// The elements in `element` that `selector` names.
fn within(element: &Element, selector: &str) -> Vec<Element> {
    let found = element.query_selector_all(selector).expect("the selector is well formed");
    (0..found.length()).filter_map(|at| found.item(at)?.dyn_into().ok()).collect()
}

/// Whether the person typed what a text box holds, `written`: it holds words, and others than it was opened
/// with, as the box that edits a message is with the message's own text.
fn was_typed(written: &str, opened_with: &str) -> bool {
    let written = written.trim();
    !written.is_empty() && written != opened_with.trim()
}

/// What a level that holds the texts `typed` holds.
fn told_apart(typed: impl Iterator<Item = String>, is_kept: impl Fn(&str) -> bool) -> Words {
    let mut words = Words::None;
    for text in typed {
        if !is_kept(text.trim()) {
            return Words::Unsent;
        }
        words = Words::Unconfirmed;
    }
    words
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::companion::this_page::tests::id;
    use anyhow::anyhow;
    use fwd_core::project_graph::ProjectGraphError;

    /// A box holds words of the person's where it holds others than it was opened with: an edit box does not
    /// while it is as it was opened, whatever blanks stand around the text, and no box does that is empty.
    #[test]
    fn a_box_holds_words_only_where_they_are_not_what_it_was_opened_with() {
        for (written, opened_with, typed) in [
            ("The bottom one.", "", true),
            ("", "", false),
            (" \n", "", false),
            ("Which shelf?", "Which shelf?", false),
            ("Which shelf?\n", "Which shelf?", false),
            ("Which shelf, then?", "Which shelf?", true),
            ("", "Which shelf?", false),
        ] {
            assert_eq!(was_typed(written, opened_with), typed, "{written:?}, opened with {opened_with:?}");
        }
    }

    /// A reply left unconfirmed is back in its box, and the page keeps it: the level holds nothing else, until
    /// the person types other words in another of its boxes.
    #[test]
    fn a_reply_that_the_page_keeps_is_told_apart_from_words_that_were_not_sent() {
        let held = |typed: &[&str]| told_apart(typed.iter().map(ToString::to_string), |text| text == "The top one.");
        assert_eq!(held(&[]), Words::None);
        assert_eq!(held(&[" The top one.\n"]), Words::Unconfirmed);
        assert_eq!(held(&["The top one.", "And the globe?"]), Words::Unsent);
        assert_eq!(held(&["And the globe?"]), Words::Unsent);
    }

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
            let title = "Which shelf takes the atlas?".into();
            let reply = replies.start(id(1), title, "The top one.".into()).expect("nothing else is being sent");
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
