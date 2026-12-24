//! The ids the page meets that it lists no record by. Each may be an id a record had before the
//! project's records were renumbered (`fwd_core::former_ids`): a route's, from a bookmark or a
//! note; a reference's, in a text written before then; a name's, typed into a picker. A project
//! keeps a former id for every id each of its records has had, which can come to more than one
//! read selects, so the page holds no collection of them and keeps no query on them: it asks the
//! daemon about an id when it meets one, by a read of the project's own former ids that start
//! with it (`fwd_core::project_graph::ProjectGraph::own_former_ids_starting`), one range of their
//! text, which selects only what starts so.
//!
//! Which ids are asked about, what was answered and when an answer is let go is decided here:
//!
//! - A reader meets an id in a closure ([`FormerIdLookups::current`]). The id is asked about once
//!   the daemon has answered the page's standing queries and none of them lists a record by it
//!   ([`Standing`]), as a lookup names a record the page does not list only then
//!   (`store::look_up`); an id the page lists is taken as it is, with no read.
//! - An id is asked about once, however many readers name it, and what the daemon answered is
//!   kept for as long as a reader names the id and no longer ([`Asked`]), as the page keeps a
//!   record it names and does not list (`followed.rs`), so that nothing here grows with the
//!   page's life. The page reads it once and does not listen. A project gains former ids in two
//!   ways: a move that renumbers records writes them, and a task that moves here from another
//!   project brings its own and those of its messages and relations (`fwd_core::task_move`). So a
//!   reference already on screen that names one of those by a former id goes on saying that
//!   nothing here has it until its readers let it go, and may need the page loaded again.
//! - A read that failed is told apart from the answer that the project keeps no such former id
//!   ([`FormerIdAnswer`]), and neither it nor a read still under way is taken for an id that
//!   nothing holds: what says so of an id asks here first ([`FormerIdLookups::unanswered`]). It is
//!   made again once each time the connection to the daemon comes back
//!   ([`FormerIdLookups::ask_again_on_return`]): the return puts its id among those the next
//!   settling asks about. No settling does so by itself: while the connection is down a read fails
//!   at once and runs its readers again, and what they then name would have it made again without
//!   end.
//! - A name typed into a picker is read where the page can wait, in the task its event's callback
//!   starts ([`own_former_ids_starting`]), and only when it may be an id: a whole id, or its first
//!   six characters or more ([`may_be_ids`]). A name of fewer characters is no start of an id by
//!   the rule every typed id is read by (`fwd_core::ops::MIN_PREFIX`); and the shorter a start is,
//!   the more former ids a read of it selects, down to no start at all, which selects every one.
//!
//! Two things lie outside it. Whose page a route names is asked of the daemon by `whose.rs`,
//! through the rule every name typed for a principal is read by
//! (`fwd_core::naming::principal_named`), which reads the former ids that start with the name; the
//! answer is kept there, for the name the route gives. And which typed names need no read, since
//! what the page holds answers them already, is each box's to say, where it reads what it offers:
//! the new-task form's pickers and a task's scope box say it themselves, and the assignee's box
//! through the store (`store::former_ids_for_principal_named`).

use super::{lock, Arrivals};
use crate::followed::{self, Leases};
use crate::session::graph;
use ankurah::error::RetrievalError;
use ankurah::signals::{Subscribe, SubscriptionGuard};
use ankurah::EntityId;
use futures::future::try_join_all;
use fwd_core::former_ids::FormerIds;
use fwd_core::model::FormerIdView;
use fwd_core::ops;
use leptos::prelude::{on_cleanup, Owner};
use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::sync::{Arc, Mutex};
use wasm_bindgen_futures::spawn_local;

/// What the page's standing queries say of an id a reader meets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Standing {
    /// The daemon has not answered them yet, so a record of the project may still be on its way.
    Loading,
    /// One of them lists a record by the id.
    Listed,
    /// The daemon has answered them, and none lists a record by the id.
    NotListed,
}

impl Standing {
    /// `lists_it` says whether one of them lists a record by the id, and `answered` whether the
    /// daemon has answered them, asked only where none does: a record a query lists is the page's
    /// whatever is still to come.
    pub(super) fn of(lists_it: bool, answered: impl FnOnce() -> bool) -> Standing {
        if lists_it {
            Standing::Listed
        } else if answered() {
            Standing::NotListed
        } else {
            Standing::Loading
        }
    }
}

