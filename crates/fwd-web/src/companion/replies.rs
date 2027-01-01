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
//! Each shows in its own box while the page has that. Without it, it stands under the page's title, with
//! its words, what became of it, and "open", which opens what it was written in over the page, until the
//! person is done with it (`replies/apart.rs`).

mod apart;

pub use apart::RepliesApart;

use super::record::answer_of;
use crate::thread::{EmptyBox, ReplyEnded, Sender, Sending};
use crate::{message_row, session};
use ankurah::EntityId;
use fwd_core::session_view::{Document, List};
use std::collections::BTreeMap;

/// What the person wrote from this page, in answer to questions and beneath what is in the panel, and the
/// daemon has not confirmed.
#[derive(Default)]
pub struct Replies {
    /// What is typed in the Answer of each question's row, by the question.
    typed: BTreeMap<EntityId, Typed>,
    sent: BTreeMap<SentReply, Reply>,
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

/// A reply sent from this page, by what it answers, the box it was sent from, and which one from there it is,
/// since another may be sent from the box while one is being sent again.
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
    /// A box in the panel over the page, beneath `opened`, the thing open there.
    Panel { opened: EntityId },
}

/// What a reply is named by where it stands apart.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum NamedBy {
    /// The message it answers: its title, as the page showed it when the reply was sent.
    Answered(String),
    /// What was open in the panel over its box, which is no message: its name as a sentence has it.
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
    pub ended: Option<anyhow::Error>,
    /// Whether a send of it ended unconfirmed, or one of the reply from the same box whose place it took, so
    /// that the page's own store may hold that one, whatever became of the sends after it.
    left_unconfirmed: bool,
    /// For one sent from the panel, what empties its box there, which holds the words by itself; the box of a
    /// question's row shows what is kept here.
    empty_box: Option<EmptyBox>,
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
        typed.or_else(|| Some(&self.sent_from_answer(question)?.words)).map_or("", String::as_str)
    }

    /// What is kept of the reply sent from the Answer of `question`, while anything is.
    pub fn sent_from_answer(&self, question: EntityId) -> Option<&Reply> {
        self.sent.iter().find(|(reply, _)| reply.is_from(question, SentFrom::Row)).map(|(_, kept)| kept)
    }

    /// `words` are sent from the Answer of `question`, titled `title`: as which reply, or as none where one from
    /// the same box is being sent already. They take the place of one from it that ended unconfirmed.
    pub fn start(&mut self, question: EntityId, title: String, words: String) -> Option<SentReply> {
        if self.sent_from_answer(question).is_some_and(Reply::sending) {
            return None;
        }
        let left_unconfirmed = self.sent_from_answer(question).is_some_and(|before| before.left_unconfirmed);
        self.let_ended_go(question, SentFrom::Row);
        let (named, send) = (NamedBy::Answered(title), message_row::send_followed_reply);
        let reply = Reply { named, words, send, ended: None, left_unconfirmed, empty_box: None };
        Some(self.keep(question, SentFrom::Row, reply))
    }

    fn keep(&mut self, to: EntityId, from: SentFrom, kept: Reply) -> SentReply {
        self.count += 1;
        let reply = SentReply { to, from, number: self.count };
        self.sent.insert(reply, kept);
        reply
    }

    /// Forgets the reply to `to` from the box `from` that ended, as another from there takes its place. One
    /// that is being sent again has yet to end, and is left as it is.
    fn let_ended_go(&mut self, to: EntityId, from: SentFrom) {
        self.sent.retain(|reply, kept| !reply.is_from(to, from) || kept.sending());
    }

    /// The reply `reply`, which ended unconfirmed, is sent again: whether it is, which it is unless it is being
    /// sent already or is kept no more.
    pub fn start_again(&mut self, reply: SentReply) -> bool {
        self.sent.get_mut(&reply).is_some_and(|reply| reply.ended.take().is_some())
    }

    /// The reply `reply` ended with `outcome`: one the daemon confirmed is done with, and any other is
    /// kept, with why, until the person dismisses it.
    pub fn end(&mut self, reply: SentReply, outcome: anyhow::Result<()>) {
        match outcome {
            Ok(()) => self.let_go(reply),
            Err(why) => {
                if let Some(reply) = self.sent.get_mut(&reply) {
                    reply.left_unconfirmed |= session::left_unconfirmed(&why);
                    reply.ended = Some(why);
                }
            }
        }
    }

    /// A reply named by `named` ended, sent from a box in the panel while `opened` was open there. One left
    /// unconfirmed is kept; one that was refused wrote nothing, and is its box's alone. One that was confirmed
    /// ends what was kept of an earlier one from the same box, whose words, where they are there yet, stay. One
    /// from that box which is being sent again is neither: what becomes of it is told when it ends ([`Self::end`]).
    pub fn ended_in_panel(&mut self, opened: EntityId, named: NamedBy, ended: ReplyEnded) {
        let (to, from) = (ended.to, SentFrom::Panel { opened });
        match ended.outcome {
            Ok(()) => self.let_ended_go(to, from),
            Err(why) if session::left_unconfirmed(&why) => {
                let ReplyEnded { words, send, empty_box, .. } = ended;
                let kept =
                    Reply { named, words, send, ended: Some(why), left_unconfirmed: true, empty_box: Some(empty_box) };
                self.let_ended_go(to, from);
                self.keep(to, from, kept);
            }
            Err(_) => {}
        }
    }

    /// The person is done with `apart`.
    pub fn dismiss(&mut self, apart: KeptApart) {
        match apart {
            KeptApart::Typed(question) => {
                self.typed.remove(&question);
            }
            KeptApart::Sent(reply) => self.let_go(reply),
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
        if let Some(empty_box) = kept.empty_box {
            empty_box();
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

    /// Whether `words`, written under `to` in the thread of `opened` in the panel, are a reply that is being
    /// sent again.
    pub fn sends_again_from_panel(&self, opened: EntityId, to: EntityId, words: &str) -> bool {
        let from = SentFrom::Panel { opened };
        self.sent.iter().any(|(reply, kept)| reply.is_from(to, from) && kept.sending() && kept.words == words)
    }

    /// Whether `words` are those of a reply kept here that was sent from the thread of `opened` in the panel.
    pub fn keeps_from_panel(&self, opened: EntityId, words: &str) -> bool {
        let from = SentFrom::Panel { opened };
        self.sent.iter().any(|(reply, kept)| reply.from == from && kept.words == words)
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
            let is_sent = self.sent_from_answer(**question).is_some_and(|reply| reply.is_written_in(&typed.words));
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

    /// Whether a box that holds `written` holds it.
    fn is_written_in(&self, written: &str) -> bool {
        self.words == written.trim()
    }

    /// Whether it is being sent.
    pub fn sending(&self) -> bool {
        self.ended.is_none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::anyhow;
    use fwd_core::project_graph::ProjectGraphError;
    use fwd_core::session_view::{Action, Input, ListKind, Prominence, Row, RowKind, TITLE, WAITING_THRESHOLD};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    fn id(n: u8) -> EntityId {
        EntityId::from_bytes([n; 32])
    }

    /// A document whose questions `asking` wait on the person, each with the document's Answer.
    fn waiting_on(asking: &[u8]) -> Document {
        let answer = Action {
            label: "Answer".into(),
            args: Vec::new(),
            input: Some(Input { prompt: "Your answer".into(), multiline: true, default: None }),
            act: fwd_core::session_view::Act::Answer,
            by: id(1),
        };
        let row = |n: &u8| Row {
            id: id(*n),
            kind: RowKind::Ask,
            title: String::new(),
            title_is_cut: false,
            priority: None,
            about: None,
            agent: None,
            hold_reason: None,
            tags: Vec::new(),
            lines: Vec::new(),
            attribution: None,
            holders: None,
            path: None,
            actions: vec![answer.clone()],
        };
        let waits = List {
            section: ListKind::WaitsOnYou,
            prominence: Prominence::Secondary,
            title: String::new(),
            lines: Vec::new(),
            shown: asking.len(),
            of: asking.len(),
            over: false,
            threshold: WAITING_THRESHOLD,
            blockers: None,
            more: (),
            agents: Vec::new(),
            records: asking.iter().map(row).collect(),
        };
        Document { title: TITLE.into(), page: None, companion: None, lines: Vec::new(), sections: vec![waits] }
    }

    const QUESTION: &str = "Which shelf takes the atlas?";

    /// `words` are sent from the Answer of `question`.
    fn answer(replies: &mut Replies, question: u8, words: &str) -> SentReply {
        replies.start(id(question), QUESTION.into(), words.into()).expect("nothing else is being sent from it")
    }

    /// The page with the questions `asking` in its rows and nothing in the panel.
    fn apart(replies: &Replies, asking: &[u8]) -> Vec<KeptApart> {
        replies.apart(Some(&waiting_on(asking)), &[])
    }

    /// A reply the daemon has not confirmed is kept, with its words and why, after its question
    /// leaves the document, as the page's next read makes it leave when it takes the page's own copy
    /// of the reply for the person's answer, and shows apart from the rows from then on, until the
    /// person dismisses it; while its question's row is drawn, the row shows it instead. A reply
    /// being sent is not sent twice, and one the daemon confirmed is done with at once.
    #[test]
    fn a_reply_the_daemon_has_not_confirmed_outlives_its_questions_row_until_the_person_dismisses_it() {
        let mut replies = Replies::default();
        let sent = answer(&mut replies, 1, "The bottom one.");
        assert_eq!(replies.start(id(1), QUESTION.into(), "The bottom one.".into()), None, "sent twice");
        assert_eq!(apart(&replies, &[1, 2]), [], "shown apart while its row is drawn");
        replies.end(sent, Err(anyhow!("it may or may not have reached the daemon")));
        assert_eq!(apart(&replies, &[2]), [KeptApart::Sent(sent)], "gone with its question's row");
        let kept = replies.get(sent).expect("the reply is kept");
        assert_eq!(kept.words, "The bottom one.");
        assert_eq!(
            kept.ended.as_ref().map(ToString::to_string).as_deref(),
            Some("it may or may not have reached the daemon")
        );
        replies.dismiss(KeptApart::Sent(sent));
        assert!(replies.get(sent).is_none() && apart(&replies, &[2]).is_empty(), "kept once dismissed");

        let sent = answer(&mut replies, 2, "Yes.");
        replies.end(sent, Ok(()));
        assert!(replies.get(sent).is_none(), "a reply the daemon confirmed is kept");
    }

    /// The person types in the Answer of question 1 and then answers it over the page, so that its row goes
    /// with the box: what they typed stands apart until they dismiss it, and is in the box again where the
    /// question comes back. An Answer left empty, or blank, leaves nothing.
    #[test]
    fn what_was_typed_in_an_answer_outlives_its_questions_row_until_the_person_dismisses_it() {
        let mut replies = Replies::default();
        replies.type_answer(id(1), QUESTION.into(), "The bottom one, since ".into());
        replies.type_answer(id(2), QUESTION.into(), " \n".into());
        replies.type_answer(id(3), QUESTION.into(), String::new());
        assert_eq!(apart(&replies, &[1, 2, 3]), [], "shown apart while its row is drawn");
        assert_eq!(apart(&replies, &[]), [KeptApart::Typed(id(1))]);
        assert_eq!(replies.in_answer(id(1)), "The bottom one, since ");
        replies.dismiss(KeptApart::Typed(id(1)));
        assert_eq!((apart(&replies, &[]), replies.in_answer(id(1))), (vec![], ""), "kept once dismissed");
    }

    /// An answer is sent from its question's row, whose box keeps the words, and the row goes: the words
    /// stand apart once, as the reply. Typed on meanwhile, the new words stand beside the reply, and stay
    /// when the daemon confirms it; the same words go with it.
    #[test]
    fn what_was_sent_from_an_answer_does_not_stand_apart_as_typed_too() {
        for (typed_since, typed_apart) in [("Yes.", false), (" Yes.\n", false), ("Yes. And the globe?", true)] {
            let mut replies = Replies::default();
            replies.type_answer(id(1), QUESTION.into(), "Yes.".into());
            let sent = answer(&mut replies, 1, "Yes.");
            replies.type_answer(id(1), QUESTION.into(), typed_since.into());
            let typed = typed_apart.then_some(KeptApart::Typed(id(1)));
            let both: Vec<_> = [KeptApart::Sent(sent)].into_iter().chain(typed).collect();
            assert_eq!(apart(&replies, &[]), both, "{typed_since:?}");
            replies.end(sent, Ok(()));
            assert_eq!(apart(&replies, &[]), Vec::from_iter(typed), "{typed_since:?}, confirmed");
            assert_eq!(replies.in_answer(id(1)), if typed_apart { typed_since } else { "" });
        }
    }

    /// A reply of "The bottom one." to question 1, sent from its thread in the panel, that ended for the reason
    /// `why`, or was confirmed.
    fn ended(why: Option<anyhow::Error>, empty_box: EmptyBox) -> ReplyEnded {
        let (words, send) = ("The bottom one.".into(), message_row::send_followed_reply);
        ReplyEnded { to: id(1), words, outcome: why.map_or(Ok(()), Err), send, empty_box }
    }

    fn question() -> NamedBy {
        NamedBy::Answered(QUESTION.into())
    }

    /// A reply from the panel stands apart unconfirmed, and its box there still has the words. The box is
    /// emptied once the person is done with the reply on the page: when it is dismissed, or sent again and
    /// confirmed, and not while it is sent again or where that is unconfirmed too. One that the box itself
    /// sends, and that is confirmed, leaves the box to itself.
    #[test]
    fn the_box_of_a_reply_from_the_panel_is_emptied_once_the_page_is_done_with_the_reply() {
        let unconfirmed = || ProjectGraphError::MayNotHaveReached(None).into();
        let kept = || {
            let (mut replies, emptied) = (Replies::default(), Arc::new(AtomicBool::new(false)));
            let empty_box = {
                let emptied = emptied.clone();
                move || emptied.store(true, Ordering::Relaxed)
            };
            replies.ended_in_panel(id(1), question(), ended(Some(unconfirmed()), Arc::new(empty_box)));
            let [KeptApart::Sent(reply)] = apart(&replies, &[])[..] else { panic!("it does not stand apart") };
            (replies, reply, move || emptied.load(Ordering::Relaxed))
        };
        let (mut replies, reply, emptied) = kept();
        replies.dismiss(KeptApart::Sent(reply));
        assert!(emptied(), "dismissed");

        let (mut replies, reply, emptied) = kept();
        assert!(replies.start_again(reply));
        assert!(!replies.start_again(reply), "it is being sent");
        replies.end(reply, Err(unconfirmed()));
        assert!(!emptied() && apart(&replies, &[]) == [KeptApart::Sent(reply)], "unconfirmed again");
        assert!(replies.start_again(reply));
        replies.end(reply, Ok(()));
        assert!(emptied() && apart(&replies, &[]).is_empty(), "sent again and confirmed");

        let (mut replies, _, emptied) = kept();
        replies.ended_in_panel(id(1), question(), ended(None, Arc::new(|| ())));
        assert!(!emptied() && apart(&replies, &[]).is_empty(), "the box sent one that was confirmed");
    }

    /// "The bottom one." is being sent again from where it stands apart, and the person opens its thread: its box
    /// there, which has the words back, does not send them meanwhile, and takes others, as the box beneath
    /// another message takes the same. "The top one." is sent from the box and ends first, confirmed or not: the
    /// first is left as it is, and once it is confirmed it goes from its box, while the other, where that was not
    /// confirmed, is kept beside it.
    #[test]
    fn a_reply_being_sent_again_is_not_sent_from_its_box_nor_ended_by_another_from_there() {
        let unconfirmed = || ProjectGraphError::MayNotHaveReached(None).into();
        for other in [None, Some(unconfirmed())] {
            let other_is_kept = other.is_some();
            let (mut replies, emptied) = (Replies::default(), Arc::new(AtomicBool::new(false)));
            let empty_box = {
                let emptied = emptied.clone();
                move || emptied.store(true, Ordering::Relaxed)
            };
            replies.ended_in_panel(id(1), question(), ended(Some(unconfirmed()), Arc::new(empty_box)));
            let [KeptApart::Sent(first)] = apart(&replies, &[])[..] else { panic!("it does not stand apart") };
            let is_held = |replies: &Replies, to, words| replies.sends_again_from_panel(id(1), id(to), words);
            assert!(!is_held(&replies, 1, "The bottom one."), "held before it is sent again");
            assert!(replies.start_again(first));
            assert!(is_held(&replies, 1, "The bottom one."));
            assert!(!is_held(&replies, 1, "The top one.") && !is_held(&replies, 2, "The bottom one."));

            let top = ReplyEnded { words: "The top one.".into(), ..ended(other, Arc::new(|| ())) };
            replies.ended_in_panel(id(1), question(), top);
            assert!(replies.get(first).is_some_and(Reply::sending), "the other's end is taken for its own");
            replies.end(first, Ok(()));
            assert!(emptied.load(Ordering::Relaxed), "it stays at its box as not sent");
            let kept: Vec<_> = replies.sent.values().map(|kept| kept.words.as_str()).collect();
            assert_eq!(kept, if other_is_kept { vec!["The top one."] } else { vec![] });
        }
    }

    /// A reply is sent from the panel, in the thread of question 1, and the connection drops: its box there
    /// has it while the question is open, and it stands apart once the panel has closed, whether or not the
    /// question's row is drawn, until it is dismissed or the same box sends one that the daemon confirms. One
    /// that was refused wrote nothing, and is not kept.
    #[test]
    fn a_reply_left_unconfirmed_in_the_panel_stands_apart_once_the_panel_has_closed() {
        let ended = |why: Option<anyhow::Error>| ended(why, Arc::new(|| ()));
        let unconfirmed = || ended(Some(ProjectGraphError::MayNotHaveReached(None).into()));
        let mut replies = Replies::default();
        replies.ended_in_panel(id(1), question(), ended(Some(ProjectGraphError::NotConnected.into())));
        assert_eq!(apart(&replies, &[]), [], "it was refused");

        for done_with in ["dismissed", "confirmed"] {
            replies.ended_in_panel(id(1), question(), unconfirmed());
            assert_eq!(replies.apart(Some(&waiting_on(&[])), &[id(1)]), [], "shown apart while its box is");
            let [KeptApart::Sent(reply)] = apart(&replies, &[1])[..] else { panic!("gone with the panel") };
            assert_eq!(apart(&replies, &[]), [KeptApart::Sent(reply)]);
            let kept = replies.get(reply).unwrap();
            assert_eq!((&kept.named, kept.words.as_str()), (&question(), "The bottom one."));
            assert_eq!(replies.in_answer(id(1)), "", "the row's box has the panel's words");
            assert!(replies.unconfirmed_in(|at| at == id(1)) && !replies.unconfirmed_in(|at| at == id(2)));
            match done_with {
                "dismissed" => replies.dismiss(KeptApart::Sent(reply)),
                _ => replies.ended_in_panel(id(1), question(), ended(None)),
            }
            assert_eq!(apart(&replies, &[]), [], "{done_with}");
        }
    }

    /// Two replies are sent beneath task 7 in the panel, a comment on it and an answer to message 1 in its
    /// thread, and the connection drops: once the panel has closed each stands apart, named by the task, with
    /// "open" leading there, and the task's thread has the note until both are dismissed; message 2 has none.
    /// While the task is open neither stands apart, and one that was refused never does.
    #[test]
    fn a_reply_left_unconfirmed_beneath_a_task_stands_apart_once_the_panel_has_closed() {
        let task = || NamedBy::Opened("“Ship it”".into());
        let ended = |to, why: ProjectGraphError| ReplyEnded { to: id(to), ..ended(Some(why.into()), Arc::new(|| ())) };
        let mut replies = Replies::default();
        replies.ended_in_panel(id(7), task(), ended(7, ProjectGraphError::NotConnected));
        assert!(apart(&replies, &[]).is_empty() && !replies.unconfirmed_in(|at| at == id(7)), "it was refused");

        for to in [1, 7] {
            replies.ended_in_panel(id(7), task(), ended(to, ProjectGraphError::MayNotHaveReached(None)));
        }
        assert_eq!(replies.apart(Some(&waiting_on(&[1])), &[id(7)]), [], "shown apart while their boxes are");
        let kept = apart(&replies, &[1]);
        assert_eq!(kept.len(), 2, "{kept:?}");
        assert!(!replies.unconfirmed_in(|at| at == id(2)));
        for (kept, to) in kept.into_iter().zip([1, 7]).rev() {
            let KeptApart::Sent(reply) = kept else { panic!("{kept:?} was sent") };
            assert_eq!((reply.to, reply.opened()), (id(to), id(7)));
            assert_eq!(replies.get(reply).map(|reply| &reply.named), Some(&task()));
            assert!(replies.unconfirmed_in(|at| at == id(7)));
            replies.dismiss(kept);
        }
        assert!(apart(&replies, &[1]).is_empty() && !replies.unconfirmed_in(|at| at == id(7)), "kept once dismissed");
    }
}
