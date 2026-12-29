use super::*;
use crate::references::editable;
use ankurah::signals::Mut;
use futures::executor::block_on;
use fwd_core::references::Written;
use leptos::prelude::{ArcMemo, Get, RwSignal, Set};
use std::sync::atomic::{AtomicUsize, Ordering};

fn id(n: u8) -> EntityId {
    EntityId::from_bytes([n; 32])
}

/// The ids a settling asks about, and those it lets go.
fn settled(asked: &mut Asked) -> (Vec<EntityId>, Vec<EntityId>) {
    let SettledIds { ask, let_go, .. } = asked.settle();
    (ask, let_go)
}

/// The read of `id` ends as every read does but one that is made again: it wants no settling.
fn read_ended(lookups: &FormerIdLookups, id: EntityId, asking: u64, answer: FormerIdAnswer) {
    assert!(!lookups.read_ended(id, asking, answer), "no read is made again");
}

#[test]
fn two_readers_of_one_id_start_one_read_whose_answer_stays_while_either_names_the_id() {
    let mut asked = Asked::default();
    assert_eq!(asked.take(id(1), Standing::NotListed), Met::Named { settle: true }, "the first reader");
    assert_eq!(asked.take(id(1), Standing::NotListed), Met::Named { settle: false }, "the second");
    let SettledIds { asking, ask, let_go } = asked.settle();
    assert_eq!((ask, let_go), (vec![id(1)], vec![]), "one read");
    assert_eq!(asked.names_now(id(1)), NamesNow::Waiting, "asked, not answered");
    assert_eq!(asked.unanswered(id(1)), Some(followed::Answer::Waiting), "of which the page cannot tell yet");
    // While that read is under way a reader names another id: the settling it starts asks
    // about that one alone, and not again about the id the daemon has yet to answer for.
    assert_eq!(asked.take(id(2), Standing::NotListed), Met::Named { settle: true });
    assert_eq!(settled(&mut asked), (vec![id(2)], vec![]), "1 is asked about once");
    assert_eq!(asked.answered(id(1), asking, FormerIdAnswer::Renumbered(id(9))), Ended::Kept);
    assert_eq!(asked.names_now(id(1)), NamesNow::Record(id(9)), "what either reader is told");
    assert_eq!(asked.unanswered(id(1)), None, "the daemon has answered");
    // One of the two goes: the other still names the id, so its answer stays and nothing is
    // read again.
    assert!(!asked.give_back(id(1)));
    assert_eq!(settled(&mut asked), (vec![], vec![]));
    assert_eq!(asked.names_now(id(1)), NamesNow::Record(id(9)));
}

#[test]
fn a_reader_that_runs_again_while_its_read_is_under_way_starts_no_second_read() {
    let mut asked = Asked::default();
    asked.take(id(1), Standing::NotListed);
    let SettledIds { asking, ask, .. } = asked.settle();
    assert_eq!(ask, vec![id(1)]);
    // The reader runs again before the daemon has answered, as the router's effect does when
    // the daemon answers for another id of its route: it gives its id back and names it anew.
    assert!(asked.give_back(id(1)), "the ids must be settled");
    assert_eq!(asked.take(id(1), Standing::NotListed), Met::Named { settle: false }, "one is on its way");
    assert_eq!(settled(&mut asked), (vec![], vec![]), "neither let go nor asked about again");
    // The read under way answers for it.
    assert_eq!(asked.answered(id(1), asking, FormerIdAnswer::Renumbered(id(9))), Ended::Kept);
    assert_eq!(asked.names_now(id(1)), NamesNow::Record(id(9)));
}