/// What the page can say of an id it asked the daemon about.
#[derive(Clone, Debug, PartialEq, Eq)]
enum FormerIdAnswer {
    /// The daemon has not answered yet the read that the settling of this number made
    /// ([`Settled::asking`]).
    Waiting(u64),
    /// The id is one this record had before it was renumbered.
    Renumbered(EntityId),
    /// The daemon answered, and the project keeps no such former id.
    NotFormer,
    /// The read failed, for this reason, so the page cannot tell.
    Failed(String),
}

/// What becomes of an id a reader meets ([`Asked::take`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Met {
    /// The page takes it as it is, and the reader names nothing.
    AsItIs,
    /// The reader names it until it gives it back ([`Asked::give_back`]). `settle` says that the
    /// ids must be settled ([`Asked::settle`]), now that a reader names one no reader named, and
    /// that no settling is on its way already.
    Named { settle: bool },
}

/// What settling the ids found ([`Asked::settle`]).
#[derive(Debug, Default, PartialEq, Eq)]
struct Settled {
    /// Which settling this is, counted from the first: what the reads it starts are known by when
    /// they end ([`Asked::answered`]).
    asking: u64,
    /// The ids to ask the daemon about now.
    ask: Vec<EntityId>,
    /// The ids let go: nothing is kept of them here, and nothing is to be kept of their readers.
    let_go: Vec<EntityId>,
}

/// Which ids the page has asked the daemon about and what it answered of each, apart from the
/// reads themselves, so that what the page says of an id is worked out as data.
#[derive(Debug, Default)]
struct Asked {
    leases: Leases,
    /// What the daemon answered of each id it was asked about, [`FormerIdAnswer::Waiting`] until
    /// it has: the ids some reader named when the ids were last settled, less those that a return
    /// of the connection has since put among the ids to ask about again ([`Asked::ask_again`]).
    answers: BTreeMap<EntityId, FormerIdAnswer>,
    /// The ids for the next settling to ask about: those whose first reader came since the ids
    /// were last settled, and those whose read failed, once the connection has come back since
    /// ([`Asked::ask_again`]).
    to_ask: BTreeSet<EntityId>,
    /// The ids whose last reader went since the ids were last settled.
    gone: BTreeSet<EntityId>,
    /// Whether a settling of the ids is on its way.
    pending: bool,
    /// How many times the ids were settled.
    settlings: u64,
}

impl Asked {
    /// A reader meets `id`, of which the page's standing queries say `standing`. The page asks
    /// about an id only once the daemon has answered them and none lists a record by it; any other
    /// is taken as it is.
    fn take(&mut self, id: EntityId, standing: Standing) -> Met {
        if standing != Standing::NotListed {
            return Met::AsItIs;
        }
        let named = self.leases.take(id);
        if named {
            self.to_ask.insert(id);
        }
        Met::Named { settle: self.wants_settling(named) }
    }

    /// A reader of `id` is gone: true when the ids must be settled, now that no reader names it,
    /// and no settling is on its way already.
    fn give_back(&mut self, id: EntityId) -> bool {
        let gone = self.leases.give_back(id);
        if gone {
            self.gone.insert(id);
        }
        self.wants_settling(gone)
    }

    /// Whether a settling must be put on its way, now that the ids readers name `changed`: one
    /// already on its way takes the ids as they are when it arrives, so they are settled once.
    fn wants_settling(&mut self, changed: bool) -> bool {
        let wanted = changed && !self.pending;
        self.pending |= wanted;
        wanted
    }

