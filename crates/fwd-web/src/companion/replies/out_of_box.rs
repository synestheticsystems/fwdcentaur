//! The replies kept here that were sent from a thing in the panel and that their box there no longer holds, as it
//! holds others, or none, or is gone ([`Replies::out_of_their_boxes`]): while the thing is open each stands in its
//! level, beside the box it was sent from, where a text whose write failed stands beside any box of the page
//! (`thread/unsent.rs`), or above what the thing shows where that box is not drawn. Once the thing is not open they
//! stand under the page's title with the others ([`Replies::apart`]).

use super::apart::{is_writing, ReplyBesideBox};
use super::{Replies, SentReply};
use ankurah::EntityId;
use leptos::prelude::*;

/// The replies that stand in one level of the panel, out of their boxes.
#[derive(Clone, Copy)]
pub struct OutOfBox {
    /// The boxes drawn in the level, by their ids.
    boxes: RwSignal<Vec<String>>,
    /// Each reply, with the box it stands beside; none where that is not drawn.
    standing: Memo<Vec<(SentReply, Option<String>)>>,
}

impl OutOfBox {
    /// Those of the level of `opened`, which stand there while that `is_open`, on the page whose context this is
    /// called in.
    pub fn in_level(opened: EntityId, is_open: Signal<bool>) -> OutOfBox {
        let replies = expect_context::<RwSignal<Replies>>();
        let boxes = RwSignal::new(Vec::<String>::new());
        let standing = Memo::new(move |_| {
            if !is_open.get() {
                return Vec::new();
            }
            // A box that is taken down with the reply in it changes nothing of what it holds: that it is gone is heard
            // of here alone.
            boxes.with(|boxes| {
                let out = |(reply, sent_from): (SentReply, Option<&String>)| (reply, sent_from.cloned());
                replies.with(|r| r.out_of_their_boxes(opened, |id| boxes.contains(id)).map(out).collect())
            })
        });
        OutOfBox { boxes, standing }
    }

    /// Those sent from the box `id`, which is being drawn and draws them beside it for as long as it stands.
    pub fn beside_box(self, id: String) -> AnyView {
        self.boxes.update(|boxes| boxes.push(id.clone()));
        on_cleanup({
            let id = id.clone();
            move || {
                // The level may be gone with it.
                self.boxes.try_update(|boxes| {
                    if let Some(at) = boxes.iter().position(|drawn| *drawn == id) {
                        boxes.remove(at);
                    }
                });
            }
        });
        self.drawn(Some(id))
    }

    /// Those whose box is not drawn, whatever it holds: it was in something opened in place that is folded again, or
    /// in a row whose thread was closed above it, or the level is another than the one they were sent from.
    pub fn without_a_box(self) -> AnyView {
        self.drawn(None)
    }

