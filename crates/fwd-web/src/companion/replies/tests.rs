use super::*;
use anyhow::anyhow;
use fwd_core::project_graph::ProjectGraphError;
use fwd_core::session_view::{Action, Input, ListKind, Prominence, Row, RowKind, TITLE, WAITING_THRESHOLD};
use std::cell::Cell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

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
        age: None,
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

/// "The top one." is sent from the Answer of question 1, whose row stays, and "The bottom one." is typed there
/// before the first is refused: the first stands beside the Answer, which keeps what was typed, and stays
/// there as that is sent and confirmed. It goes once it is confirmed itself, sent again from beside the Answer
/// or from it, or dismissed, which leaves its words in the Answer where they were typed there again. Without
/// the row, each stands apart.
#[test]
fn a_reply_that_failed_stands_beside_an_answer_that_holds_other_words() {
    let refused = || anyhow!("the connection to the daemon is lost, so nothing was sent");
    for done_with in ["sent again", "typed and sent", "typed and dismissed", "dismissed"] {
        let mut replies = Replies::default();
        replies.type_answer(id(1), QUESTION.into(), "The top one.".into());
        let top = answer(&mut replies, 1, "The top one.");
        replies.type_answer(id(1), QUESTION.into(), "The bottom one.".into());
        assert_eq!(replies.beside_answer(id(1)), [], "it is being sent yet");
        replies.end(top, Err(refused()));
        assert_eq!((replies.beside_answer(id(1)), replies.in_answer(id(1))), (vec![top], "The bottom one."));
        assert!(replies.reply_in_answer(id(1)).is_none(), "its reason stands at the other's words");
        assert_eq!(apart(&replies, &[1]), [], "shown apart while its row is drawn");
        assert_eq!(apart(&replies, &[]), [KeptApart::Sent(top), KeptApart::Typed(id(1))]);

        let bottom = answer(&mut replies, 1, "The bottom one.");
        replies.end(bottom, Ok(()));
        assert_eq!((replies.beside_answer(id(1)), replies.in_answer(id(1))), (vec![top], ""));
        let kept = replies.get(top).expect("it is kept");
        assert_eq!((kept.words.as_str(), kept.ended.is_some()), ("The top one.", true));

        match done_with {
            "sent again" => {
                assert!(replies.start_again(top));
                let held = |words| replies.is_answer_held(id(1), words);
                assert!(held("The top one.") && !held("Neither."), "the Answer sends it as well");
                replies.end(top, Ok(()));
            }
            "typed and sent" => {
                let again = answer(&mut replies, 1, "The top one.");
                assert_eq!(replies.beside_answer(id(1)), [], "it stands twice");
                replies.end(again, Ok(()));
            }
            "typed and dismissed" => {
                replies.type_answer(id(1), QUESTION.into(), "The top one.".into());
                replies.dismiss(KeptApart::Sent(top));
                assert_eq!(replies.in_answer(id(1)), "The top one.", "the Answer is emptied with it");
                replies.type_answer(id(1), QUESTION.into(), String::new());
            }
            _ => replies.dismiss(KeptApart::Sent(top)),
        }
        assert_eq!((replies.beside_answer(id(1)), apart(&replies, &[])), (vec![], vec![]), "{done_with}");
    }
}

/// "The top one." was sent from the Answer of question 1, which shows it with why it was not confirmed, and the
/// person writes "The bottom one." in its place and sends that. The first stands beside the Answer from then on,
/// and the note with it, also once the other is confirmed, until it is confirmed itself.
#[test]
fn a_reply_in_an_answer_is_not_ended_by_other_words_sent_from_there() {
    let mut replies = Replies::default();
    let top = answer(&mut replies, 1, "The top one.");
    replies.end(top, Err(ProjectGraphError::MayNotHaveReached(None).into()));
    assert_eq!((replies.in_answer(id(1)), replies.beside_answer(id(1))), ("The top one.", vec![]));
    replies.type_answer(id(1), QUESTION.into(), "The bottom one.".into());
    let bottom = answer(&mut replies, 1, "The bottom one.");
    assert_eq!(replies.beside_answer(id(1)), [top], "being sent");
    replies.end(bottom, Ok(()));
    assert_eq!((replies.beside_answer(id(1)), replies.in_answer(id(1))), (vec![top], ""), "confirmed");
    assert!(replies.unconfirmed_in(|at| at == id(1)));
    assert!(replies.start_again(top));
    replies.end(top, Ok(()));
    assert!(replies.sent.is_empty());
}