#[test]
fn an_answer_is_let_go_with_its_last_reader_and_kept_for_a_reader_that_runs_again() {
    let mut asked = Asked::default();
    asked.take(id(1), Standing::NotListed);
    asked.take(id(2), Standing::NotListed);
    let SettledIds { asking, ask, .. } = asked.settle();
    assert_eq!(ask, vec![id(1), id(2)]);
    assert_eq!(asked.answered(id(1), asking, FormerIdAnswer::Renumbered(id(9))), Ended::Kept);
    assert_eq!(asked.answered(id(2), asking, FormerIdAnswer::NotFormer), Ended::Kept);
    // The reader of 1 runs again, as it does when its answer arrives: it gives its id back and
    // names it again before the ids are settled. The reader of 2 leaves the page.
    assert!(asked.give_back(id(1)), "the ids must be settled");
    assert_eq!(asked.take(id(1), Standing::NotListed), Met::Named { settle: false }, "one is on its way");
    assert!(!asked.give_back(id(2)));
    assert_eq!(settled(&mut asked), (vec![], vec![id(2)]), "1 is not read again, and 2 is let go");
    assert_eq!(asked.names_now(id(1)), NamesNow::Record(id(9)), "kept");
    assert_eq!(asked.answers.keys().copied().collect::<Vec<_>>(), vec![id(1)], "nothing is kept of 2");
    // A reader that names 2 later starts a read of its own.
    assert_eq!(asked.take(id(2), Standing::NotListed), Met::Named { settle: true });
    assert_eq!(settled(&mut asked), (vec![id(2)], vec![]));
}

/// When the read made before the id was let go ends, among what follows its letting go.
#[derive(Clone, Copy, Debug)]
enum Ends {
    WhileNoReaderNamesTheId,
    BeforeTheReadMadeSince,
    AfterTheReadMadeSince,
}

/// An id whose last reader goes while its read is under way is let go, and a reader that names
/// it again starts a read of its own. The read made before may end at any time, and with any
/// answer: the page keeps what the read made since answers, and nothing of the other.
#[test]
fn the_answer_to_a_read_made_before_its_id_was_let_go_is_dropped_whenever_it_arrives() {
    use Ends::*;
    let failed = || FormerIdAnswer::Failed("the daemon is away".into());
    let answers = [(failed(), FormerIdAnswer::Renumbered(id(9))), (FormerIdAnswer::Renumbered(id(9)), failed())];
    for (ends, (of_before, of_since)) in [WhileNoReaderNamesTheId, BeforeTheReadMadeSince, AfterTheReadMadeSince]
        .into_iter()
        .flat_map(|ends| answers.clone().map(|answers| (ends, answers)))
    {
        let case = format!("{ends:?}, the read made before answering {of_before:?}");
        let mut asked = Asked::default();
        asked.take(id(1), Standing::NotListed);
        let before = asked.settle().asking;
        asked.give_back(id(1));
        assert_eq!(settled(&mut asked), (vec![], vec![id(1)]), "{case}: let go while its read is under way");
        if matches!(ends, WhileNoReaderNamesTheId) {
            assert_eq!(asked.answered(id(1), before, of_before.clone()), Ended::Dropped, "{case}");
            assert!(asked.answers.is_empty(), "{case}: nothing is kept of an id no reader names");
        }
        asked.take(id(1), Standing::NotListed);
        let SettledIds { asking: since, ask, .. } = asked.settle();
        assert_eq!(ask, vec![id(1)], "{case}: named again, it is asked about anew");
        if matches!(ends, BeforeTheReadMadeSince) {
            assert_eq!(asked.answered(id(1), before, of_before.clone()), Ended::Dropped, "{case}");
            assert_eq!(
                asked.answers.get(&id(1)),
                Some(&FormerIdAnswer::Waiting(since)),
                "{case}: the page still waits"
            );
        }
        assert_eq!(asked.answered(id(1), since, of_since.clone()), Ended::Kept, "{case}: the read the page waits for");
        if matches!(ends, AfterTheReadMadeSince) {
            assert_eq!(
                asked.answered(id(1), before, of_before),
                Ended::Dropped,
                "{case}: no reader is run again for it"
            );
        }
        assert_eq!(asked.answers.get(&id(1)), Some(&of_since), "{case}");
    }
}

