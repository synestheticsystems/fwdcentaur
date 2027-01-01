//! How a page that keeps the replies sent from its views, as a session's page does, and the boxes they are
//! sent from tell each other what became of one: the box, how each reply ended; the page, which one it is
//! sending by itself, which no box must send as well.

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
    /// For such a page as well, once it is done with the reply.
    pub empty_box: EmptyBox,
}

/// Empties the box a reply was sent from, where it still holds the reply's words after the write failed, with
/// why it did. It does nothing once the box is gone.
pub type EmptyBox = Arc<dyn Fn() + Send + Sync>;

/// A view's way to the page that keeps the replies sent from it, which the page gives its views as context: the
/// page outlives them, and keeps a reply whose end left it unconfirmed, to be sent again from where it shows that.
/// A view that draws a thread passes it on ([`Hooks::reply_keeper`](super::Hooks::reply_keeper)).
#[derive(Clone, Copy)]
pub struct ReplyKeeper {
    ended: Callback<ReplyEnded>,
    is_sending: Callback<(EntityId, String), bool>,
}

/// What a box says that will not send its words, since the page is sending them.
pub const SENT_BY_PAGE: &str = "This reply is being sent already, from where the page shows it.";

impl ReplyKeeper {
    /// `ended` is told how each reply ended, and `is_sending` answers whether the page is sending the reply that
    /// these words under this entity are; it is read inside a closure, which then runs again when that changes.
    pub fn new(
        ended: impl Fn(ReplyEnded) + Send + Sync + 'static,
        is_sending: impl Fn(EntityId, &str) -> bool + Send + Sync + 'static,
    ) -> ReplyKeeper {
        let is_sending = Callback::new(move |(to, words): (EntityId, String)| is_sending(to, &words));
        ReplyKeeper { ended: Callback::new(ended), is_sending }
    }

    /// What the page gave the view that is being drawn; none on a page that keeps no reply.
    pub fn given() -> Option<ReplyKeeper> {
        use_context()
    }

    /// Tells the page how a reply ended, unless the page is gone.
    pub fn tell(self, ended: ReplyEnded) {
        self.ended.try_run(ended);
    }

    /// Whether `written`, what a box under `to` holds, is a reply the page is sending.
    pub fn is_sending(self, to: EntityId, written: &str) -> bool {
        self.is_sending.try_run((to, written.trim().to_string())) == Some(true)
    }
}

impl ThreadState {
    /// What empties `row`'s reply box of `text`, sent from it, whose write failed: of the words, in the box or beside
    /// it ([`take_out`]), and of the reason the row says of them. The reason of other words, sent from the box
    /// since, stays with those.
    pub(super) fn empty_box(self, row: Appearance, text: String) -> EmptyBox {
        Arc::new(move || {
            self.drafts.try_update(|drafts| {
                self.unsent.try_update(|unsent| take_out(drafts.get_mut(&row), unsent.entry(row).or_default(), &text))
            });
            self.errors.try_update(|errors| {
                if errors.get(&row).is_some_and(|reason| reason.is_of(&text)) {
                    errors.remove(&row);
                }
            });
        })
    }

    /// Whether what is written in `row`'s reply box is a reply that the page is sending.
    pub(super) fn is_sent_by_page(self, tree: Tree, row: Appearance) -> bool {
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
        let why = state.errors.with(|errors| Some(errors.get(&row)?.why.clone()));
        (state.drafts.with(|drafts| drafts.get(&row).cloned().unwrap_or_default()), why)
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
        let keeper = ReplyKeeper::new(|_| (), move |to, words| to == question && sending.get() == Some(words));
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

    /// "The top one." is sent from a row's box and left unconfirmed, and "The bottom one.", written over it there, is
    /// too, for the same reason. The page is done with the first: the second stays in the box with its reason, and
    /// both go once the page is done with that as well.
    #[test]
    fn a_reply_keeps_its_reason_in_the_box_once_another_sent_from_there_is_done_with() {
        fn lose(_: EntityId, _: EntityId, _: String) -> Sending {
            Box::pin(async { Err(ProjectGraphError::MayNotHaveReached(None).into()) })
        }
        let _ = Executor::init_futures_executor();
        let owner = Owner::new();
        owner.set();
        let question = EntityId::from_bytes([1; 32]);
        let ended = StoredValue::new(Vec::new());
        let tell = move |reply: ReplyEnded| ended.update_value(|all| all.push((reply.words, reply.empty_box)));
        let (state, tree, row) = thread(question, ReplyKeeper::new(tell, |_, _| false), lose);
        write_and_send(state, tree, row, "The top one.");
        write_and_send(state, tree, row, "The bottom one.");
        let why = ProjectGraphError::MayNotHaveReached(None).to_string();
        let done_with = |words: &str| {
            ended.with_value(|all| all.iter().filter(|(sent, _)| sent == words).for_each(|(_, empty_box)| empty_box()));
            said_at(state, row)
        };
        assert_eq!(done_with("The top one."), ("The bottom one.".into(), Some(why)));
        assert_eq!(done_with("The bottom one."), (String::new(), None));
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
            let empty_box = state.empty_box(row, "The top one.".into());
            empty_box();
            assert_eq!((held().as_deref(), beside(), why()), (left, 0, None), "{written:?}");
            state.report(row).run("it was resolved already".into());
            empty_box();
            assert_eq!(why().as_deref(), Some("it was resolved already"));
        }
    }
}
