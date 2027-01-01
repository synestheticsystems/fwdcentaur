//! How a page that keeps the replies sent from its views, as a session's page does, and the boxes they are
//! sent from tell each other what became of one: the box, how each reply ended; the page, which one it is
//! sending again by itself, which its box must not send as well.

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

/// What a page that keeps the replies sent from its views gives them, as context: it outlives them, and
/// keeps a reply whose end left it unconfirmed, to be sent again from where the page shows it. A view that
/// draws a thread passes it on ([`Hooks::reply_keeper`](super::Hooks::reply_keeper)).
#[derive(Clone, Copy)]
pub struct ReplyKeeper {
    ended: Callback<ReplyEnded>,
    sends_again: Callback<(EntityId, String), bool>,
}

/// What a box says that will not send its words, since the page is sending them again.
pub const BEING_SENT_AGAIN: &str = "This reply is being sent again, from where the page shows it.";

impl ReplyKeeper {
    /// `ended` is told how each reply ended, and `sends_again` answers whether the page is sending again the
    /// reply with these words that was written under this entity; it is read inside a closure, which then runs
    /// again when that changes.
    pub fn new(
        ended: impl Fn(ReplyEnded) + Send + Sync + 'static,
        sends_again: impl Fn(EntityId, &str) -> bool + Send + Sync + 'static,
    ) -> ReplyKeeper {
        let sends_again = Callback::new(move |(to, words): (EntityId, String)| sends_again(to, &words));
        ReplyKeeper { ended: Callback::new(ended), sends_again }
    }

    /// What the page gave the view that is being drawn; none on a page that keeps no reply.
    pub fn given() -> Option<ReplyKeeper> {
        use_context()
    }

    /// Tells the page how a reply ended, unless the page is gone.
    pub fn tell(self, ended: ReplyEnded) {
        self.ended.try_run(ended);
    }

    /// Whether `written`, what a box under `to` holds, is a reply the page is sending again.
    pub fn sends_again(self, to: EntityId, written: &str) -> bool {
        self.sends_again.try_run((to, written.trim().to_string())) == Some(true)
    }
}

impl ThreadState {
    /// Whether what is written in `row`'s reply box is a reply that the page is sending again.
    pub(super) fn is_being_sent_again(self, tree: Tree, row: Appearance) -> bool {
        tree.hooks.reply_keeper.is_some_and(|keeper| {
            let under = self.entity(row);
            self.drafts.with(|drafts| drafts.get(&row).is_some_and(|written| keeper.sends_again(under, written)))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Editor, Facts, Head, Hooks, Models, Sending};
    use super::*;
    use any_spawner::Executor;
    use anyhow::anyhow;
    use std::sync::Mutex;

    /// The page is sending "The bottom one." again, and a reply box in the thread has those words back: they stay
    /// in it, whatever blanks stand around them, and go nowhere. Other words are sent from it meanwhile, and the
    /// same ones once the page is done with them.
    #[test]
    fn a_box_does_not_send_the_words_that_the_page_is_sending_again() {
        static SENT: Mutex<Vec<String>> = Mutex::new(Vec::new());
        fn send(_: EntityId, _: EntityId, text: String) -> Sending {
            SENT.lock().unwrap().push(text);
            Box::pin(async { Err(anyhow!("refused")) })
        }
        let _ = Executor::init_futures_executor();
        let owner = Owner::new();
        owner.set();
        let question = EntityId::from_bytes([1; 32]);
        let sending_again = RwSignal::new(Some("The bottom one."));
        let sends_again = move |to, words: &str| to == question && sending_again.get() == Some(words);
        let keeper = ReplyKeeper::new(|_| (), sends_again);

        let state = ThreadState::new(question);
        let row = state.appearances.try_update_value(|ap| ap.root(question, question)).unwrap();
        let hooks = Hooks { reply_keeper: Some(keeper), reply_box: Some(Signal::stored(true)), ..Hooks::default() };
        let tree = Tree {
            root: row,
            head: Head::OwnRow,
            tabbable: Memo::new(move |_| row),
            hooks,
            first: RwSignal::new(None),
        };
        let editor = Some(Editor { placeholder: "", send });
        let models = Models::default();
        let facts = Facts { shown: vec![], openable: false, cycle: None, editor, activate: None, models };
        state.facts.update_value(|all| {
            all.insert(row, facts);
        });
        let send_written = |words: &str| {
            state.drafts.update(|drafts| {
                drafts.insert(row, words.into());
            });
            state.send(tree, row);
            Executor::poll_local();
            (std::mem::take(&mut *SENT.lock().unwrap()), state.drafts.with(|drafts| drafts.get(&row).cloned()))
        };
        assert_eq!(send_written(" The bottom one.\n"), (vec![], Some(" The bottom one.\n".into())));
        assert_eq!(send_written("The top one.").0, ["The top one."]);
        sending_again.set(None);
        assert_eq!(send_written("The bottom one.").0, ["The bottom one."]);
    }
}
