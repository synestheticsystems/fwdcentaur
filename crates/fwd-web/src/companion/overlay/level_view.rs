//! One thing open in the panel over a companion view: its read, what is said where that failed or where
//! the page's own copy may be all it gives, and its drawing.

use super::failed_read::FailedRead;
use super::levels::{PanelLevel, Words};
use super::thing::{self, Thing};
use super::Panel;
use crate::app::ReloadPage;
use crate::companion::replies::{NamedBy, OutOfBox, Replies};
use crate::companion::Connected;
use crate::followed::Answer;
use crate::thread::opened_in_place::OpenedInPlace;
use crate::thread::unsent::UNSENT;
use crate::thread::{Model, ReplyEnded, ReplyKeeper};
use crate::{empty, keys, message_row, session, store};
use ankurah::EntityId;
use leptos::prelude::*;
use leptos::task::spawn_local;
use wasm_bindgen::JsCast;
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
    // The page keeps a reply that the connection left unconfirmed, for when its box holds other words or is gone,
    // and for when the panel is closed over it.
    let ended = move |ended: ReplyEnded| {
        let to = ended.to;
        let named = || {
            let opened = things.try_with_untracked(|things| things.get(&level)?.clone().ok()).flatten();
            let (answers_a_message, title) =
                untrack(|| (store::kind_of(to) == Some(Model::Message), message_row::title(to)));
            named_by(opened, answers_a_message, title)
        };
        replies.try_update(|r| r.ended_in_panel(level.thing, named, ended)) == Some(true)
    };
    let started = move |to, words| {
        replies.try_update(|r| r.start_in_panel(to, words));
    };
    let is_sending = move |to, words: &str| replies.with(|r| r.is_sending(to, words));
    let is_open = Signal::derive(move || panel.open.with(|open| open.contains(&level.thing)));
    let out_of_box = OutOfBox::in_level(level.thing, is_open);
    provide_context(ReplyKeeper::new(started, ended, is_sending, move |id| out_of_box.beside_box(id)));
    let opened_in_place = OpenedInPlace::provide();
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
    // The app's store says which thread a message is in, and is open once something is drawn from it.
    let in_thread = move |id| {
        let in_that_of = |thing| id == thing || (is_store_open() && message_row::is_in_thread_of(id, thing));
        in_that_of(level.thing) || opened_in_place.any(in_that_of)
    };
    view! {
        <div class="overlay-level" id=level.element_id() class:shown=move || shows.get()>
            <UnconfirmedReply in_thread=in_thread/>
            <div class="overlay-level-content">
                {note}
                {unread}
                {out_of_box.without_a_box()}
                {content}
            </div>
        </div>
    }
}

/// What a reply is named by that was written with `opened` open, once that is read: by the message it answers,
/// whose title is `title`, in the thread of one; and by what was open where that is no message, or where the reply
/// answers none, as one to a highlight opened in place beneath a message, which has no name of its own.
fn named_by(opened: Option<Thing>, answers_a_message: bool, title: String) -> NamedBy {
    match opened.filter(|opened| !opened.is_message() || !answers_a_message) {
        Some(opened) => NamedBy::Opened(opened.name_in_a_sentence()),
        None => NamedBy::Answered(title),
    }
}