#[test]
fn an_id_named_and_let_go_before_the_ids_were_settled_is_let_go_and_never_asked_about() {
    let mut asked = Asked::default();
    assert_eq!(asked.take(id(1), Standing::NotListed), Met::Named { settle: true });
    // Its reader goes before the settling arrives, as that of a row drawn and taken away in
    // one turn does.
    assert!(!asked.give_back(id(1)), "a settling is on its way already");
    assert_eq!(settled(&mut asked), (vec![], vec![id(1)]), "no read, and its readers go");
    assert_eq!(settled(&mut asked), (vec![], vec![]), "once");
}

#[test]
fn a_failed_read_is_not_the_answer_that_no_project_keeps_such_a_former_id() {
    assert_eq!(told(id(1), Ok(Some(id(9)))), FormerIdAnswer::Renumbered(id(9)));
    assert_eq!(told(id(1), Ok(None)), FormerIdAnswer::NotFormer, "the daemon answered: no project keeps it");
    let away = || RetrievalError::Other("the daemon is away".into());
    let failed = told(id(1), Err(away().into()));
    assert_eq!(failed, FormerIdAnswer::Failed(away().to_string()), "the page cannot tell, and keeps why");
    // The read of 1 fails, and the daemon answers that no project keeps a former id 2. A reader that
    // is to say whether anything holds the id is told to wait while its read is under way; then, of
    // 1, that it could not be read and why, and of 2 nothing, which leaves it to the page's other
    // reads.
    let mut asked = Asked::default();
    asked.take(id(1), Standing::NotListed);
    asked.take(id(2), Standing::NotListed);
    let waiting = Some(followed::Answer::Waiting);
    assert_eq!((asked.unanswered(id(1)), asked.unanswered(id(2))), (waiting.clone(), waiting.clone()), "named");
    let asking = asked.settle().asking;
    assert_eq!((asked.unanswered(id(1)), asked.unanswered(id(2))), (waiting.clone(), waiting), "asked about");
    assert_eq!(asked.answered(id(1), asking, failed), Ended::Kept);
    assert_eq!(asked.answered(id(2), asking, FormerIdAnswer::NotFormer), Ended::Kept);
    assert_eq!((asked.names_now(id(1)), asked.names_now(id(2))), (NamesNow::Failed, NamesNow::Record(id(2))));
    assert_eq!(asked.unanswered(id(1)), Some(followed::Answer::Failed(away().to_string())));
    assert_eq!(asked.unanswered(id(2)), None);
    // Nothing is said here of an id no reader names: one the daemon was never asked about, and
    // one whose last reader went.
    assert_eq!(asked.unanswered(id(3)), None);
    asked.give_back(id(1));
    assert_eq!(asked.unanswered(id(1)), None);
}

/// A read that failed is made again once at each return of the connection, for an id a reader
/// still names, and at no settling between: a settling that made it again would do so for as
/// long as the daemon is away, each failure running the readers that put the next on its way.
#[test]
fn a_failed_read_is_made_again_once_when_the_connection_comes_back_and_at_no_settling() {
    let lookups = FormerIdLookups::default();
    let asked = || lock(&lookups.asked);
    let failed = || FormerIdAnswer::Failed("the daemon is away".into());
    let connection = Mut::new(true);
    let _watch = lookups.ask_again_on_return(&connection.read(), |_| ());
    for n in 1..=3 {
        asked().take(id(n), Standing::NotListed);
    }
    let (asking, _) = lookups.next_reads();
    connection.set(false);
    read_ended(&lookups, id(1), asking, failed());
    read_ended(&lookups, id(2), asking, failed());
    read_ended(&lookups, id(3), asking, FormerIdAnswer::NotFormer);
    // Its reader runs again, as it does when its answer arrives, and another id is named.
    asked().give_back(id(1));
    asked().take(id(1), Standing::NotListed);
    asked().take(id(4), Standing::NotListed);
    assert_eq!(settled(&mut asked()), (vec![id(4)], vec![]), "the failed reads are not made again");
    let told = ArcMemo::new({
        let lookups = lookups.clone();
        move |_| lookups.unanswered(id(1))
    });
    assert_eq!(told.get(), Some(followed::Answer::Failed("the daemon is away".into())));
    // The last reader of 2 goes, which puts a settling on its way, and the connection returns.
    asked().give_back(id(2));
    connection.set(true);
    assert_eq!(told.get(), Some(followed::Answer::Waiting), "its reader runs again, and waits again");
    let SettledIds { asking, ask, let_go } = asked().settle();
    assert_eq!((ask, let_go), (vec![id(1)], vec![id(2)]), "1 alone: 2 has no reader, 3 and 4 no failed read");
    // It fails again: no settling makes it again until the connection has come back once more.
    read_ended(&lookups, id(1), asking, failed());
    assert_eq!(settled(&mut asked()), (vec![], vec![]));
    connection.set(false);
    assert_eq!(settled(&mut asked()), (vec![], vec![]), "a connection that is lost asks nothing");
}