    /// The settling on its way arrives. It goes by the ids whose readers came or went since the
    /// last one and those a return of the connection put up to be asked about again
    /// ([`Asked::ask_again`]), and not by every id readers name. Each id whose last reader went and
    /// that no reader names now is let go, with what was answered of it, whether or not the daemon
    /// was asked about it yet; and each id newly named, or put up again, that a reader still names
    /// and that has neither an answer nor a read under way is to be asked about now, once. A reader
    /// that ran again meanwhile, giving its id back and naming it anew, finds its answer kept, or
    /// its read still under way, and starts no second read.
    fn settle(&mut self) -> Settled {
        self.pending = false;
        self.settlings += 1;
        let asking = self.settlings;
        let (to_ask, gone) = (std::mem::take(&mut self.to_ask), std::mem::take(&mut self.gone));
        let let_go: Vec<EntityId> = gone.into_iter().filter(|id| !self.leases.names(*id)).collect();
        for id in &let_go {
            self.answers.remove(id);
        }
        let ask: Vec<EntityId> =
            to_ask.into_iter().filter(|id| self.leases.names(*id) && !self.answers.contains_key(id)).collect();
        for id in &ask {
            self.answers.insert(*id, FormerIdAnswer::Waiting(asking));
        }
        Settled { asking, ask, let_go }
    }

    /// The read that the settling `asking` made for `id` ended, with `answer`: true when that is
    /// the read the page waits for, whose answer it now keeps. Any other answer is dropped: that
    /// of a read whose id was let go meanwhile, and, where a reader named the id again and a later
    /// settling asked about it anew, that of the read made before, which would else stand in
    /// place of what the later read answers, or be told to readers it was not made for.
    fn answered(&mut self, id: EntityId, asking: u64, answer: FormerIdAnswer) -> bool {
        match self.answers.get_mut(&id) {
            Some(kept) if *kept == FormerIdAnswer::Waiting(asking) => {
                *kept = answer;
                true
            }
            _ => false,
        }
    }

    /// The connection to the daemon came back: each id whose read failed is taken as one newly
    /// named, which the next settling asks about, once, and whose answer the page waits for
    /// meanwhile. Gives those ids, and whether a settling must be put on its way for them.
    fn ask_again(&mut self) -> (Vec<EntityId>, bool) {
        let failed = self.answers.iter().filter(|(_, answer)| matches!(answer, FormerIdAnswer::Failed(_)));
        let failed: Vec<EntityId> = failed.map(|(id, _)| *id).collect();
        for id in &failed {
            self.answers.remove(id);
        }
        self.to_ask.extend(&failed);
        let settle = self.wants_settling(!failed.is_empty());
        (failed, settle)
    }

    /// The record `id` names now, as far as the page can tell: the record it was renumbered to,
    /// once the daemon has answered that it is an id that record had before, and `id` itself
    /// otherwise: until the daemon has answered, when the project keeps no such former id, and
    /// when its read failed.
    fn current(&self, id: EntityId) -> EntityId {
        match self.answers.get(&id) {
            Some(FormerIdAnswer::Renumbered(record)) => *record,
            Some(FormerIdAnswer::Waiting(_) | FormerIdAnswer::NotFormer | FormerIdAnswer::Failed(_)) | None => id,
        }
    }

    /// What the page says of `id`, which it holds no record by, for as long as it cannot tell
    /// whether the id is one a record had before, in the words it has for a record it names and
    /// does not hold ([`followed::Answer`]): that it waits, while a reader names the id and the
    /// daemon has not answered for it, and that the read failed, with why. None once the daemon
    /// has answered, whichever way, and for an id no reader names, about which the daemon is not
    /// asked: whether anything holds the id is then for the page's other reads to say.
    fn unanswered(&self, id: EntityId) -> Option<followed::Answer> {
        if !self.leases.names(id) {
            return None;
        }
        match self.answers.get(&id) {
            None | Some(FormerIdAnswer::Waiting(_)) => Some(followed::Answer::Waiting),
            Some(FormerIdAnswer::Failed(reason)) => Some(followed::Answer::Failed(reason.clone())),
            Some(FormerIdAnswer::Renumbered(_) | FormerIdAnswer::NotFormer) => None,
        }
    }
}

/// The ids the page's readers name that it lists no record by: what the daemon was asked and has
/// answered of each ([`Asked`]), and the readers to run again when it answers.
#[derive(Clone, Default)]
pub(super) struct FormerIdLookups {
    asked: Arc<Mutex<Asked>>,
    /// The readers of each id asked about, run again when the daemon answers for it.
    readers: Arrivals,
}