/// "As [[shelves.md]] has it." was refused, for a file that fwd does not find from the page, and the Answer
/// shows it with why. The person corrects it there and sends that: nothing stands beneath the Answer while the
/// correction is being sent, and nothing is kept once that is confirmed and the row goes.
#[test]
fn a_refused_reply_gives_place_to_its_correction_from_the_answer() {
    let mut replies = Replies::default();
    let refused = answer(&mut replies, 1, "As [[shelves.md]] has it.");
    replies.end(refused, Err(anyhow!("no such file")));
    replies.type_answer(id(1), QUESTION.into(), "As the list of shelves has it.".into());
    let corrected = answer(&mut replies, 1, "As the list of shelves has it.");
    assert_eq!((replies.beside_answer(id(1)), apart(&replies, &[])), (vec![], vec![KeptApart::Sent(corrected)]));
    replies.end(corrected, Ok(()));
    assert!(replies.sent.is_empty() && apart(&replies, &[]).is_empty(), "the refused one is kept");
}

/// A reply is sent from the Answer of question 1 and taken out of it meanwhile. Refused, it is in the Answer
/// again, with why, and nothing stands beside that.
#[test]
fn a_reply_that_failed_is_back_in_an_answer_that_was_emptied() {
    let mut replies = Replies::default();
    let sent = answer(&mut replies, 1, "The top one.");
    replies.type_answer(id(1), QUESTION.into(), " ".into());
    replies.end(sent, Err(anyhow!("refused")));
    assert_eq!((replies.in_answer(id(1)), replies.beside_answer(id(1))), ("The top one.", vec![]));
    assert!(replies.reply_in_answer(id(1)).is_some_and(|reply| reply.ended.is_some()));
}

/// What empties a box in the panel.
type Empty = Arc<dyn Fn() + Send + Sync>;

/// A reply of "The bottom one." to question 1, sent from its thread in the panel, that ended for the reason
/// `why`, or was confirmed.
fn ended(why: Option<anyhow::Error>, empty: Empty) -> ReplyEnded {
    let sent_from = ReplyBox { id: "box".into(), holds: Arc::new(|| true), empty };
    let (words, send) = ("The bottom one.".into(), message_row::send_followed_reply);
    ReplyEnded { to: id(1), words, outcome: why.map_or(Ok(()), Err), send, sent_from }
}

fn question() -> NamedBy {
    NamedBy::Answered(QUESTION.into())
}