/// A return with nothing else changing, as of a page no one touches while the daemon restarts,
/// must itself put on its way the settling that makes the failed read again: without one its
/// readers, which the return has set waiting, would wait for good. Where a settling is on its
/// way already, that one makes the read.
#[test]
fn a_return_of_the_connection_wants_a_settling_for_a_failed_read_unless_one_is_on_its_way() {
    let lookups = FormerIdLookups::default();
    let fails = |n: u8| {
        lock(&lookups.asked).take(id(n), Standing::NotListed);
        let (asking, ask) = lookups.next_reads();
        assert_eq!(ask, vec![id(n)]);
        read_ended(&lookups, id(n), asking, FormerIdAnswer::Failed("the daemon is away".into()));
    };
    fails(1);
    assert!(lookups.came_back(), "nothing else puts one on its way");
    assert_eq!(lock(&lookups.asked).unanswered(id(1)), Some(followed::Answer::Waiting));
    assert!(!lookups.came_back(), "a second return before that settling arrives wants no other");
    let (asking, ask) = lookups.next_reads();
    assert_eq!(ask, vec![id(1)], "and it makes the read again");
    read_ended(&lookups, id(1), asking, FormerIdAnswer::Renumbered(id(9)));
    assert!(!lookups.came_back(), "the daemon has answered: nothing is left to ask again");
    // The read of 2 fails, and a reader names 3, which puts a settling on its way.
    fails(2);
    assert_eq!(lock(&lookups.asked).take(id(3), Standing::NotListed), Met::Named { settle: true });
    assert!(!lookups.came_back(), "the one on its way serves");
    assert_eq!(lookups.next_reads().1, vec![id(2), id(3)]);
}

/// A read may be under way still as the daemon goes and comes back, and fail only then. That return
/// found nothing that had failed, and the next may be long in coming, so the read is made again now,
/// once, and its readers run again only at the end that is kept: one begun since the return that fails
/// keeps its failure until the next.
#[test]
fn a_read_under_way_as_the_connection_comes_back_that_then_fails_is_made_again_once() {
    let lookups = FormerIdLookups::default();
    let failed = || FormerIdAnswer::Failed("the daemon went away".into());
    for n in 1..=3 {
        lock(&lookups.asked).take(id(n), Standing::NotListed);
    }
    let runs = Arc::new(AtomicUsize::new(0));
    let reader = ArcMemo::new({
        let (lookups, runs) = (lookups.clone(), runs.clone());
        move |_| {
            runs.fetch_add(1, Ordering::SeqCst);
            lookups.unanswered(id(1))
        }
    });
    let told = || (reader.get(), runs.load(Ordering::SeqCst));
    let (before, _) = lookups.next_reads();
    assert_eq!(told(), (Some(followed::Answer::Waiting), 1));
    assert!(!lookups.came_back(), "no read has failed yet");
    assert!(lookups.read_ended(id(1), before, failed()), "nothing else puts a settling on its way");
    assert_eq!(told(), (Some(followed::Answer::Waiting), 1), "its reader waits on, and does not run");
    assert!(!lookups.read_ended(id(2), before, failed()), "the settling on its way serves");
    assert!(!lookups.read_ended(id(3), before, FormerIdAnswer::NotFormer), "the daemon has answered");
    let (since, ask) = lookups.next_reads();
    assert_eq!(ask, vec![id(1), id(2)], "each is asked about once more");
    assert!(!lookups.read_ended(id(1), since, failed()), "a read begun since the return");
    assert_eq!(told(), (Some(followed::Answer::Failed("the daemon went away".into())), 2));
    assert_eq!(lookups.next_reads().1, vec![], "no settling makes it again");
    // The connection comes back while the second read of 2 is under way still.
    assert!(lookups.came_back(), "1 is asked about again");
    assert!(!lookups.read_ended(id(2), since, failed()), "the settling on its way serves");
    assert_eq!(lookups.next_reads().1, vec![id(1), id(2)]);
}