impl FormerIdLookups {
    /// The record `id` names now, as far as the page can tell: `id` itself when the page lists a
    /// record by it (`standing`), and else what the daemon was asked and has answered of it says
    /// ([`Asked::current`]). The reader running now names `id` until it runs again or leaves the
    /// page, and runs again when the daemon answers for it.
    pub(super) fn current(&self, id: EntityId, standing: Standing) -> EntityId {
        // A lookup made outside any reader, as in an event handler, names nothing, since nothing
        // would give the id back.
        if Owner::current().is_none() {
            return id;
        }
        let Met::Named { settle } = lock(&self.asked).take(id, standing) else { return id };
        let this = self.clone();
        on_cleanup(move || {
            if lock(&this.asked).give_back(id) {
                this.settle();
            }
        });
        if settle {
            self.settle();
        }
        self.readers.track(id);
        lock(&self.asked).current(id)
    }

    /// What the page says of `id`, which it holds no record by, while it cannot tell whether the
    /// id is one a record had before ([`Asked::unanswered`]): what a reader says in place of
    /// "nothing holds it", which the node's holding no record by the id does not establish.
    /// Read inside a closure, which then runs again when the daemon answers for the id, or when
    /// its last reader lets it go.
    pub(super) fn unanswered(&self, id: EntityId) -> Option<followed::Answer> {
        let unanswered = lock(&self.asked).unanswered(id)?;
        self.readers.track(id);
        Some(unanswered)
    }

    /// Asks again about the ids whose read failed each time the connection to the daemon comes back
    /// ([`FormerIdLookups::came_back`]), for as long as the guard is kept. `connected` says whether
    /// the connection is up (`store::connected`).
    pub(super) fn ask_again_on_return(&self, connected: &impl Subscribe<bool>) -> SubscriptionGuard {
        let this = self.clone();
        connected.subscribe(move |up: bool| {
            if up && this.came_back() {
                this.settle();
            }
        })
    }

    /// The connection to the daemon came back: the ids whose read failed are to be asked about
    /// again ([`Asked::ask_again`]), and their readers run again, which then wait for the answer.
    /// True when a settling must be put on its way for them.
    #[must_use = "the readers wait for good where no settling makes the reads again"]
    fn came_back(&self) -> bool {
        let (asked_again, settle) = lock(&self.asked).ask_again();
        for id in asked_again {
            self.readers.fire(id);
        }
        settle
    }

    /// Settles the ids once the readers running now have named what they name, and makes the reads
    /// that are due ([`FormerIdLookups::next_reads`]), each id in a read of its own. No read waits
    /// for another: one that is slow, or that the daemon never answers, holds back its own id and
    /// no other.
    fn settle(&self) {
        let this = self.clone();
        spawn_local(async move {
            let (asking, ask) = this.next_reads();
            for id in ask {
                let this = this.clone();
                spawn_local(async move { this.read_ended(id, asking, answer(id).await) });
            }
        });
    }

    /// The reads the settling on its way is to make ([`Asked::settle`]): the ids to ask the daemon
    /// about now, with the number their reads are known by. Of the readers of an id let go nothing
    /// is kept from here on.
    fn next_reads(&self) -> (u64, Vec<EntityId>) {
        let Settled { asking, ask, let_go } = lock(&self.asked).settle();
        for id in let_go {
            self.readers.forget(id);
        }
        (asking, ask)
    }

    /// The read of `id` that the settling `asking` made ended, with `answer`: where the page still
    /// waits for that read ([`Asked::answered`]), its answer is kept and the readers of the id run
    /// again.
    fn read_ended(&self, id: EntityId, asking: u64, answer: FormerIdAnswer) {
        let kept = lock(&self.asked).answered(id, asking, answer);
        if kept {
            self.readers.fire(id);
        }
    }
}

/// What the daemon answers of `id`.
async fn answer(id: EntityId) -> FormerIdAnswer {
    let whole = id.to_base64();
    told(&whole, read(&whole).await.map(|found| FormerIds::from_views(&found)))
}