/// A reply from the panel stands apart unconfirmed, and its box there still has the words. The box is
/// emptied once the person is done with the reply on the page: when it is dismissed, or sent again and
/// confirmed, from there or from the box itself, and not while it is sent again or where that is unconfirmed
/// too.
#[test]
fn the_box_of_a_reply_from_the_panel_is_emptied_once_the_page_is_done_with_the_reply() {
    let unconfirmed = || ProjectGraphError::MayNotHaveReached(None).into();
    let kept = || {
        let (mut replies, emptied) = (Replies::default(), Arc::new(AtomicBool::new(false)));
        let empty = {
            let emptied = emptied.clone();
            move || emptied.store(true, Ordering::Relaxed)
        };
        replies.ended_in_panel(id(1), question, ended(Some(unconfirmed()), Arc::new(empty)));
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
    replies.ended_in_panel(id(1), question, ended(None, Arc::new(|| ())));
    assert!(emptied() && apart(&replies, &[]).is_empty(), "the box sent it, and it was confirmed");
}

/// "The bottom one." and "The top one.", from one box in the panel, are both left unconfirmed. The page is done
/// with the first, sent again or dismissed: the box is emptied of that, and not of the second, which stays kept.
#[test]
fn a_box_is_emptied_of_the_reply_that_the_page_is_done_with_and_not_of_another_from_there() {
    for first_is in ["sent again", "dismissed"] {
        let (mut replies, emptied_of) = (Replies::default(), Arc::new(Mutex::new(Vec::new())));
        for words in ["The bottom one.", "The top one."] {
            let emptied_of = emptied_of.clone();
            let empty = Arc::new(move || emptied_of.lock().unwrap().push(words));
            let why = ProjectGraphError::MayNotHaveReached(None).into();
            let reply = ReplyEnded { words: words.into(), ..ended(Some(why), empty) };
            replies.ended_in_panel(id(1), question, reply);
        }
        let [first, second] = replies.kept_from_panel()[..] else { panic!("both are kept") };
        if first_is == "dismissed" {
            replies.dismiss(KeptApart::Sent(first));
        } else {
            assert!(replies.start_again(first));
            replies.end(first, Ok(()));
        }
        assert_eq!(*emptied_of.lock().unwrap(), ["The bottom one."], "{first_is}");
        assert_eq!(replies.kept_from_panel(), [second], "{first_is}");
    }
}

/// "The bottom one." stands unconfirmed in its box in the panel, where the person then writes "The top one.",
/// which is confirmed in one case and left unconfirmed in the other: the first is kept, with the note over its
/// thread, until the daemon confirms it, sent again from the page or from its box.
#[test]
fn a_reply_from_the_panel_is_ended_only_by_one_of_the_same_words() {
    let unconfirmed = || ProjectGraphError::MayNotHaveReached(None).into();
    let nothing: Empty = Arc::new(|| ());
    for (other, from_its_box) in [(None, true), (Some(unconfirmed()), true), (None, false)] {
        let other_is_kept = other.is_some();
        let mut replies = Replies::default();
        replies.ended_in_panel(id(1), question, ended(Some(unconfirmed()), nothing.clone()));
        let [KeptApart::Sent(first)] = apart(&replies, &[])[..] else { panic!("it does not stand apart") };
        let top = ReplyEnded { words: "The top one.".into(), ..ended(other, nothing.clone()) };
        replies.ended_in_panel(id(1), question, top);
        assert!(replies.get(first).is_some() && replies.unconfirmed_in(|at| at == id(1)));
        if from_its_box {
            replies.ended_in_panel(id(1), question, ended(None, nothing.clone()));
        } else {
            assert!(replies.start_again(first));
            replies.end(first, Ok(()));
        }
        let kept: Vec<_> = replies.sent.values().map(|kept| kept.words.as_str()).collect();
        assert_eq!(kept, if other_is_kept { vec!["The top one."] } else { vec![] });
    }
}

/// "The bottom one." answers question 1, sent from its row and from its thread in the panel, and neither send
/// was confirmed. While either is sent again, the other box does not send the same words, and takes others.
/// Once it is confirmed from either, both are done with, and the boxes are emptied of it. The same words in
/// answer to question 2 are another reply.
#[test]
fn the_same_words_under_the_same_thing_are_one_reply_whichever_box_sends_them() {
    let unconfirmed = || ProjectGraphError::MayNotHaveReached(None).into();
    for confirmed_from in ["the row", "the panel"] {
        let (mut replies, emptied) = (Replies::default(), Arc::new(AtomicBool::new(false)));
        replies.type_answer(id(1), QUESTION.into(), "The bottom one.".into());
        let from_row = answer(&mut replies, 1, "The bottom one.");
        assert!(replies.is_sending(id(1), "The bottom one."), "its thread's box sends it as well");
        replies.end(from_row, Err(unconfirmed()));
        let empty = {
            let emptied = emptied.clone();
            move || emptied.store(true, Ordering::Relaxed)
        };
        replies.ended_in_panel(id(1), question, ended(Some(unconfirmed()), Arc::new(empty)));
        let other = answer(&mut replies, 2, "The bottom one.");
        replies.end(other, Err(unconfirmed()));
        let from_panel = replies.kept_from_panel()[0];
        assert!(!replies.is_sending(id(1), "The bottom one.") && !replies.is_answer_held(id(1), "The bottom one."));
        match confirmed_from {
            "the row" => {
                assert!(replies.start_again(from_row));
                assert!(replies.is_sending(id(1), "The bottom one.") && !replies.is_sending(id(1), "The top one."));
                replies.end(from_row, Ok(()));
            }
            _ => {
                assert!(replies.start_again(from_panel));
                let held = |words| replies.is_answer_held(id(1), words);
                assert!(held("The bottom one.") && !held("The top one."));
                replies.ended_in_panel(id(1), question, ended(None, Arc::new(|| ())));
            }
        }
        assert_eq!(apart(&replies, &[]), [KeptApart::Sent(other)], "{confirmed_from}");
        assert!(emptied.load(Ordering::Relaxed), "{confirmed_from}: it stays at its box as not sent");
        assert_eq!(replies.in_answer(id(1)), "", "{confirmed_from}");
    }
}

/// "The bottom one." is sent for the first time from a box in the panel, beneath question 1: until that has ended,
/// neither the question's row nor another box in the panel sends the same words, and both take others, as a box
/// beneath question 2 takes the same. The page shows nothing of it meanwhile. Once it was refused or left
/// unconfirmed, the others send it.
#[test]
fn a_reply_that_a_box_in_the_panel_is_sending_is_sent_from_no_other_box_until_it_has_ended() {
    for why in [ProjectGraphError::NotConnected, ProjectGraphError::MayNotHaveReached(None)] {
        let mut replies = Replies::default();
        replies.start_in_panel(id(1), "The bottom one.".into());
        assert!(replies.is_sending(id(1), " The bottom one.\n") && replies.is_answer_held(id(1), "The bottom one."));
        assert_eq!(replies.start(id(1), QUESTION.into(), "The bottom one.".into()), None);
        assert!(!replies.is_sending(id(1), "The top one.") && !replies.is_sending(id(2), "The bottom one."));
        assert!(apart(&replies, &[]).is_empty() && !replies.unconfirmed_in(|_| true));

        replies.ended_in_panel(id(1), question, ended(Some(why.into()), Arc::new(|| ())));
        assert!(!replies.is_sending(id(1), "The bottom one."));
        assert!(replies.start(id(1), QUESTION.into(), "The bottom one.".into()).is_some());
    }
}

/// "The bottom one." was left unconfirmed in its box in the panel, which sends it again and is refused: the page
/// keeps the one reply still, since the first may have arrived, with the later reason.
#[test]
fn a_reply_left_unconfirmed_in_the_panel_is_kept_with_the_later_reason_once_it_is_refused() {
    let mut replies = Replies::default();
    let nothing: Empty = Arc::new(|| ());
    assert!(!replies.ended_in_panel(id(1), question, ended(Some(anyhow!("refused")), nothing.clone())));
    let unconfirmed = ProjectGraphError::MayNotHaveReached(None).into();
    assert!(replies.ended_in_panel(id(1), question, ended(Some(unconfirmed), nothing.clone())));
    assert!(replies.ended_in_panel(id(1), question, ended(Some(anyhow!("refused")), nothing)));
    let [reply] = replies.kept_from_panel()[..] else { panic!("it is kept once") };
    assert_eq!(replies.get(reply).and_then(Reply::why_unconfirmed).as_deref(), Some("refused"));
    assert!(replies.unconfirmed_in(|at| at == id(1)));
}

/// A reply from the panel is confirmed, another is refused, and a third is left unconfirmed, sent once more and refused:
/// what it is named by is worked out as the third is kept, and at no other end.
#[test]
fn the_name_of_a_reply_from_the_panel_is_worked_out_only_once_it_is_kept() {
    let mut replies = Replies::default();
    let worked_out = Cell::new(0);
    let refused = || Some(anyhow!("refused"));
    for (why, in_all) in
        [(None, 0), (refused(), 0), (Some(ProjectGraphError::MayNotHaveReached(None).into()), 1), (refused(), 1)]
    {
        let named = || {
            worked_out.set(worked_out.get() + 1);
            question()
        };
        replies.ended_in_panel(id(1), named, ended(why, Arc::new(|| ())));
        assert_eq!(worked_out.get(), in_all);
    }
    let [reply] = replies.kept_from_panel()[..] else { panic!("it is kept once") };
    assert_eq!(replies.get(reply).map(|reply| &reply.named), Some(&question()));
}

/// "The bottom one." was left unconfirmed in a box in the panel that is empty now, and is out of it until the box
/// sends it again: it is not shown as unconfirmed while it is on its way, and is again once that ends so too.
/// In the level of another thing it is not out of a box.
#[test]
fn a_reply_is_not_out_of_its_box_while_that_sends_it_again() {
    let unconfirmed = || {
        let why = ProjectGraphError::MayNotHaveReached(None).into();
        let sent_from = ReplyBox { id: "box".into(), holds: Arc::new(|| false), empty: Arc::new(|| ()) };
        ReplyEnded { sent_from, ..ended(Some(why), Arc::new(|| ())) }
    };
    let mut replies = Replies::default();
    let out_of_its_box = |replies: &Replies, opened| -> Vec<String> {
        replies.out_of_their_boxes(id(opened), |_| true).filter_map(|(_, sent_from)| sent_from.cloned()).collect()
    };
    assert!(replies.ended_in_panel(id(1), question, unconfirmed()), "it is kept");
    assert_eq!((out_of_its_box(&replies, 1), out_of_its_box(&replies, 2)), (vec!["box".to_string()], vec![]));
    replies.start_in_panel(id(1), "The bottom one.".into());
    assert!(out_of_its_box(&replies, 1).is_empty(), "it is on its way");
    assert!(replies.ended_in_panel(id(1), question, unconfirmed()));
    assert_eq!(out_of_its_box(&replies, 1), ["box"]);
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
        let empty = {
            let emptied = emptied.clone();
            move || emptied.store(true, Ordering::Relaxed)
        };
        replies.ended_in_panel(id(1), question, ended(Some(unconfirmed()), Arc::new(empty)));
        let [KeptApart::Sent(first)] = apart(&replies, &[])[..] else { panic!("it does not stand apart") };
        let is_held = |replies: &Replies, to, words| replies.is_sending(id(to), words);
        assert!(!is_held(&replies, 1, "The bottom one."), "held before it is sent again");
        assert!(replies.start_again(first));
        assert!(is_held(&replies, 1, "The bottom one."));
        assert!(!is_held(&replies, 1, "The top one.") && !is_held(&replies, 2, "The bottom one."));

        let top = ReplyEnded { words: "The top one.".into(), ..ended(other, Arc::new(|| ())) };
        replies.ended_in_panel(id(1), question, top);
        assert!(replies.get(first).is_some_and(Reply::sending), "the other's end is taken for its own");
        replies.end(first, Ok(()));
        assert!(emptied.load(Ordering::Relaxed), "it stays at its box as not sent");
        let kept: Vec<_> = replies.sent.values().map(|kept| kept.words.as_str()).collect();
        assert_eq!(kept, if other_is_kept { vec!["The top one."] } else { vec![] });
    }
}

