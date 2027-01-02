//! What the person wrote from the companion view, in answer to a question or beneath another thing in its
//! panel, and the daemon has not confirmed, kept by the page for as long as that is so, whatever becomes of
//! the box it was written in:
//!
//! - what is typed in the Answer of a question's row and not sent, since the row leaves the document with
//!   its box once the question is answered elsewhere, over the page or in another view;
//! - a reply from the moment it is sent from a question's row, and one sent from the panel over the page,
//!   beneath a message, a task, a ruling or a highlight, whose end left it unconfirmed, until the daemon
//!   confirms it. A reply the connection's drop left unconfirmed may have gone to the page's own store
//!   alone, and Ankurah's fetch returns what that store matches as well as what the daemon holds, so the
//!   page's next read takes the reply for the person's answer and drops the question's row.
//!
//! The same words under the same thing are the same reply, whichever box sends them: once the daemon has
//! them, each box they were sent from is done with them. Other words from its box do not end a reply that was
//! left unconfirmed. One that was refused wrote nothing: where the person changes it in its question's Answer
//! and sends that, it gives place to what they sent.
//!
//! Each shows in its own box while the page has that. A reply from a question's row stands beside its Answer
//! where that held other words as its write failed, as a text does beside any box of the page
//! (`thread/unsent.rs`), or where it was left unconfirmed and the Answer sent others since. One from the panel
//! stands in the level it was sent from while its box there does not hold it (`replies/out_of_box.rs`). Without its
//! box, and once what it was sent in is not open, each stands under the page's title, with its words, what became
//! of it, and "open", which opens what it was written in over the page, until the person is done with it
//! (`replies/apart.rs`).

mod apart;
mod out_of_box;

pub use apart::{RepliesApart, RepliesBesideAnswer};
pub use out_of_box::OutOfBox;

use super::record::answer_of;
use crate::thread::{ReplyBox, ReplyEnded, Sender, Sending};
use crate::{message_row, session};
use ankurah::EntityId;
use fwd_core::session_view::{Document, List};
use std::collections::BTreeMap;

/// What the page keeps of the person's own words until the daemon has them, in answer to questions and beneath what
/// is in the panel: so that none is lost with the box it was written in, and no reply goes twice.
#[derive(Default)]
pub struct Replies {
    /// What is typed in the Answer of each question's row, by the question.
    typed: BTreeMap<EntityId, Typed>,
    sent: BTreeMap<SentReply, Reply>,
    /// The replies that a box in the panel is sending, by what each is written under, with its words. The page keeps
    /// nothing else of one before it has ended.
    sent_in_panel: Vec<(EntityId, String)>,
    /// How many sent ones have been kept, which numbers the next.
    count: usize,
}

/// What is typed in a question's Answer.
#[derive(Debug)]
struct Typed {
    /// The title of the question, as its row showed it then.
    title: String,
    words: String,
}

/// A reply sent from this page, by what it was written under, where it was sent from, and which one from there it
/// is, since another may be sent from there while one is being sent again.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct SentReply {
    /// What it was written under: a question or another message, or the task, ruling or highlight open in the
    /// panel.
    pub to: EntityId,
    from: SentFrom,
    number: usize,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
enum SentFrom {
    /// The Answer of the question's row.
    Row,
    /// A box in the panel over the page, beneath `opened`, the thing open there. Two boxes there can be under the
    /// same thing, as where a highlight is opened in place beneath two messages: which of them it was sent from,
    /// [`Reply::panel_box`] says.
    Panel { opened: EntityId },
}

/// What a reply is named by where it stands apart.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum NamedBy {
    /// The message it answers: its title, as the page showed it when the reply was sent.
    Answered(String),
    /// What was open in the panel over its box, where that is no message or the reply answers none: its name as a
    /// sentence has it.
    Opened(String),
}