#[test]
fn a_return_of_the_connection_puts_the_settling_a_failed_read_wants_on_its_way() {
    let lookups = FormerIdLookups::default();
    let connection = Mut::new(true);
    let settlings = Arc::new(AtomicUsize::new(0));
    let _watch = lookups.ask_again_on_return(&connection.read(), {
        let settlings = settlings.clone();
        move |_| {
            settlings.fetch_add(1, Ordering::SeqCst);
        }
    });
    let settlings = || settlings.load(Ordering::SeqCst);
    connection.set(false);
    connection.set(true);
    assert_eq!(settlings(), 0, "no read has failed");
    lock(&lookups.asked).take(id(1), Standing::NotListed);
    let (asking, _) = lookups.next_reads();
    connection.set(false);
    read_ended(&lookups, id(1), asking, FormerIdAnswer::Failed("the daemon is away".into()));
    assert_eq!(settlings(), 0, "the daemon is away");
    connection.set(true);
    assert_eq!(settlings(), 1);
    assert_eq!(lookups.next_reads().1, vec![id(1)]);
}

/// As a read ends, what it answered is kept and every reader of its id runs again, and no
/// other; the answer to a read the page no longer waits for runs none.
#[test]
fn the_end_of_a_read_runs_again_each_reader_of_its_id_and_no_other() {
    let lookups = FormerIdLookups::default();
    for n in [1, 1, 2] {
        lock(&lookups.asked).take(id(n), Standing::NotListed);
    }
    // Two readers of 1 and one of 2, each with how many times it has run.
    let readers = [1, 1, 2].map(|n| {
        let (lookups, runs) = (lookups.clone(), Arc::new(AtomicUsize::new(0)));
        let counted = runs.clone();
        let told = ArcMemo::new(move |_| {
            counted.fetch_add(1, Ordering::SeqCst);
            lookups.unanswered(id(n))
        });
        (told, runs)
    });
    let told = || readers.each_ref().map(|(told, _)| told.get());
    let runs = || readers.each_ref().map(|(_, runs)| runs.load(Ordering::SeqCst));
    let waiting = || Some(followed::Answer::Waiting);
    let (asking, ask) = lookups.next_reads();
    assert_eq!(ask, vec![id(1), id(2)]);
    assert_eq!((told(), runs()), ([waiting(), waiting(), waiting()], [1, 1, 1]));
    // The end of a read made before the one the page waits for.
    read_ended(&lookups, id(1), asking - 1, FormerIdAnswer::NotFormer);
    assert_eq!((told(), runs()), ([waiting(), waiting(), waiting()], [1, 1, 1]), "dropped");
    read_ended(&lookups, id(1), asking, FormerIdAnswer::Renumbered(id(9)));
    assert_eq!((told(), runs()), ([None, None, waiting()], [2, 2, 1]), "both readers of 1, and not that of 2");
    assert_eq!(lock(&lookups.asked).names_now(id(1)), NamesNow::Record(id(9)), "kept");
}