/// What a read of the project's former ids that start with the id `whole` says of it: the record
/// that the former id of that text names now; that the project keeps no such former id; or, of a
/// read that failed, that the page cannot tell, and why, which is neither.
fn told(whole: &str, read: Result<FormerIds, RetrievalError>) -> FormerIdAnswer {
    match read {
        Ok(former) => former.named(whole).map_or(FormerIdAnswer::NotFormer, FormerIdAnswer::Renumbered),
        Err(e) => {
            tracing::warn!("the read of the former ids that start with {whole} failed: {e}");
            FormerIdAnswer::Failed(e.to_string())
        }
    }
}

/// The project's own former ids that start with `start`, which may be an id: one read of a range.
async fn read(start: &str) -> Result<Vec<FormerIdView>, RetrievalError> {
    graph().own_former_ids_starting(start).await
}

/// The names among `typed` that the daemon is asked about, each once however many times it was
/// typed: only what may be an id, a whole id or its first six characters or more in an id's
/// alphabet (`fwd_core::ops::may_start_an_id`). A name of fewer characters is no start of an id
/// by that rule (`fwd_core::ops::MIN_PREFIX`): the shorter a start is, the more former ids a read
/// of it selects, and no start at all selects every one.
fn may_be_ids<'a>(typed: &[&'a str]) -> BTreeSet<&'a str> {
    typed.iter().copied().filter(|name| ops::may_start_an_id(name)).collect()
}

/// The project's own former ids that the names `typed` may be, each with the record it names now:
/// what [`read_each`] answers for them. For the task an event's callback starts, where the page
/// can wait for the daemon; nothing of the answer is kept here once the task has it.
pub async fn own_former_ids_starting(typed: &[&str]) -> Result<FormerIds, RetrievalError> {
    Ok(FormerIds::from_views(&read_each(typed, read).await?.concat()))
}