/// What the page keeps of a reply sent from it.
pub struct Reply {
    named: NamedBy,
    words: String,
    /// What sends it, as its box did.
    send: Sender,
    /// None while it is being sent; then the error it ended with, which says why the daemon has not
    /// confirmed it.
    ended: Option<anyhow::Error>,
    /// Whether a send of it ended unconfirmed, or one of the reply from the same box whose place it took, so
    /// that the page's own store may hold that one, whatever became of the sends after it.
    left_unconfirmed: bool,
    /// Whether it stands beside the Answer it was sent from, which held other words as its write failed, or sent
    /// others after it was left unconfirmed.
    beside_answer: bool,
    /// For one sent from the panel, its box there, which holds the words by itself; the box of a question's row
    /// shows what is kept here.
    panel_box: Option<ReplyBox>,
}

/// Something kept here whose box the page does not have now.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum KeptApart {
    /// What was typed in the Answer of this question.
    Typed(EntityId),
    Sent(SentReply),
}

impl Replies {
    /// `words` are typed in the Answer of the question `question`, titled `title`, in place of what was.
    pub fn type_answer(&mut self, question: EntityId, title: String, words: String) {
        self.typed.insert(question, Typed { title, words });
    }

    /// What the Answer of `question` holds: what is typed in it, or else the words of the reply sent from it.
    pub fn in_answer(&self, question: EntityId) -> &str {
        let typed = self.typed.get(&question).map(|typed| &typed.words);
        typed.or_else(|| Some(&self.reply_in_answer(question)?.words)).map_or("", String::as_str)
    }

    fn row_replies(&self, question: EntityId) -> impl Iterator<Item = (SentReply, &Reply)> {
        self.sent
            .iter()
            .map(|(reply, kept)| (*reply, kept))
            .filter(move |(reply, _)| reply.is_from(question, SentFrom::Row))
    }

    /// What is kept of the reply sent from the Answer of `question` which that shows itself, while anything is.
    pub fn reply_in_answer(&self, question: EntityId) -> Option<&Reply> {
        self.row_replies(question).map(|(_, kept)| kept).find(|kept| !kept.beside_answer)
    }

    /// The replies that stand beside the Answer of `question`.
    pub fn beside_answer(&self, question: EntityId) -> Vec<SentReply> {
        self.row_replies(question).filter(|(_, kept)| kept.beside_answer).map(|(reply, _)| reply).collect()
    }

    /// Whether `words` are not sent from the Answer of `question` now: the last ones from it are being sent, or
    /// they are a reply that is being sent from elsewhere.
    pub fn is_answer_held(&self, question: EntityId, words: &str) -> bool {
        self.is_answer_being_sent(question) || self.is_sending(question, words)
    }

    /// Whether what was sent last from the Answer of `question` is being sent.
    pub fn is_answer_being_sent(&self, question: EntityId) -> bool {
        self.reply_in_answer(question).is_some_and(Reply::sending)
    }

    /// Whether `words` under `to` are a reply that is being sent: from its question's row, from a box in the panel,
    /// or again from where the page shows it.
    pub fn is_sending(&self, to: EntityId, words: &str) -> bool {
        self.is_sent_in_panel(to, words) || self.same_as(to, words).any(|(_, kept)| kept.sending())
    }

    /// Whether a box in the panel is sending `words` under `to`.
    fn is_sent_in_panel(&self, to: EntityId, words: &str) -> bool {
        self.sent_in_panel.iter().any(|(at, sent)| *at == to && sent == words.trim())
    }

