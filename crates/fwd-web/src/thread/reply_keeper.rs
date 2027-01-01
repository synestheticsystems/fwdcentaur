//! How a page that keeps the replies sent from its views, as a session's page does, and the boxes they are
//! sent from tell each other what became of one: the box, as it sends each reply, how that ended, and whether it
//! holds the reply's words yet; the page, which replies are being sent, from another box or by itself, which no box
//! may send as well, and what stands beside a box of the replies sent from it.

use super::unsent::take_out;
use super::{Sender, ThreadState, Tree};
use crate::referents::Appearance;
use ankurah::EntityId;
use leptos::prelude::*;
use std::sync::Arc;

/// How a reply ended: one sent from a thread's reply box, or from the box beneath a thread that comments on
/// what the page shows (`comment_box.rs`).
pub struct ReplyEnded {
    /// What it was written under.
    pub to: EntityId,
    pub words: String,
    pub outcome: anyhow::Result<()>,
    /// For a page that keeps the reply, to send it again as its box did.
    pub send: Sender,
    /// For such a page as well, while it keeps the reply.
    pub sent_from: ReplyBox,
}

/// The box a reply was sent from, for the page that keeps the reply.
#[derive(Clone)]
pub struct ReplyBox {
    /// What tells the box from every other on the page.
    pub id: String,
    /// Whether the box holds the reply's words, put back there after the write failed; not once the box is gone.
    /// Read inside a closure, which then runs again when that changes.
    pub holds: Arc<dyn Fn() -> bool + Send + Sync>,
    /// Empties the box of the reply's words, where it still holds them, and of why the write failed, once the page
    /// is done with the reply. It does nothing once the box is gone.
    pub empty: Arc<dyn Fn() + Send + Sync>,
}

/// A view's way to the page that keeps the replies sent from it, so that none is lost with the view and none goes
/// twice. The page outlives its views: it keeps a reply whose end left it unconfirmed, to be sent again from where it
/// shows that, and knows which replies are being sent, whichever box sends them. It gives its views this as context,
/// and one that draws a thread passes it on ([`Hooks::reply_keeper`](super::Hooks::reply_keeper)).
#[derive(Clone, Copy)]
pub struct ReplyKeeper {
    started: Callback<(EntityId, String)>,
    ended: Callback<ReplyEnded, bool>,
    is_sending: Callback<(EntityId, String), bool>,
    replies_beside_box: Callback<String, AnyView>,
}

/// What a box says that will not send its words, since they are being sent, from another box or by the page.
pub const SENT_ALREADY: &str = "This reply is being sent already.";

impl ReplyKeeper {
    /// `started` is told of each reply as its box begins to send it, what it is written under and its words, and
    /// `ended` how it ended, which answers whether the page keeps it. `is_sending` answers whether the reply that
    /// these words under this entity are is being sent; it is read inside a closure, which then runs again when that
    /// changes. `replies_beside_box` draws what stands beside the box that an id names of the replies kept from there.
    pub fn new(
        started: impl Fn(EntityId, String) + Send + Sync + 'static,
        ended: impl Fn(ReplyEnded) -> bool + Send + Sync + 'static,
        is_sending: impl Fn(EntityId, &str) -> bool + Send + Sync + 'static,
        replies_beside_box: impl Fn(String) -> AnyView + Send + Sync + 'static,
    ) -> ReplyKeeper {
        let is_sending = Callback::new(move |(to, words): (EntityId, String)| is_sending(to, &words));
        let started = Callback::new(move |(to, words)| started(to, words));
        let replies_beside_box = Callback::new(replies_beside_box);
        ReplyKeeper { started, ended: Callback::new(ended), is_sending, replies_beside_box }
    }

    /// What the page gave the view that is being drawn; none on a page that keeps no reply.
    pub fn given() -> Option<ReplyKeeper> {
        use_context()
    }

    /// Tells the page that a box under `to` begins to send `words`, before it does.
    pub fn starts(self, to: EntityId, words: String) {
        self.started.try_run((to, words));
    }

    /// Tells the page how a reply ended, unless the page is gone, and answers whether the page keeps it: it then
    /// shows the reply, with why it was not confirmed, for as long as the box does not hold its words.
    pub fn tell(self, ended: ReplyEnded) -> bool {
        self.ended.try_run(ended) == Some(true)
    }

    /// What the page shows beside the box `id` of the replies it keeps that were sent from there, for the box to
    /// draw as long as it stands.
    pub fn replies_beside_box(self, id: String) -> AnyView {
        self.replies_beside_box.run(id)
    }