/// A reader that asks which record an id names now names the id while it stands, and is told
/// the record once the daemon has answered. A settling is on its way whenever the ids change,
/// so that none is started, which only a browser can do.
#[test]
fn a_reader_of_the_record_an_id_names_now_hears_the_answer_and_gives_the_id_back_as_it_goes() {
    let lookups = FormerIdLookups::default();
    let on_its_way = |n: u8| {
        let put = lock(&lookups.asked).take(id(n), Standing::NotListed);
        assert_eq!(put, Met::Named { settle: true });
    };
    let names = |n: u8| lock(&lookups.asked).leases.names(id(n));
    on_its_way(5);
    let owner = Owner::new();
    let now = owner.with(|| {
        let lookups = lookups.clone();
        ArcMemo::new(move |_| lookups.current(id(1), Standing::NotListed))
    });
    assert_eq!(now.get(), id(1), "as it is until the daemon has answered");
    assert!(names(1));
    let (asking, ask) = lookups.next_reads();
    assert_eq!(ask, vec![id(1), id(5)]);
    on_its_way(6);
    read_ended(&lookups, id(1), asking, FormerIdAnswer::Renumbered(id(9)));
    assert_eq!(now.get(), id(9), "it runs again, and is told the record");
    assert!(names(1), "and names the id still, having given it back and named it anew");
    drop((now, owner));
    assert!(!names(1), "the reader is gone, and has given back what it named");
}

/// The text for a message's edit box is worked out once, in the click that opens the box, and names
/// nothing afterwards: the ids in it stay named by the row that shows the message, and by it alone.
/// The row's owner stands here while its text stops naming the id, as after an edit of the message.
#[test]
fn the_text_of_an_edit_box_names_a_former_ids_record_and_does_not_hold_the_id() {
    let lookups = FormerIdLookups::default();
    // A settling is on its way whenever the ids change, so that none is started, which only a
    // browser can do.
    let on_its_way = |n: u8| lock(&lookups.asked).take(id(n), Standing::NotListed);
    let names = |n: u8| lock(&lookups.asked).leases.names(id(n));
    on_its_way(5);
    let row = Owner::new();
    let shown = row.with(|| {
        let lookups = lookups.clone();
        ArcMemo::new(move |_| lookups.current(id(1), Standing::NotListed))
    });
    shown.get();
    let (asking, _) = lookups.next_reads();
    on_its_way(6);
    read_ended(&lookups, id(1), asking, FormerIdAnswer::Renumbered(id(9)));
    assert_eq!(shown.get(), id(9));
    let boxed = row.with(|| {
        let as_typed = |record| (record == id(9)).then(|| Written::Handle("lead-sam".into()));
        let current = |named| lookups.current(named, Standing::NotListed);
        editable(&format!("ask [[{}]]", id(1).to_base64()), current, as_typed)
    });
    assert_eq!(boxed, "ask @lead-sam");
    assert!(names(1), "the row shows it still");
    drop(shown);
    assert!(!names(1), "the row's text was the one reader of the id");
    assert_eq!(lookups.next_reads().1, vec![id(6)]);
    assert!(!lock(&lookups.asked).answers.contains_key(&id(1)), "nothing is kept of it");
}

/// A reader that does something once from the record an id names is told when the page cannot tell
/// it, where [`FormerIdLookups::current`] gives the id as it is: before the standing queries have
/// answered, while the read of the id is under way, and where it failed.
#[test]
fn a_reader_is_told_that_the_page_cannot_tell_which_record_an_id_names_until_it_can() {
    let lookups = FormerIdLookups::default();
    // A settling is on its way whenever the ids change, so that none is started, which only a
    // browser can do.
    let on_its_way = |n: u8| lock(&lookups.asked).take(id(n), Standing::NotListed);
    on_its_way(5);
    let standing = RwSignal::new(Standing::Loading);
    let owner = Owner::new();
    let told = owner.with(|| {
        let (now, current) = (lookups.clone(), lookups.clone());
        let now = ArcMemo::new(move |_| now.names_now(id(1), standing.get()));
        let current = ArcMemo::new(move |_| current.current(id(1), standing.get()));
        move || (now.get(), current.get())
    });
    assert_eq!(told(), (NamesNow::Waiting, id(1)), "a record of the project may be on its way");
    standing.set(Standing::Listed);
    assert_eq!(told(), (NamesNow::Record(id(1)), id(1)), "the page lists a record by it");
    standing.set(Standing::NotListed);
    assert_eq!(told(), (NamesNow::Waiting, id(1)), "the daemon is to be asked");
    let (asking, _) = lookups.next_reads();
    on_its_way(6);
    read_ended(&lookups, id(1), asking, FormerIdAnswer::Failed("the daemon is away".into()));
    assert_eq!(told(), (NamesNow::Failed, id(1)));
    assert!(!lookups.came_back(), "the settling on its way serves");
    assert_eq!(told(), (NamesNow::Waiting, id(1)), "asked again");
    let (asking, ask) = lookups.next_reads();
    assert_eq!(ask, vec![id(1), id(6)]);
    on_its_way(7);
    read_ended(&lookups, id(1), asking, FormerIdAnswer::Renumbered(id(9)));
    assert_eq!(told(), (NamesNow::Record(id(9)), id(9)));
}