    /// Those that stand beside the box `sent_from`, or those whose box is not drawn.
    fn drawn(self, sent_from: Option<String>) -> AnyView {
        let here = Memo::new(move |_| {
            self.standing.with(|standing| {
                standing.iter().filter(|(_, at)| *at == sent_from).map(|(reply, _)| *reply).collect::<Vec<_>>()
            })
        });
        view! {
            <For each=move || here.get() key=|reply| *reply children=|reply| {
                view! { <ReplyBesideBox reply=reply writing=is_writing()/> }
            }/>
        }
        .into_any()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::companion::replies::NamedBy;
    use crate::companion::this_page::tests::id;
    use crate::companion::Connected;
    use crate::message_row;
    use crate::session::PageWrites;
    use crate::thread::{ReplyBox, ReplyEnded};
    use fwd_core::project_graph::ProjectGraphError;
    use std::sync::Arc;

    /// What the page keeps once "The bottom one." was sent beneath question 1 from the box "box", in the level of
    /// that, and left unconfirmed, and where the reply stands.
    #[derive(Clone, Copy)]
    struct Page {
        replies: RwSignal<Replies>,
        /// Whether the question is open.
        open: RwSignal<bool>,
        level: OutOfBox,
    }

    #[derive(PartialEq, Debug)]
    enum Stands {
        Beside(String),
        AboveWhatTheLevelShows,
        Apart,
    }

    impl Page {
        /// `held` is what the box holds.
        fn new(held: RwSignal<&'static str>) -> Page {
            let (replies, open) = (RwSignal::new(Replies::default()), RwSignal::new(true));
            provide_context(replies);
            provide_context(Connected(Signal::stored(true)));
            let page = Page { replies, open, level: OutOfBox::in_level(id(1), open.into()) };
            page.ended("box", held, ProjectGraphError::MayNotHaveReached(None));
            page
        }

        /// "The bottom one." was sent from the box `sent_from`, which holds `held` now, and ended for the reason `why`.
        fn ended(self, sent_from: &str, held: RwSignal<&'static str>, why: ProjectGraphError) {
            let holds = Arc::new(move || held.try_get() == Some("The bottom one."));
            let ended = ReplyEnded {
                to: id(1),
                words: "The bottom one.".into(),
                outcome: Err(why.into()),
                send: message_row::send_followed_reply,
                sent_from: ReplyBox { id: sent_from.into(), holds, empty: Arc::new(|| ()) },
            };
            let named = || NamedBy::Answered("Which shelf takes the atlas?".into());
            self.replies.update(|r| assert!(r.ended_in_panel(id(1), named, ended), "it is not kept"));
        }

        /// Each place the reply stands in.
        fn stands(self) -> Vec<Stands> {
            let open = if self.open.get() { vec![id(1)] } else { vec![] };
            let in_level = self.level.standing.get().into_iter();
            let in_level = in_level.map(|(_, beside)| beside.map_or(Stands::AboveWhatTheLevelShows, Stands::Beside));
            let apart = self.replies.with(|r| r.apart(None, &open));
            in_level.chain(apart.into_iter().map(|_| Stands::Apart)).collect()
        }
    }

    /// The reply stands in the level once its box holds other words, or none, and not while the box holds it: beside
    /// that box, and above what the level shows once the box is folded away. Nothing of it stands there once its
    /// question is not open, where it stands apart.
    #[test]
    fn a_reply_out_of_its_box_stands_in_its_level_while_its_thing_is_open_and_in_one_place() {
        let owner = Owner::new();
        owner.set();
        let held = RwSignal::new("The bottom one.");
        let (page, row) = (Page::new(held), owner.with(Owner::new));
        let _ = row.with(|| page.level.beside_box("box".into()));
        assert_eq!(page.stands(), [], "its box holds it");
        for other in ["The top one.", ""] {
            held.set(other);
            assert_eq!(page.stands(), [Stands::Beside("box".into())], "its box holds {other:?}");
        }
        row.cleanup();
        assert_eq!(page.stands(), [Stands::AboveWhatTheLevelShows], "its box is folded away");
        page.open.set(false);
        assert_eq!(page.stands(), [Stands::Apart], "the panel is closed");
    }

    /// The box goes with the words in it, as one in a highlight opened in place does once that is folded: the reply
    /// stands above what the level shows.
    #[test]
    fn a_reply_whose_box_is_folded_away_with_it_stands_above_what_its_level_shows() {
        let owner = Owner::new();
        owner.set();
        let row = owner.with(Owner::new);
        let page = Page::new(row.with(|| RwSignal::new("The bottom one.")));
        let _ = row.with(|| page.level.beside_box("box".into()));
        assert_eq!(page.stands(), []);
        row.cleanup();
        assert_eq!(page.stands(), [Stands::AboveWhatTheLevelShows]);
    }

    /// The reply is back in the box of a row further down a thread, whose state the thread keeps when the row is no
    /// longer drawn: it stands above what the level shows then, though the box holds it yet, and nowhere but in
    /// that once the row is drawn again.
    #[test]
    fn a_reply_held_by_the_box_of_a_row_that_is_not_drawn_stands_above_what_its_level_shows() {
        let owner = Owner::new();
        owner.set();
        let page = Page::new(RwSignal::new("The bottom one."));
        let row = owner.with(Owner::new);
        let _ = row.with(|| page.level.beside_box("box".into()));
        assert_eq!(page.stands(), []);
        row.cleanup();
        assert_eq!(page.stands(), [Stands::AboveWhatTheLevelShows]);
        let again = owner.with(Owner::new);
        let _ = again.with(|| page.level.beside_box("box".into()));
        assert_eq!(page.stands(), []);
    }

    /// The highlight the reply was sent from is folded and opened again, and the same words, written in its new box,
    /// are refused: the one reply is that box's from then on. It stands nowhere else while the box holds it, and
    /// beside that box alone once other words are written there.
    #[test]
    fn a_reply_refused_again_from_a_box_drawn_anew_stands_beside_that_alone() {
        let owner = Owner::new();
        owner.set();
        let first = owner.with(Owner::new);
        let page = Page::new(first.with(|| RwSignal::new("The bottom one.")));
        let _ = first.with(|| page.level.beside_box("box".into()));
        first.cleanup();
        let (anew, second) = (RwSignal::new("The bottom one."), owner.with(Owner::new));
        let _ = second.with(|| page.level.beside_box("the box anew".into()));
        page.ended("the box anew", anew, ProjectGraphError::NotConnected);
        assert_eq!(page.stands(), [], "its box holds it");
        anew.set("The top one.");
        assert_eq!(page.stands(), [Stands::Beside("the box anew".into())]);
    }

    /// Beside its box the reply has why it was not confirmed, its words and the three choices, and no "open", since
    /// its thing is; beside another box of the level, and above what that shows, nothing is drawn of it.
    #[test]
    fn a_reply_out_of_its_box_has_its_reason_and_the_three_choices_beside_that_alone() {
        let _writes = PageWrites::hold();
        let owner = Owner::new();
        owner.set();
        let level = Page::new(RwSignal::new("The top one.")).level;
        let (beside, another) =
            (level.beside_box("box".into()).to_html(), level.beside_box("another".into()).to_html());
        let at = |said: &str| beside.find(said).unwrap_or_else(|| panic!("no `{said}`: {beside}"));
        let why = ProjectGraphError::MayNotHaveReached(None).to_string();
        let order = [why.as_str(), "The bottom one.", ">Send again", ">Copy", ">Dismiss"].map(at);
        assert!(order.is_sorted() && !beside.contains(">open<"), "{beside}");
        let above = level.without_a_box().to_html();
        assert!(!another.contains("The bottom one.") && !above.contains("The bottom one."), "{another}{above}");
    }
}