    /// Whether `written`, what a box under `to` holds, is a reply that is being sent.
    pub fn is_sending(self, to: EntityId, written: &str) -> bool {
        self.is_sending.try_run((to, written.trim().to_string())) == Some(true)
    }
}

impl ThreadState {
    /// `row`'s reply box, which sent `text`. Emptied of it, the box has the words no more, nor have they a place
    /// beside it ([`take_out`]), and the row says its reason no more; that of other words, sent from the box since,
    /// stays with those.
    pub(super) fn box_for_page(self, row: Appearance, text: String) -> ReplyBox {
        let words = text.clone();
        let holds = move || {
            self.drafts.try_with(|drafts| drafts.get(&row).is_some_and(|held| held.trim() == words)) == Some(true)
        };
        let empty = move || {
            self.drafts.try_update(|drafts| {
                self.unsent.try_update(|unsent| take_out(drafts.get_mut(&row), unsent.entry(row).or_default(), &text))
            });
            self.errors.try_update(|errors| {
                if errors.get(&row).is_some_and(|reason| reason.is_of(&text)) {
                    errors.remove(&row);
                }
            });
        };
        ReplyBox { id: self.editor_id(row), holds: Arc::new(holds), empty: Arc::new(empty) }
    }

    /// The page keeps `text`, which was sent from `row`'s reply box and [put back](Self::put_back), and shows it with
    /// its reason while the box does not hold it. So the row does neither.
    pub(super) fn leave_to_page(self, row: Appearance, text: &str) {
        self.unsent.try_update(|unsent| {
            unsent.entry(row).and_modify(|apart| take_out(None, apart, text));
        });
        self.errors.try_update(|errors| {
            errors.entry(row).and_modify(|reason| reason.leave_to_page(text));
        });
    }

    /// Why what was last done in `row` failed, as the row says it ([`Reason::said_over`]).
    pub(super) fn why_failed(self, row: Appearance) -> Memo<Option<String>> {
        Memo::new(move |_| {
            self.errors.with(|errors| {
                let reason = errors.get(&row)?;
                self.drafts.with(|drafts| reason.said_over(drafts.get(&row).map_or("", String::as_str)))
            })
        })
    }