    /// What is kept of the reply that `words` under `to` are, for each box it was sent from.
    fn same_as<'a>(&'a self, to: EntityId, words: &'a str) -> impl Iterator<Item = (SentReply, &'a Reply)> {
        self.sent
            .iter()
            .map(|(reply, kept)| (*reply, kept))
            .filter(move |(reply, kept)| reply.to == to && kept.is_written_in(words))
    }

    /// `words` are sent from the Answer of `question`, titled `title`: as which reply, or as none where they are
    /// held ([`Self::is_answer_held`]). They take the place of the same words sent from there before, and of a
    /// reply that the Answer shows and that was refused, which the person changed there into these. One that was
    /// left unconfirmed may have arrived, and stands beside the Answer from then on.
    pub fn start(&mut self, question: EntityId, title: String, words: String) -> Option<SentReply> {
        if self.is_answer_held(question, &words) {
            return None;
        }
        let left_unconfirmed = self.give_place(question, SentFrom::Row, &words);
        self.sent.retain(|reply, other| {
            if reply.is_from(question, SentFrom::Row) && !other.beside_answer {
                other.beside_answer = other.left_unconfirmed;
                return other.beside_answer;
            }
            true
        });
        let (named, send) = (NamedBy::Answered(title), message_row::send_followed_reply);
        let reply = Reply { named, words, send, ended: None, left_unconfirmed, beside_answer: false, panel_box: None };
        Some(self.keep(question, SentFrom::Row, reply))
    }

    fn keep(&mut self, to: EntityId, from: SentFrom, kept: Reply) -> SentReply {
        self.count += 1;
        let reply = SentReply { to, from, number: self.count };
        self.sent.insert(reply, kept);
        reply
    }

    /// Forgets the reply that is `words` under `to` from the box `from`, as the same one from there takes its
    /// place, and answers whether a send of it was left unconfirmed.
    fn give_place(&mut self, to: EntityId, from: SentFrom, words: &str) -> bool {
        let mut left_unconfirmed = false;
        self.sent.retain(|reply, kept| {
            let goes = reply.is_from(to, from) && kept.is_written_in(words);
            left_unconfirmed |= goes && kept.left_unconfirmed;
            !goes
        });
        left_unconfirmed
    }

    /// The reply `reply`, which ended unconfirmed, is sent again: whether it is, which it is unless it is being
    /// sent already or is kept no more.
    pub fn start_again(&mut self, reply: SentReply) -> bool {
        self.sent.get_mut(&reply).is_some_and(|reply| reply.ended.take().is_some())
    }

    /// The reply `reply` ended with `outcome`: one the daemon confirmed is done with ([`Self::confirmed`]), and
    /// any other is kept, with why, until the person dismisses it. As with any text whose write failed
    /// (`thread/unsent.rs`), the Answer of a question's row shows one sent from there again where nothing is
    /// typed in it, and where other words are, they stay and the reply stands beside them.
    pub fn end(&mut self, reply: SentReply, outcome: anyhow::Result<()>) {
        let Some(kept) = self.sent.get_mut(&reply) else { return };
        match outcome {
            Ok(()) => {
                let words = kept.words.clone();
                self.confirmed(reply.to, &words);
            }
            Err(why) => {
                log_cause(&why);
                kept.left_unconfirmed |= session::left_unconfirmed(&why);
                kept.ended = Some(why);
                if reply.from != SentFrom::Row || kept.beside_answer {
                    return;
                }
                let Some(typed) = self.typed.get(&reply.to) else { return };
                if typed.words.trim().is_empty() {
                    self.typed.remove(&reply.to);
                } else {
                    kept.beside_answer = !kept.is_written_in(&typed.words);
                }
            }
        }
    }

    /// A box in the panel begins to send `words` under `to`, which no other box sends until that has ended
    /// ([`Self::ended_in_panel`]).
    pub fn start_in_panel(&mut self, to: EntityId, words: String) {
        self.sent_in_panel.push((to, words));
    }

    /// A reply ended, sent from a box in the panel while `opened` was open there. One left unconfirmed is kept,
    /// which this answers, and only then is it asked what it is `named` by; one that was refused wrote nothing, and
    /// is its box's alone, unless an earlier send of it from there was left unconfirmed: that is kept yet, with the
    /// later reason and the box that sent it now, which may be another than the first was. Once one is confirmed,
    /// what is kept of the same reply is done with ([`Self::confirmed`]).
    pub fn ended_in_panel(&mut self, opened: EntityId, named: impl FnOnce() -> NamedBy, ended: ReplyEnded) -> bool {
        let (to, from) = (ended.to, SentFrom::Panel { opened });
        self.sent_in_panel.retain(|(at, words)| (*at, words) != (to, &ended.words));
        match ended.outcome {
            Ok(()) => self.confirmed(to, &ended.words),
            Err(why) if session::left_unconfirmed(&why) => {
                log_cause(&why);
                let ReplyEnded { words, send, sent_from, .. } = ended;
                let kept = Reply {
                    named: named(),
                    words,
                    send,
                    ended: Some(why),
                    left_unconfirmed: true,
                    beside_answer: false,
                    panel_box: Some(sent_from),
                };
                self.give_place(to, from, &kept.words);
                self.keep(to, from, kept);
                return true;
            }
            Err(why) => {
                let mut kept = self.sent.iter_mut();
                let kept = kept.find(|(reply, kept)| reply.is_from(to, from) && kept.is_written_in(&ended.words));
                if let Some((_, kept)) = kept {
                    log_cause(&why);
                    kept.ended = Some(why);
                    kept.panel_box = Some(ended.sent_from);
                    return true;
                }
            }
        }
        false
    }

    /// The person is done with `apart`. A reply beside an Answer goes alone: what that holds was typed there since,
    /// also where it is the same words.
    pub fn dismiss(&mut self, apart: KeptApart) {
        match apart {
            KeptApart::Typed(question) => {
                self.typed.remove(&question);
            }
            KeptApart::Sent(reply) if self.get(reply).is_some_and(|kept| kept.beside_answer) => {
                self.sent.remove(&reply);
            }
            KeptApart::Sent(reply) => self.let_go(reply),
        }
    }

    /// The daemon has the reply that is `words` under `to`, whichever box sent it last: what is kept of it goes,
    /// with its words in each box it was sent from.
    fn confirmed(&mut self, to: EntityId, words: &str) {
        let same: Vec<_> = self.same_as(to, words).map(|(reply, _)| reply).collect();
        for reply in same {
            self.let_go(reply);
        }
    }

    /// Forgets `reply`, and its words in the box it was sent from, which would else send them twice, unless
    /// something new was typed there since.
    fn let_go(&mut self, reply: SentReply) {
        let Some(kept) = self.sent.remove(&reply) else { return };
        if reply.from == SentFrom::Row
            && self.typed.get(&reply.to).is_some_and(|typed| kept.is_written_in(&typed.words))
        {
            self.typed.remove(&reply.to);
        }
        if let Some(panel_box) = kept.panel_box {
            (panel_box.empty)();
        }
    }

    /// What is kept of `reply`, while anything is.
    pub fn get(&self, reply: SentReply) -> Option<&Reply> {
        self.sent.get(&reply)
    }

    /// Whether a thread may hold this page's own copy of a reply kept here, which the daemon never had: a send
    /// of it was left unconfirmed, and what it was written under, or what was open then, is in the thread, which
    /// `in_thread` says of either.
    pub fn unconfirmed_in(&self, in_thread: impl Fn(EntityId) -> bool) -> bool {
        self.sent
            .iter()
            .any(|(reply, kept)| kept.left_unconfirmed && (in_thread(reply.to) || in_thread(reply.opened())))
    }

    /// The replies kept here that were sent from the panel.
    pub fn kept_from_panel(&self) -> Vec<SentReply> {
        self.sent.keys().copied().filter(|reply| matches!(reply.from, SentFrom::Panel { .. })).collect()
    }

    /// Whether `words` are those of a reply kept here that was sent from the thread of `opened` in the panel.
    pub fn keeps_from_panel(&self, opened: EntityId, words: &str) -> bool {
        let from = SentFrom::Panel { opened };
        self.sent.iter().any(|(reply, kept)| reply.from == from && kept.words == words)
    }

    /// The replies kept here that were sent from the thread of `opened` in the panel and that no box drawn there
    /// holds, each with the id of its box where that `is_drawn`: one whose box is not is out of it whatever that
    /// holds, since what is made for a row of a thread outlives the row. Not one that is being sent from a box
    /// again, which shows it no more than any other text it sends. Read inside a closure, which then runs again as
    /// the boxes change.
    pub fn out_of_their_boxes(
        &self,
        opened: EntityId,
        is_drawn: impl Fn(&String) -> bool,
    ) -> impl Iterator<Item = (SentReply, Option<&String>)> {
        let from = SentFrom::Panel { opened };
        self.sent.iter().filter(move |(reply, _)| reply.from == from).filter_map(move |(reply, kept)| {
            let panel_box = kept.panel_box.as_ref()?;
            let drawn = Some(&panel_box.id).filter(|id| is_drawn(id));
            let is_in_sight = drawn.is_some() && (panel_box.holds)();
            let is_out = !is_in_sight && !self.is_sent_in_panel(reply.to, &kept.words);
            is_out.then_some((*reply, drawn))
        })
    }

    /// What is kept here whose box the page does not have: that of a question whose Answer `document` does
    /// not draw, and that of a thing in the panel which is not among `open`, the things open there.
    pub fn apart(&self, document: Option<&Document>, open: &[EntityId]) -> Vec<KeptApart> {
        let has_answer = |question: EntityId| {
            document.is_some_and(|d| {
                d.sections.iter().flat_map(List::rows).any(|r| r.id == question && answer_of(r).is_some())
            })
        };
        let has_box = |reply: &SentReply| match reply.from {
            SentFrom::Row => has_answer(reply.to),
            SentFrom::Panel { opened } => open.contains(&opened),
        };
        let typed = self.typed.iter().filter(|(question, typed)| {
            let is_blank = typed.words.trim().is_empty();
            let is_sent = self.row_replies(**question).any(|(_, kept)| kept.is_written_in(&typed.words));
            !is_blank && !has_answer(**question) && !is_sent
        });
        let sent = self.sent.keys().filter(|reply| !has_box(reply));
        sent.map(|reply| KeptApart::Sent(*reply))
            .chain(typed.map(|(question, _)| KeptApart::Typed(*question)))
            .collect()
    }
}