/// A lookup made where no reader runs, as in a listener on the window, has nothing to give the id
/// back when it is done, so it names none and starts no read. Of an id the page does not list it is
/// told what a reader was answered, and else that the page cannot tell, and not that the id is its
/// record's own. A settling is on its way, which would ask about the id, were it named.
#[test]
fn a_lookup_made_outside_a_reader_names_no_id_and_cannot_tell_of_one_no_reader_has_an_answer_for() {
    let lookups = FormerIdLookups::default();
    lock(&lookups.asked).take(id(5), Standing::NotListed);
    assert_eq!(lookups.names_now(id(1), Standing::Loading), NamesNow::Waiting);
    assert_eq!(lookups.names_now(id(1), Standing::NotListed), NamesNow::Waiting, "nothing was asked");
    assert_eq!(lookups.names_now(id(1), Standing::Listed), NamesNow::Record(id(1)));
    assert_eq!(lookups.current(id(1), Standing::NotListed), id(1), "as it is");
    assert!(!lock(&lookups.asked).leases.names(id(1)), "nothing would give it back");
    assert_eq!(lookups.next_reads().1, vec![id(5)]);
}

/// The Inbox reads a selected card aloud from the window's key listener, where no reader runs: the
/// card's own line, drawn beside it, has asked about the ids its sentence names.
#[test]
fn a_lookup_made_outside_a_reader_is_told_what_a_reader_of_the_id_was_answered() {
    let lookups = FormerIdLookups::default();
    lock(&lookups.asked).take(id(1), Standing::NotListed);
    let (asking, _) = lookups.next_reads();
    assert_eq!(lookups.names_now(id(1), Standing::NotListed), NamesNow::Waiting, "asked, not answered");
    read_ended(&lookups, id(1), asking, FormerIdAnswer::Renumbered(id(9)));
    assert_eq!(lookups.names_now(id(1), Standing::NotListed), NamesNow::Record(id(9)));
    assert_eq!(lookups.current(id(1), Standing::NotListed), id(9));
    assert_eq!(lookups.names_now(id(1), Standing::Loading), NamesNow::Waiting, "its record may be on its way");
    // The one reader goes, and with it what was answered: the lookups held nothing of the id.
    assert!(lock(&lookups.asked).give_back(id(1)), "no one else names it");
    assert_eq!(lookups.next_reads().1, vec![]);
    assert_eq!(lookups.names_now(id(1), Standing::NotListed), NamesNow::Waiting, "let go");
}

#[test]
fn an_id_the_page_lists_or_cannot_yet_tell_of_starts_no_read() {
    let mut asked = Asked::default();
    assert_eq!(asked.take(id(1), Standing::Listed), Met::AsItIs, "the page lists a record by it");
    assert_eq!(asked.take(id(2), Standing::Loading), Met::AsItIs, "a record of the project may be on its way");
    assert!(asked.leases.ids().is_empty(), "no reader names either");
    assert_eq!(settled(&mut asked), (vec![], vec![]), "and nothing is asked of the daemon");
    // Once the standing queries have answered and none lists it, it is asked about.
    assert_eq!(asked.take(id(2), Standing::NotListed), Met::Named { settle: true });
    assert_eq!(settled(&mut asked), (vec![id(2)], vec![]));
}