/// A reply is sent from the panel, in the thread of question 1, and the connection drops: its box there
/// has it while the question is open, and it stands apart once the panel has closed, whether or not the
/// question's row is drawn, until it is dismissed or the same box sends it once more and the daemon confirms
/// it. One that was refused wrote nothing, and is not kept.
#[test]
fn a_reply_left_unconfirmed_in_the_panel_stands_apart_once_the_panel_has_closed() {
    let ended = |why: Option<anyhow::Error>| ended(why, Arc::new(|| ()));
    let unconfirmed = || ended(Some(ProjectGraphError::MayNotHaveReached(None).into()));
    let mut replies = Replies::default();
    replies.ended_in_panel(id(1), question, ended(Some(ProjectGraphError::NotConnected.into())));
    assert_eq!(apart(&replies, &[]), [], "it was refused");

    for done_with in ["dismissed", "confirmed"] {
        replies.ended_in_panel(id(1), question, unconfirmed());
        assert_eq!(replies.apart(Some(&waiting_on(&[])), &[id(1)]), [], "shown apart while its box is");
        let [KeptApart::Sent(reply)] = apart(&replies, &[1])[..] else { panic!("gone with the panel") };
        assert_eq!(apart(&replies, &[]), [KeptApart::Sent(reply)]);
        let kept = replies.get(reply).unwrap();
        assert_eq!((&kept.named, kept.words.as_str()), (&question(), "The bottom one."));
        assert_eq!(replies.in_answer(id(1)), "", "the row's box has the panel's words");
        assert!(replies.unconfirmed_in(|at| at == id(1)) && !replies.unconfirmed_in(|at| at == id(2)));
        match done_with {
            "dismissed" => replies.dismiss(KeptApart::Sent(reply)),
            _ => assert!(!replies.ended_in_panel(id(1), question, ended(None))),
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
    replies.ended_in_panel(id(7), task, ended(7, ProjectGraphError::NotConnected));
    assert!(apart(&replies, &[]).is_empty() && !replies.unconfirmed_in(|at| at == id(7)), "it was refused");

    for to in [1, 7] {
        replies.ended_in_panel(id(7), task, ended(to, ProjectGraphError::MayNotHaveReached(None)));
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