impl SentReply {
    fn is_from(self, to: EntityId, from: SentFrom) -> bool {
        self.to == to && self.from == from
    }

    /// What to open to see the thread it was sent to.
    fn opened(self) -> EntityId {
        match self.from {
            SentFrom::Row => self.to,
            SentFrom::Panel { opened } => opened,
        }
    }
}

impl Reply {
    /// Sends it as `me`'s under `to`, as its box did.
    pub fn sending_to(&self, me: EntityId, to: EntityId) -> Sending {
        (self.send)(me, to, self.words.clone())
    }

    /// Why the daemon has not confirmed it, once it has ended, in the outermost sentence of the error, as beside any
    /// box: the page's own, where it says one. What the library says beneath that goes to the console
    /// ([`log_cause`]).
    pub fn why_unconfirmed(&self) -> Option<String> {
        self.ended.as_ref().map(ToString::to_string)
    }

    /// Whether a box that holds `written` holds it.
    fn is_written_in(&self, written: &str) -> bool {
        self.words == written.trim()
    }

    /// Whether it is being sent.
    fn sending(&self) -> bool {
        self.ended.is_none()
    }
}

/// Logs why a reply kept here was not confirmed, with every sentence of the error, of which the page shows the
/// outermost alone and the person may be asked for the others.
fn log_cause(why: &anyhow::Error) {
    tracing::warn!("a reply was not confirmed: {why:#}");
}

#[cfg(test)]
mod tests;