/// The page keeps a trigger for the readers of each id it asks about, which goes with the last
/// of them, so that what it keeps does not grow with its life.
#[test]
fn nothing_is_kept_of_the_readers_of_an_id_once_the_last_of_them_let_it_go() {
    let lookups = FormerIdLookups::default();
    let asked = || lock(&lookups.asked);
    let kept = || -> BTreeSet<EntityId> { lock(&lookups.readers.0).keys().copied().collect() };
    // Two readers name 1, and one names 2.
    for n in [1, 1, 2] {
        asked().take(id(n), Standing::NotListed);
    }
    let told = [1, 2].map(|n| {
        let lookups = lookups.clone();
        ArcMemo::new(move |_| lookups.unanswered(id(n)))
    });
    let told = || told.each_ref().map(|told| told.get());
    let waiting = Some(followed::Answer::Waiting);
    assert_eq!(told(), [waiting.clone(), waiting.clone()]);
    assert_eq!(lookups.next_reads().1, vec![id(1), id(2)], "to ask the daemon about, once each");
    assert_eq!(kept(), [id(1), id(2)].into(), "whose readers run again when it answers");
    asked().give_back(id(1));
    asked().give_back(id(2));
    assert_eq!(lookups.next_reads().1, vec![]);
    assert_eq!(kept(), [id(1)].into(), "a reader names 1 still, and none names 2");
    assert_eq!(told(), [waiting, None], "what read 2 ran again as it went");
}

#[test]
fn a_record_a_standing_query_lists_is_listed_and_no_other_is_judged_before_the_daemon_has_answered() {
    assert_eq!(Standing::of(true, || panic!("not asked")), Standing::Listed, "before and after alike");
    assert_eq!(Standing::of(false, || false), Standing::Loading, "its record may be on its way");
    assert_eq!(Standing::of(false, || true), Standing::NotListed);
}

/// The names a read is made for, in turn, of those `typed`.
fn read_for<'a>(typed: &[&'a str]) -> Vec<&'a str> {
    let mut read = Vec::new();
    let found = block_on(read_each(typed, |start| {
        read.push(start);
        async move { Ok(vec![start]) }
    }));
    assert_eq!(found.ok().as_ref(), Some(&read), "and each read's answer is given");
    read
}

#[test]
fn a_name_too_short_to_start_an_id_starts_no_read() {
    let whole = id(1).to_base64();
    assert!(read_for(&["", "abcde", "D12", "six or more, but no id's characters"]).is_empty());
    assert_eq!(read_for(&["abcde", &whole[..6], "D12", &whole]), [&whole[..6], &whole]);
}

#[test]
fn a_name_typed_more_than_once_starts_one_read() {
    let whole = id(1).to_base64();
    // As one id typed into two pickers of a form, and its start into a third.
    assert_eq!(read_for(&[&whole, &whole[..6], &whole]), [&whole[..6], &whole]);
}

/// Two names are typed that may each start several former ids: every row either read finds is there to
/// tell by. Where the daemon refuses one of the reads, what the other found is not all there is, and a
/// name told by it alone could be taken for a record it does not name, so the whole is refused.
#[test]
fn every_row_of_every_read_is_given_and_one_refused_read_among_them_refuses_the_whole() {
    let [first, second] = [id(1), id(2)].map(|id| id.to_base64()[..6].to_string());
    let typed = [first.as_str(), second.as_str()];
    let read = |refused: Option<&str>| {
        block_on(read_each(&typed, |start| async move {
            if Some(start) == refused {
                return Err(RetrievalError::Other(format!("no read by {start}")));
            }
            Ok(vec![(start, "one row"), (start, "another")])
        }))
    };
    let rows = typed.map(|start| [(start, "one row"), (start, "another")]).concat();
    assert_eq!(read(None).ok(), Some(rows));
    for refused in typed {
        let why = read(Some(refused)).expect_err("one of the two was refused").to_string();
        assert!(why.contains(&format!("no read by {refused}")), "{why}");
    }
}