/// What stands over a thread while the page keeps a reply of the person's that the daemon has not confirmed
/// and that was written in it, which `in_thread` says of what the reply was written under: the thread is read
/// through this page's own store, which may hold the reply though the daemon never had it. Reloading is offered
/// once the daemon can answer, with what it costs: the page's copy of the reply may be the only one. It stands
/// above what scrolls, since a long thread opens at its reply box, with its top out of sight.
#[component]
fn UnconfirmedReply(in_thread: impl Fn(EntityId) -> bool + Send + Sync + 'static) -> impl IntoView {
    let replies = expect_context::<RwSignal<Replies>>();
    let connected = expect_context::<Connected>().0;
    let stands = Memo::new(move |_| replies.with(|r| r.unconfirmed_in(&in_thread)));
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
/// with, as the box that edits a message is with the message's own text. A box gives each end of a line back as
/// `\n`, which the text it was opened with may have as `\r\n`.
fn was_typed(written: &str, opened_with: &str) -> bool {
    let written = written.trim();
    !written.is_empty() && written != opened_with.replace("\r\n", "\n").trim()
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
    use super::super::app_store::AppStore;
    use super::super::levels::PanelLevels;
    use super::super::thing::tests::thing_named;
    use super::*;
    use crate::companion::replies::{KeptApart, SentReply};
    use crate::companion::this_page::tests::id;
    use any_spawner::Executor;
    use anyhow::anyhow;
    use fwd_core::ops::Kind;
    use fwd_core::project_graph::ProjectGraphError;
    use std::collections::HashMap;

    /// A box holds words of the person's where it holds others than it was opened with: an edit box does not
    /// while it is as it was opened, whatever blanks stand around the text and however the lines of it end, and no
    /// box does that is empty.
    #[test]
    fn a_box_holds_words_only_where_they_are_not_what_it_was_opened_with() {
        for (written, opened_with, typed) in [
            ("The bottom one.", "", true),
            ("", "", false),
            (" \n", "", false),
            ("Which shelf?", "Which shelf?", false),
            ("Which shelf?\n", "Which shelf?", false),
            ("Which shelf?\n\nThe top one?", "Which shelf?\r\n\r\nThe top one?\r\n", false),
            ("Which shelf?\nThe top one?", "Which shelf?\r\n\r\nThe top one?", true),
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

    /// A reply is sent beneath a highlight that is opened in place, under a message that names it or as a step of a
    /// task: it is named by the message, or by the task, and not by the highlight's short id. In the thread of a
    /// message one is named by the message it answers, another of the thread too; beneath a task, by the task.
    #[test]
    fn a_reply_to_a_highlight_opened_in_place_is_named_by_what_was_open() {
        let question = || Some(thing_named(Kind::Message, "“Which shelf takes the atlas?”"));
        let task = || Some(thing_named(Kind::Task, "Ship it"));
        let (highlight, answer) = (|| "96YUQGoV".to_string(), || "The bottom one.".to_string());
        let opened = |name: &str| NamedBy::Opened(name.into());
        assert_eq!(named_by(question(), false, highlight()), opened("“Which shelf takes the atlas?”"));
        assert_eq!(named_by(task(), false, highlight()), opened("“Ship it”"));
        assert_eq!(named_by(question(), true, answer()), NamedBy::Answered(answer()));
        assert_eq!(named_by(task(), true, answer()), opened("“Ship it”"));
    }

    /// A thing of each kind that has a box to write in is open, and two replies are sent from there: an answer to a
    /// message in its thread, and one to something that is no message. Where a message is open, the first is named by
    /// what it answers; every other is named by what was open. Until that is read, the title alone names a reply.
    #[test]
    fn a_reply_is_named_by_what_was_open_for_each_kind_and_by_what_it_answers_in_a_thread_of_messages() {
        let (title, answered) = (|| "The bottom one.".to_string(), || NamedBy::Answered("The bottom one.".into()));
        for (kind, name, in_a_sentence) in [
            (Kind::Task, "Ship it", "“Ship it”"),
            (Kind::Decision, "D7 (One page)", "“D7 (One page)”"),
            (Kind::Anchor, "src/ws.rs:4-8", "“src/ws.rs:4-8”"),
            (Kind::Message, "“Which door?”", "“Which door?”"),
        ] {
            let opened = NamedBy::Opened(in_a_sentence.into());
            let to_a_message = if kind == Kind::Message { answered() } else { opened.clone() };
            assert_eq!(named_by(Some(thing_named(kind, name)), true, title()), to_a_message, "{kind:?}");
            assert_eq!(named_by(Some(thing_named(kind, name)), false, title()), opened, "{kind:?}");
        }
        assert_eq!(named_by(None, true, title()), answered());
    }

    const ATLAS: &str = "Which shelf takes the atlas?";

    fn unconfirmed() -> anyhow::Error {
        ProjectGraphError::MayNotHaveReached(None).into()
    }

    /// The page's own replies once "The top one." was sent from the row of question 1 and ended for each of the
    /// reasons `ended` in turn, sent again after each but the last; and once more then, where `again` says so.
    fn answered(ended: Vec<anyhow::Error>, again: bool) -> (Replies, SentReply) {
        let mut replies = Replies::default();
        let reply = replies.start(id(1), ATLAS.into(), "The top one.".into()).expect("nothing else is being sent");
        for (at, why) in ended.into_iter().enumerate() {
            assert!(at == 0 || replies.start_again(reply));
            replies.end(reply, Err(why));
        }
        assert!(!again || replies.start_again(reply));
        (replies, reply)
    }

    /// The note over a thread that the messages `in_thread` are in, on a page that keeps `replies` and is
    /// `connected`.
    fn note(replies: Replies, connected: bool, in_thread: &'static [u8]) -> String {
        Owner::new().with(|| {
            provide_context(RwSignal::new(replies));
            provide_context(Connected(Signal::stored(connected)));
            let in_thread = |at| in_thread.iter().any(|message| id(*message) == at);
            view! { <UnconfirmedReply in_thread=in_thread/> }.to_html()
        })
    }

    /// An answer sent from the row of question 1 may not have reached the daemon: its thread has the note,
    /// with what reloads the page once the connection is back, whichever of its messages is open. The thread of
    /// question 2 has none, and neither has that of a question whose reply is being sent for the first time or
    /// was only ever refused.
    #[test]
    fn a_question_has_the_note_over_its_thread_while_a_reply_to_it_is_unconfirmed() {
        let says = "was not confirmed, so what stands below may be this page's own copy.";
        let back = note(answered(vec![unconfirmed()], false).0, true, &[1, 5]);
        let costs = "A reload shows what fwd holds and drops what this page keeps: copy your reply first.";
        assert!(back.contains(says) && back.contains(costs) && back.contains("Reload page</button>"), "{back}");
        let lost = note(answered(vec![unconfirmed()], false).0, false, &[1, 5]);
        assert!(lost.contains(says) && !lost.to_lowercase().contains("reload"), "{lost}");
        let refused = || anyhow!("this page finds no such message to answer");
        let cases: [(_, _, &[u8]); 3] = [
            ("another question", answered(vec![unconfirmed()], false), &[2]),
            ("being sent", answered(vec![], false), &[1]),
            ("refused", answered(vec![refused()], false), &[1]),
        ];
        for (what, (replies, _), in_thread) in cases {
            let none = note(replies, true, in_thread);
            assert!(!none.contains("reading-note"), "{what}: {none}");
        }
    }

    /// The panel with question 1 open, which the daemon has yet to answer for, on a page that keeps `replies`.
    fn level_of_question_1(replies: Replies) -> String {
        let _ = Executor::init_futures_executor();
        let owner = Owner::new();
        owner.set();
        let replies = RwSignal::new(replies);
        provide_context(replies);
        provide_context(Connected(Signal::stored(true)));
        let mut levels = PanelLevels::default();
        levels.follow(&[id(1)], false, |_| Words::None);
        let level = levels.of(id(1)).expect("it has a level");
        let panel = Panel {
            open: Memo::new(|_| vec![id(1)]),
            levels: RwSignal::new(levels),
            things: RwSignal::new(HashMap::new()),
            failed_reads: Memo::new(|_| HashMap::new()),
            shown: Memo::new(|_| Some(id(1))),
            replies,
            app_store: AppStore::new(),
        };
        view! { <LevelView panel=panel level=level/> }.to_html()
    }

    /// A reply to question 1 is unconfirmed, and question 1 is open: the note stands in the question's own level,
    /// which hides it with the rest of the thread while another thing shows, and above what scrolls in it. It is not
    /// there while every reply is confirmed.
    #[test]
    fn the_note_stands_in_the_level_of_its_thread_above_what_scrolls_there() {
        let drawn = level_of_question_1(answered(vec![unconfirmed()], false).0);
        let note = drawn.find("reading-note").unwrap_or_else(|| panic!("no note: {drawn}"));
        let level = drawn.find("class=\"overlay-level shown\"").expect("the level");
        let content = drawn.find("class=\"overlay-level-content\"").expect("its content");
        assert!(level < note && note < content, "{drawn}");
        assert!(drawn.ends_with("</div></div>") && drawn.starts_with("<div"), "it is beside the level: {drawn}");
        assert!(!level_of_question_1(Replies::default()).contains("reading-note"));
    }

    /// The answer whose first send was left unconfirmed is sent again, and is refused: the page's own copy of the
    /// first stands in the thread as before, so the note does, also where the same box sends other words then. It
    /// goes once the reply is confirmed, or dismissed.
    #[test]
    fn the_note_stands_while_an_unconfirmed_reply_is_sent_again_and_once_that_is_refused() {
        let refused = || ProjectGraphError::NotConnected.into();
        let has_note = |replies| note(replies, true, &[1]).contains("reading-note");
        assert!(has_note(answered(vec![unconfirmed()], true).0), "being sent again");
        assert!(has_note(answered(vec![unconfirmed(), refused()], false).0), "refused");
        let (mut replies, _) = answered(vec![unconfirmed()], false);
        replies.start(id(1), ATLAS.into(), "The bottom one.".into()).expect("nothing else is being sent");
        assert!(has_note(replies), "other words from its box");

        let (mut replies, reply) = answered(vec![unconfirmed()], true);
        replies.end(reply, Ok(()));
        assert!(!has_note(replies), "confirmed");
        let (mut replies, reply) = answered(vec![unconfirmed(), refused()], false);
        replies.dismiss(KeptApart::Sent(reply));
        assert!(!has_note(replies), "dismissed");
    }
}