    /// Whether what is written in `row`'s reply box is a reply that is being sent already.
    pub(super) fn is_sent_already(self, tree: Tree, row: Appearance) -> bool {
        tree.hooks.reply_keeper.is_some_and(|keeper| {
            let under = self.entity(row);
            self.drafts.with(|drafts| drafts.get(&row).is_some_and(|written| keeper.is_sending(under, written)))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Editor, Facts, Head, Hooks, Models, Sending};
    use super::*;
    use any_spawner::Executor;
    use anyhow::anyhow;
    use futures::channel::oneshot;
    use fwd_core::project_graph::ProjectGraphError;
    use std::sync::Mutex;

    /// A thread of `question` on a page that `keeper` leads to, and its one row, whose reply box stands open and
    /// sends by `send`.
    fn thread(question: EntityId, keeper: ReplyKeeper, send: Sender) -> (ThreadState, Tree, Appearance) {
        let state = ThreadState::new(question);
        let row = state.appearances.try_update_value(|ap| ap.root(question, question)).unwrap();
        let hooks = Hooks { reply_keeper: Some(keeper), reply_box: Some(Signal::stored(true)), ..Hooks::default() };
        let (tabbable, first) = (Memo::new(move |_| row), RwSignal::new(None));
        let tree = Tree { root: row, head: Head::OwnRow, tabbable, hooks, first };
        let editor = Some(Editor { placeholder: "", send });
        let models = Models::default();
        let facts = Facts { shown: vec![], openable: false, cycle: None, editor, activate: None, models };
        state.facts.update_value(|all| {
            all.insert(row, facts);
        });
        (state, tree, row)
    }

    /// A page that shows nothing beside a box.
    fn nothing_beside(_: String) -> AnyView {
        ().into_any()
    }

    /// `words` are written over what `row`'s reply box holds, and sent from it.
    fn write_and_send(state: ThreadState, tree: Tree, row: Appearance, words: &str) {
        state.drafts.update(|drafts| {
            drafts.insert(row, words.into());
        });
        state.send(tree, row);
        Executor::poll_local();
    }

    /// What `row`'s reply box holds, and why the row says something failed.
    fn said_at(state: ThreadState, row: Appearance) -> (String, Option<String>) {
        (state.drafts.with(|drafts| drafts.get(&row).cloned().unwrap_or_default()), state.why_failed(row).get())
    }

    /// The page is sending "The bottom one.", and a reply box in the thread has those words back: they stay
    /// in it, whatever blanks stand around them, and go nowhere. Other words are sent from it meanwhile, and the
    /// same ones once the page is done with them.
    #[test]
    fn a_box_does_not_send_the_words_that_the_page_is_sending() {
        static SENT: Mutex<Vec<String>> = Mutex::new(Vec::new());
        fn send(_: EntityId, _: EntityId, text: String) -> Sending {
            SENT.lock().unwrap().push(text);
            Box::pin(async { Err(anyhow!("refused")) })
        }
        let _ = Executor::init_futures_executor();
        let owner = Owner::new();
        owner.set();
        let question = EntityId::from_bytes([1; 32]);
        let sending = RwSignal::new(Some("The bottom one."));
        let is_sending = move |to, words: &str| to == question && sending.get() == Some(words);
        let keeper = ReplyKeeper::new(|_, _| (), |_| false, is_sending, nothing_beside);
        let (state, tree, row) = thread(question, keeper, send);
        let send_written = |words: &str| {
            write_and_send(state, tree, row, words);
            (std::mem::take(&mut *SENT.lock().unwrap()), said_at(state, row).0)
        };
        assert_eq!(send_written(" The bottom one.\n"), (vec![], " The bottom one.\n".into()));
        assert_eq!(send_written("The top one.").0, ["The top one."]);
        sending.set(None);
        assert_eq!(send_written("The bottom one.").0, ["The bottom one."]);
    }

    /// "The bottom one." is being sent from a box for the first time, and another box under the same question, in
    /// another thread on the page, has the same words written in it: it is held, and keeps them. Once the first has
    /// ended without the daemon confirming it, whether or not that may have it, the second sends them.
    #[test]
    fn a_box_does_not_send_the_words_that_another_box_is_sending_for_the_first_time() {
        static UNDER_WAY: Mutex<Vec<oneshot::Sender<anyhow::Error>>> = Mutex::new(Vec::new());
        fn send(_: EntityId, _: EntityId, _: String) -> Sending {
            let (end, ended) = oneshot::channel();
            UNDER_WAY.lock().unwrap().push(end);
            Box::pin(async { Err(ended.await.unwrap()) })
        }
        let under_way = || UNDER_WAY.lock().unwrap().len();
        let _ = Executor::init_futures_executor();
        let owner = Owner::new();
        owner.set();
        let question = EntityId::from_bytes([1; 32]);
        for why in [ProjectGraphError::MayNotHaveReached(None), ProjectGraphError::NotConnected] {
            let sent = RwSignal::new(Vec::new());
            let keeper = ReplyKeeper::new(
                move |to, words| sent.update(|sent| sent.push((to, words))),
                move |ended| {
                    sent.update(|sent| sent.retain(|(to, words)| (*to, words) != (ended.to, &ended.words)));
                    false
                },
                move |to, words| sent.with(|sent| sent.iter().any(|(at, sent)| (*at, sent.as_str()) == (to, words))),
                nothing_beside,
            );
            let (one, its_tree, its_row) = thread(question, keeper, send);
            let (other, tree, row) = thread(question, keeper, send);
            write_and_send(one, its_tree, its_row, "The bottom one.");
            write_and_send(other, tree, row, "The bottom one.");
            assert_eq!((under_way(), said_at(other, row)), (1, ("The bottom one.".into(), None)), "{why}");
            assert!(other.is_sent_already(tree, row) && !one.is_sent_already(its_tree, its_row));

            let end_it = |why| {
                UNDER_WAY.lock().unwrap().remove(0).send(why).unwrap();
                Executor::poll_local();
            };
            end_it(why.into());
            assert!(!other.is_sent_already(tree, row));
            write_and_send(other, tree, row, "The bottom one.");
            assert_eq!((under_way(), said_at(other, row)), (1, (String::new(), None)));
            end_it(anyhow!("refused"));
        }
    }

    /// "The top one." is sent from a row's box and left unconfirmed, and "The bottom one.", written over it there, is
    /// too, for the same reason; the page keeps both, or neither. The page is done with the first: the second stays in
    /// the box with its reason, and both go once the page is done with that as well.
    #[test]
    fn a_reply_keeps_its_reason_in_the_box_once_another_sent_from_there_is_done_with() {
        fn lose(_: EntityId, _: EntityId, _: String) -> Sending {
            Box::pin(async { Err(ProjectGraphError::MayNotHaveReached(None).into()) })
        }
        let _ = Executor::init_futures_executor();
        let owner = Owner::new();
        owner.set();
        let question = EntityId::from_bytes([1; 32]);
        for page_keeps_them in [true, false] {
            let ended = StoredValue::new(Vec::new());
            let tell = move |reply: ReplyEnded| {
                ended.update_value(|all| all.push((reply.words, reply.sent_from.empty)));
                page_keeps_them
            };
            let (state, tree, row) =
                thread(question, ReplyKeeper::new(|_, _| (), tell, |_, _| false, nothing_beside), lose);
            write_and_send(state, tree, row, "The top one.");
            write_and_send(state, tree, row, "The bottom one.");
            let why = ProjectGraphError::MayNotHaveReached(None).to_string();
            let done_with = |words: &str| {
                ended.with_value(|all| all.iter().filter(|(sent, _)| sent == words).for_each(|(_, empty)| empty()));
                said_at(state, row)
            };
            assert_eq!(done_with("The top one."), ("The bottom one.".into(), Some(why)), "{page_keeps_them}");
            assert_eq!(done_with("The bottom one."), (String::new(), None), "{page_keeps_them}");
        }
    }

    /// "The top one." is sent from a row's box and left unconfirmed, and the page keeps it: its box holds the words, and
    /// the row says why. "The bottom one." is written over it, which the page is told: the row does not say of those
    /// words that they were not confirmed. The one the page keeps that failed while the box held other words does not
    /// stand beside the box, where the page shows it, as one that the page does not keep does.
    #[test]
    fn a_reply_that_the_page_keeps_is_the_pages_to_show_once_its_box_does_not_hold_it() {
        fn lose(_: EntityId, _: EntityId, _: String) -> Sending {
            Box::pin(async { Err(ProjectGraphError::MayNotHaveReached(None).into()) })
        }
        let _ = Executor::init_futures_executor();
        let owner = Owner::new();
        owner.set();
        let question = EntityId::from_bytes([1; 32]);
        for page_keeps_it in [true, false] {
            let sent_from = StoredValue::new(None);
            let tell = move |reply: ReplyEnded| {
                sent_from.set_value(Some(reply.sent_from));
                page_keeps_it
            };
            let keeper = ReplyKeeper::new(|_, _| (), tell, |_, _| false, nothing_beside);
            let (state, tree, row) = thread(question, keeper, lose);
            let write = |words: &str| {
                state.drafts.update(|drafts| {
                    drafts.insert(row, words.into());
                });
            };
            let why = state.why_failed(row);
            let box_holds_it = || sent_from.with_value(|sent_from| (sent_from.as_ref().unwrap().holds)());
            write_and_send(state, tree, row, "The top one.");
            assert!(box_holds_it() && why.get().is_some());
            write("The bottom one.");
            assert!(!box_holds_it());
            assert_eq!(why.get().is_none(), page_keeps_it);

            write("The globe.");
            state.send(tree, row);
            write("The bottom one.");
            Executor::poll_local();
            assert!(!box_holds_it());
            assert_eq!(state.unsent.with(|unsent| unsent[&row].is_empty()), page_keeps_it);
        }
    }

    /// A reply's write failed, so its words are back in the row's box with the reason under the row, or beside
    /// the box where new words were written in it meanwhile. Emptied of it, the thread has neither the words nor
    /// the reason; what was written since stays, and so does a reason that is another's.
    #[test]
    fn a_box_emptied_of_a_reply_keeps_what_was_written_since_and_a_reason_that_is_anothers() {
        let owner = Owner::new();
        owner.set();
        let question = EntityId::from_bytes([1; 32]);
        for (written, left) in [("", None), ("And the globe?", Some("And the globe?"))] {
            let state = ThreadState::new(question);
            let row = state.appearances.try_update_value(|ap| ap.root(question, question)).unwrap();
            let held = || state.drafts.with(|drafts| drafts.get(&row).filter(|text| !text.is_empty()).cloned());
            let beside = || state.unsent.with(|unsent| unsent.get(&row).map_or(0, Vec::len));
            let why = || said_at(state, row).1;
            state.drafts.update(|drafts| {
                let held = drafts.entry(row).or_insert(written.into());
                state.put_back(row, Some(held), "The top one.".into(), "lost".into());
            });
            assert_eq!((held().is_some(), beside() + usize::from(why().is_some())), (true, 1), "it is put back");
            let empty = state.box_for_page(row, "The top one.".into()).empty;
            empty();
            assert_eq!((held().as_deref(), beside(), why()), (left, 0, None), "{written:?}");
            state.report(row).run("it was resolved already".into());
            empty();
            assert_eq!(why().as_deref(), Some("it was resolved already"));
        }
    }
}