/// What `read` answers for each of the names `typed` that may be an id, one read for each, once
/// ([`may_be_ids`]), the reads side by side.
async fn read_each<'a, Read, Found>(
    typed: &[&'a str],
    read: impl FnMut(&'a str) -> Read,
) -> Result<Vec<Found>, RetrievalError>
where
    Read: Future<Output = Result<Found, RetrievalError>>,
{
    try_join_all(may_be_ids(typed).into_iter().map(read)).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use ankurah::signals::Mut;
    use futures::executor::block_on;
    use leptos::prelude::{ArcMemo, Get};
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn id(n: u8) -> EntityId {
        EntityId::from_bytes([n; 32])
    }

    /// The ids a settling asks about, and those it lets go.
    fn settled(asked: &mut Asked) -> (Vec<EntityId>, Vec<EntityId>) {
        let Settled { ask, let_go, .. } = asked.settle();
        (ask, let_go)
    }

    #[test]
    fn two_readers_of_one_id_start_one_read_whose_answer_stays_while_either_names_the_id() {
        let mut asked = Asked::default();
        assert_eq!(asked.take(id(1), Standing::NotListed), Met::Named { settle: true }, "the first reader");
        assert_eq!(asked.take(id(1), Standing::NotListed), Met::Named { settle: false }, "the second");
        let Settled { asking, ask, let_go } = asked.settle();
        assert_eq!((ask, let_go), (vec![id(1)], vec![]), "one read");
        assert_eq!(asked.current(id(1)), id(1), "asked, not answered: the id as it is");
        assert_eq!(asked.unanswered(id(1)), Some(followed::Answer::Waiting), "of which the page cannot tell yet");
        // While that read is under way a reader names another id: the settling it starts asks
        // about that one alone, and not again about the id the daemon has yet to answer for.
        assert_eq!(asked.take(id(2), Standing::NotListed), Met::Named { settle: true });
        assert_eq!(settled(&mut asked), (vec![id(2)], vec![]), "1 is asked about once");
        assert!(asked.answered(id(1), asking, FormerIdAnswer::Renumbered(id(9))));
        assert_eq!(asked.current(id(1)), id(9), "what either reader is told");
        assert_eq!(asked.unanswered(id(1)), None, "the daemon has answered");
        // One of the two goes: the other still names the id, so its answer stays and nothing is
        // read again.
        assert!(!asked.give_back(id(1)));
        assert_eq!(settled(&mut asked), (vec![], vec![]));
        assert_eq!(asked.current(id(1)), id(9));
    }

    #[test]
    fn a_reader_that_runs_again_while_its_read_is_under_way_starts_no_second_read() {
        let mut asked = Asked::default();
        asked.take(id(1), Standing::NotListed);
        let Settled { asking, ask, .. } = asked.settle();
        assert_eq!(ask, vec![id(1)]);
        // The reader runs again before the daemon has answered, as the router's effect does when
        // the daemon answers for another id of its route: it gives its id back and names it anew.
        assert!(asked.give_back(id(1)), "the ids must be settled");
        assert_eq!(asked.take(id(1), Standing::NotListed), Met::Named { settle: false }, "one is on its way");
        assert_eq!(settled(&mut asked), (vec![], vec![]), "neither let go nor asked about again");
        // The read under way answers for it.
        assert!(asked.answered(id(1), asking, FormerIdAnswer::Renumbered(id(9))));
        assert_eq!(asked.current(id(1)), id(9));
    }

    #[test]
    fn an_answer_is_let_go_with_its_last_reader_and_kept_for_a_reader_that_runs_again() {
        let mut asked = Asked::default();
        asked.take(id(1), Standing::NotListed);
        asked.take(id(2), Standing::NotListed);
        let Settled { asking, ask, .. } = asked.settle();
        assert_eq!(ask, vec![id(1), id(2)]);
        assert!(asked.answered(id(1), asking, FormerIdAnswer::Renumbered(id(9))));
        assert!(asked.answered(id(2), asking, FormerIdAnswer::NotFormer));
        // The reader of 1 runs again, as it does when its answer arrives: it gives its id back and
        // names it again before the ids are settled. The reader of 2 leaves the page.
        assert!(asked.give_back(id(1)), "the ids must be settled");
        assert_eq!(asked.take(id(1), Standing::NotListed), Met::Named { settle: false }, "one is on its way");
        assert!(!asked.give_back(id(2)));
        assert_eq!(settled(&mut asked), (vec![], vec![id(2)]), "1 is not read again, and 2 is let go");
        assert_eq!(asked.current(id(1)), id(9), "kept");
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
                assert!(!asked.answered(id(1), before, of_before.clone()), "{case}");
                assert!(asked.answers.is_empty(), "{case}: nothing is kept of an id no reader names");
            }
            asked.take(id(1), Standing::NotListed);
            let Settled { asking: since, ask, .. } = asked.settle();
            assert_eq!(ask, vec![id(1)], "{case}: named again, it is asked about anew");
            if matches!(ends, BeforeTheReadMadeSince) {
                assert!(!asked.answered(id(1), before, of_before.clone()), "{case}");
                assert_eq!(
                    asked.answers.get(&id(1)),
                    Some(&FormerIdAnswer::Waiting(since)),
                    "{case}: the page still waits"
                );
            }
            assert!(asked.answered(id(1), since, of_since.clone()), "{case}: the read the page waits for");
            if matches!(ends, AfterTheReadMadeSince) {
                assert!(!asked.answered(id(1), before, of_before), "{case}: no reader is run again for it");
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
    fn a_failed_read_is_not_the_answer_that_the_project_keeps_no_such_former_id() {
        let whole = id(1).to_base64();
        let kept: FormerIds = [(whole.clone(), id(9))].into_iter().collect();
        assert_eq!(told(&whole, Ok(kept)), FormerIdAnswer::Renumbered(id(9)));
        assert_eq!(
            told(&whole, Ok(FormerIds::default())),
            FormerIdAnswer::NotFormer,
            "the read answered: none starts so"
        );
        let away = || RetrievalError::Other("the daemon is away".into());
        let failed = told(&whole, Err(away()));
        assert_eq!(failed, FormerIdAnswer::Failed(away().to_string()), "the page cannot tell, and keeps why");
        // The read of 1 fails, and the daemon answers that the project keeps no former id 2. A
        // reader that asks which record either names is told the id as it is. A reader that is to
        // say whether anything holds the id is told to wait while its read is under way; then, of
        // 1, that it could not be read and why, and of 2 nothing, which leaves it to the page's
        // other reads.
        let mut asked = Asked::default();
        asked.take(id(1), Standing::NotListed);
        asked.take(id(2), Standing::NotListed);
        let waiting = Some(followed::Answer::Waiting);
        assert_eq!((asked.unanswered(id(1)), asked.unanswered(id(2))), (waiting.clone(), waiting.clone()), "named");
        let asking = asked.settle().asking;
        assert_eq!((asked.unanswered(id(1)), asked.unanswered(id(2))), (waiting.clone(), waiting), "asked about");
        assert!(asked.answered(id(1), asking, failed));
        assert!(asked.answered(id(2), asking, FormerIdAnswer::NotFormer));
        assert_eq!((asked.current(id(1)), asked.current(id(2))), (id(1), id(2)));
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
        let _watch = lookups.ask_again_on_return(&connection.read());
        for n in 1..=3 {
            asked().take(id(n), Standing::NotListed);
        }
        let (asking, _) = lookups.next_reads();
        connection.set(false);
        lookups.read_ended(id(1), asking, failed());
        lookups.read_ended(id(2), asking, failed());
        lookups.read_ended(id(3), asking, FormerIdAnswer::NotFormer);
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
        let Settled { asking, ask, let_go } = asked().settle();
        assert_eq!((ask, let_go), (vec![id(1)], vec![id(2)]), "1 alone: 2 has no reader, 3 and 4 no failed read");
        // It fails again: no settling makes it again until the connection has come back once more.
        lookups.read_ended(id(1), asking, failed());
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
            lookups.read_ended(id(n), asking, FormerIdAnswer::Failed("the daemon is away".into()));
        };
        fails(1);
        assert!(lookups.came_back(), "nothing else puts one on its way");
        assert_eq!(lock(&lookups.asked).unanswered(id(1)), Some(followed::Answer::Waiting));
        assert!(!lookups.came_back(), "a second return before that settling arrives wants no other");
        let (asking, ask) = lookups.next_reads();
        assert_eq!(ask, vec![id(1)], "and it makes the read again");
        lookups.read_ended(id(1), asking, FormerIdAnswer::Renumbered(id(9)));
        assert!(!lookups.came_back(), "the daemon has answered: nothing is left to ask again");
        // The read of 2 fails, and a reader names 3, which puts a settling on its way.
        fails(2);
        assert_eq!(lock(&lookups.asked).take(id(3), Standing::NotListed), Met::Named { settle: true });
        assert!(!lookups.came_back(), "the one on its way serves");
        assert_eq!(lookups.next_reads().1, vec![id(2), id(3)]);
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
        lookups.read_ended(id(1), asking - 1, FormerIdAnswer::NotFormer);
        assert_eq!((told(), runs()), ([waiting(), waiting(), waiting()], [1, 1, 1]), "dropped");
        lookups.read_ended(id(1), asking, FormerIdAnswer::Renumbered(id(9)));
        assert_eq!((told(), runs()), ([None, None, waiting()], [2, 2, 1]), "both readers of 1, and not that of 2");
        assert_eq!(lock(&lookups.asked).current(id(1)), id(9), "kept");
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
        lookups.read_ended(id(1), asking, FormerIdAnswer::Renumbered(id(9)));
        assert_eq!(now.get(), id(9), "it runs again, and is told the record");
        assert!(names(1), "and names the id still, having given it back and named it anew");
        drop((now, owner));
        assert!(!names(1), "the reader is gone, and has given back what it named");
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
            async move { Ok(start) }
        }));
        assert_eq!(found.ok().as_ref(), Some(&read), "and each read's answer is given");
        read
    }

    #[test]
    fn a_name_too_short_to_start_an_id_starts_no_read() {
        let whole = id(1).to_base64();
        assert!(read_for(&["", "abcde", "D12", "six or more, but no id's characters"]).is_empty());
        assert_eq!(read_for(&["abcde", &whole[..6], "D12", &whole]), vec![&whole[..6], whole.as_str()]);
    }

    #[test]
    fn a_name_typed_more_than_once_starts_one_read() {
        let whole = id(1).to_base64();
        // As one id typed into two pickers of a form, and its start into a third.
        assert_eq!(read_for(&[&whole, &whole[..6], &whole]), vec![&whole[..6], whole.as_str()]);
    }
}
