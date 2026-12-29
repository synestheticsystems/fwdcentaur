//! The ids the page meets that it lists no record by. Each may be an id a record had before the
//! records were renumbered (`fwd_core::former_ids`): a route's, from a bookmark or a note; a
//! reference's, in a text written before then; a name's, typed into a picker. A project keeps a
//! former id for every id each of its records has had, which can come to more than one read
//! selects, so the page holds no collection of them and keeps no query on them: it asks the daemon
//! about an id when it meets one, by a read that selects what is kept of that id alone. A route or
//! a text names a record of any project by a former id as by its present one, so an id of theirs is
//! looked for among every project's former ids, by one read, and the project's own decide where it
//! keeps such a one (`fwd_core::project_graph::ProjectGraph::renumbered_own_first`). While no project
//! keeps a former id, as on a store whose records were never renumbered, no such read is made, for an
//! id or for a typed name: the daemon would load its whole store for each, so the read of an id and
//! that of a name (`fwd_core::project_graph::ProjectGraph::own_former_ids_starting`) each ask it
//! first whether it keeps any.
//!
//! Which ids are asked about, what was answered and when an answer is let go is decided here:
//!
//! - A reader meets an id in a closure ([`FormerIdLookups::names_now`]). The id is asked about once
//!   the daemon has answered the page's standing queries and none of them lists a record by it
//!   ([`Standing`]), as a lookup names a record the page does not list only then
//!   (`store::look_up`); an id the page lists is taken as it is, with no read.
//! - An id is asked about once, however many readers name it, and what the daemon answered is
//!   kept for as long as a reader names the id and no longer ([`Asked`]), as the page keeps a
//!   record it names and does not list (`followed.rs`), so that nothing here grows with the
//!   page's life. The page reads it once and does not listen. Only a move that renumbers records
//!   writes former ids, and one that a record takes to another project with it
//!   (`fwd_core::task_move`) names that record still.
//! - A read that failed is told apart from the answer that no project keeps such a former id
//!   ([`FormerIdAnswer`]), and neither it nor a read still under way is taken for an id that
//!   nothing holds: what says so of an id asks here first ([`FormerIdLookups::unanswered`]). It is
//!   made again once each time the connection to the daemon comes back
//!   ([`FormerIdLookups::ask_again_on_return`]): the return puts its id among those the next
//!   settling asks about, and so does the end of a read that was under way at the return and fails
//!   after it ([`Asked::answered`]). No settling does so by itself: while the connection is down a
//!   read fails at once and runs its readers again, and what they then name would have it made
//!   again without end.
//! - A name typed into a picker is read where the page can wait, in the task its event's callback
//!   starts ([`own_former_ids_starting`]), and only when it may be an id: a whole id, or its first
//!   six characters or more ([`may_be_ids`]). The project's own former ids are read for it and no
//!   other project's: a picker takes the project's records alone, and refuses one of another
//!   project by its present id as by a former one. A name of fewer characters is no start of an id
//!   by the rule every typed id is read by (`fwd_core::ops::MIN_PREFIX`); and the shorter a start
//!   is, the more former ids a read of it selects, down to no start at all, which selects every
//!   one.
//!
//! Two things lie outside it. Whose page a route names is asked of the daemon by `whose/lookup.rs`,
//! through the rule every name typed for a principal is read by
//! (`fwd_core::naming::principal_named`), which reads the former ids that start with the name where
//! it may be an id and the project's principals alone do not settle it
//! (`fwd_core::naming::former_id_start`), and there too makes no such read while no project keeps
//! any; the answer is kept there, for the name the route gives. And which typed names need no read,
//! since what the page holds answers them already, is each box's to say, where it reads what it
//! offers: the new-task form's pickers and a task's scope box say it themselves, and the assignee's
//! box through the store (`store::former_ids_for_principal_named`).

use super::{lock, Arrivals};
use crate::followed::{self, Leases};
use crate::session::graph;
use ankurah::error::RetrievalError;
use ankurah::signals::{Subscribe, SubscriptionGuard};
use ankurah::EntityId;
use futures::future::try_join_all;
use fwd_core::former_ids::FormerIds;
use fwd_core::ops;
use fwd_core::project_graph::ProjectGraphError;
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

/// Which record an id names now, as far as the page can tell ([`FormerIdLookups::names_now`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NamesNow {
    /// This one: the record the id was renumbered to, and else the record of the id itself, whether
    /// or not anything holds it.
    Record(EntityId),
    /// The daemon has yet to answer the page's standing queries, or for the id.
    Waiting,
    /// The read of the id failed. It is made again when the connection comes back.
    Failed,
}

/// What the page can say of an id it asked the daemon about.
#[derive(Clone, Debug, PartialEq, Eq)]
enum FormerIdAnswer {
    /// The daemon has not answered yet the read that the settling of this number made
    /// ([`SettledIds::asking`]).
    Waiting(u64),
    /// The id is one this record had before it was renumbered.
    Renumbered(EntityId),
    /// The daemon answered: no project keeps such a former id, or those that do name different
    /// records by it.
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
struct SettledIds {
    /// Which settling this is, counted from the first: what the reads it starts are known by when
    /// they end ([`Asked::answered`]).
    asking: u64,
    /// The ids to ask the daemon about now.
    ask: Vec<EntityId>,
    /// The ids let go: nothing is kept of them here, and nothing is to be kept of their readers.
    let_go: Vec<EntityId>,
}

/// What becomes of a read that ended ([`Asked::answered`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ended {
    /// The page waited for it and keeps its answer, which the readers of its id run again to hear.
    Kept,
    /// It failed, and was begun before the connection last came back, so the next settling makes it
    /// again and the readers of its id go on waiting. `settle` says that a settling must be put on
    /// its way for it.
    MadeAgain { settle: bool },
    /// The page does not wait for it, and keeps nothing of it.
    Dropped,
}

/// Which ids the page has asked the daemon about and what it answered of each, apart from the
/// reads themselves, so that what the page says of an id is worked out as data.
#[derive(Debug, Default)]
struct Asked {
    leases: Leases,
    /// What the daemon answered of each id it was asked about, [`FormerIdAnswer::Waiting`] until
    /// it has: the ids some reader named when the ids were last settled, less those that have since
    /// been put among the ids to ask about again ([`Asked::ask_again`], [`Asked::answered`]).
    answers: BTreeMap<EntityId, FormerIdAnswer>,
    /// The ids for the next settling to ask about: those whose first reader came since the ids
    /// were last settled, and those whose read failed, once the connection has come back since the
    /// read began ([`Asked::ask_again`], [`Asked::answered`]).
    to_ask: BTreeSet<EntityId>,
    /// The ids whose last reader went since the ids were last settled.
    gone: BTreeSet<EntityId>,
    /// Whether a settling of the ids is on its way.
    pending: bool,
    /// How many times the ids were settled.
    settlings: u64,
    /// How many of those there had been when the connection last came back: the reads they made were
    /// begun before it did.
    settled_by_return: u64,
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
    /// last one and those put up to be asked about again since the connection came back
    /// ([`Asked::ask_again`], [`Asked::answered`]), and not by every id readers name. Each id whose
    /// last reader went and that no reader names now is let go, with what was answered of it,
    /// whether or not the daemon was asked about it yet; and each id newly named, or put up again,
    /// that a reader still names and that has neither an answer nor a read under way is to be asked
    /// about now, once. A reader that ran again meanwhile, giving its id back and naming it anew,
    /// finds its answer kept, or its read still under way, and starts no second read.
    fn settle(&mut self) -> SettledIds {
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
        SettledIds { asking, ask, let_go }
    }

    /// The read that the settling `asking` made for `id` ended, with `answer`. Where that is the
    /// read the page waits for, its answer is kept, but for a failure of a read begun before the
    /// connection last came back: the daemon can be asked now, and the return, which found the read
    /// still under way, put nothing up to be asked again ([`Asked::ask_again`]), so its id is put up
    /// here. A read begun since the return keeps its failure until the next one. Any other answer is
    /// dropped: that of a read whose id was let go meanwhile, and, where a reader named the id again
    /// and a later settling asked about it anew, that of the read made before, which would else
    /// stand in place of what the later read answers, or be told to readers it was not made for.
    fn answered(&mut self, id: EntityId, asking: u64, answer: FormerIdAnswer) -> Ended {
        if self.answers.get(&id) != Some(&FormerIdAnswer::Waiting(asking)) {
            return Ended::Dropped;
        }
        if matches!(answer, FormerIdAnswer::Failed(_)) && asking <= self.settled_by_return {
            self.answers.remove(&id);
            self.to_ask.insert(id);
            return Ended::MadeAgain { settle: self.wants_settling(true) };
        }
        self.answers.insert(id, answer);
        Ended::Kept
    }

    /// The connection to the daemon came back: each id whose read failed is taken as one newly
    /// named, which the next settling asks about, once, and whose answer the page waits for
    /// meanwhile. A read still under way is left to end ([`Asked::answered`]). Gives those ids, and
    /// whether a settling must be put on its way for them.
    fn ask_again(&mut self) -> (Vec<EntityId>, bool) {
        self.settled_by_return = self.settlings;
        let failed = self.answers.iter().filter(|(_, answer)| matches!(answer, FormerIdAnswer::Failed(_)));
        let failed: Vec<EntityId> = failed.map(|(id, _)| *id).collect();
        for id in &failed {
            self.answers.remove(id);
        }
        self.to_ask.extend(&failed);
        let settle = self.wants_settling(!failed.is_empty());
        (failed, settle)
    }

    /// Which record `id`, which a reader names, names now: the record it was renumbered to, once
    /// the daemon has answered that it is an id that record had before, and the record of `id`
    /// itself once it has answered that the id is no record's former one.
    fn names_now(&self, id: EntityId) -> NamesNow {
        match self.answers.get(&id) {
            Some(FormerIdAnswer::Renumbered(record)) => NamesNow::Record(*record),
            Some(FormerIdAnswer::NotFormer) => NamesNow::Record(id),
            Some(FormerIdAnswer::Failed(_)) => NamesNow::Failed,
            Some(FormerIdAnswer::Waiting(_)) | None => NamesNow::Waiting,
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
    /// The record `id` names now where the page can tell, and `id` itself where it cannot, for a
    /// reader that shows the id as it is meanwhile. It names `id` as [`FormerIdLookups::names_now`]
    /// does.
    pub(super) fn current(&self, id: EntityId, standing: Standing) -> EntityId {
        match self.names_now(id, standing) {
            NamesNow::Record(record) => record,
            NamesNow::Waiting | NamesNow::Failed => id,
        }
    }

    /// Which record `id` names now: its own when the page lists a record by it (`standing`), and
    /// else what the daemon was asked and has answered of it says ([`Asked::names_now`]). The reader
    /// running now names `id` until it runs again or leaves the page, and runs again when the daemon
    /// answers for it. Outside any reader, as in a listener on the window, the daemon is asked
    /// nothing: of an id the page does not list, the page can tell what a reader that names it was
    /// answered, as the Inbox does when it reads aloud the card whose line has asked (`cards.rs`),
    /// and no more.
    pub(super) fn names_now(&self, id: EntityId, standing: Standing) -> NamesNow {
        // Nothing would give the id back where no reader runs, so it is not named.
        if Owner::current().is_none() {
            return match standing {
                Standing::Listed => NamesNow::Record(id),
                Standing::Loading => NamesNow::Waiting,
                Standing::NotListed => lock(&self.asked).names_now(id),
            };
        }
        let met = lock(&self.asked).take(id, standing);
        let settle = match met {
            Met::Named { settle } => settle,
            Met::AsItIs if standing == Standing::Loading => return NamesNow::Waiting,
            Met::AsItIs => return NamesNow::Record(id),
        };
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
        lock(&self.asked).names_now(id)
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
    /// the connection is up (`store::connected`), and `settle` puts a settling on its way
    /// ([`FormerIdLookups::settle`]): handed in, since that one starts a task of the browser's.
    pub(super) fn ask_again_on_return(
        &self,
        connected: &impl Subscribe<bool>,
        settle: impl Fn(&FormerIdLookups) + Send + Sync + 'static,
    ) -> SubscriptionGuard {
        let this = self.clone();
        connected.subscribe(move |up: bool| {
            if up && this.came_back() {
                settle(&this);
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
    /// no other. A read that failed and is to be made again puts the next settling on its way.
    pub(super) fn settle(&self) {
        let this = self.clone();
        spawn_local(async move {
            let (asking, ask) = this.next_reads();
            for id in ask {
                let this = this.clone();
                spawn_local(async move {
                    if this.read_ended(id, asking, answer(id).await) {
                        this.settle();
                    }
                });
            }
        });
    }

    /// The reads the settling on its way is to make ([`Asked::settle`]): the ids to ask the daemon
    /// about now, with the number their reads are known by. Of the readers of an id let go nothing
    /// is kept from here on.
    fn next_reads(&self) -> (u64, Vec<EntityId>) {
        let SettledIds { asking, ask, let_go } = lock(&self.asked).settle();
        for id in let_go {
            self.readers.forget(id);
        }
        (asking, ask)
    }

    /// The read of `id` that the settling `asking` made ended, with `answer` ([`Asked::answered`]):
    /// where its answer is kept, the readers of the id run again. True when a settling must be put
    /// on its way to make the read again.
    #[must_use = "the readers wait for good where no settling makes the read again"]
    fn read_ended(&self, id: EntityId, asking: u64, answer: FormerIdAnswer) -> bool {
        let ended = lock(&self.asked).answered(id, asking, answer);
        if ended == Ended::Kept {
            self.readers.fire(id);
        }
        ended == Ended::MadeAgain { settle: true }
    }
}

/// What the daemon answers of `id`.
async fn answer(id: EntityId) -> FormerIdAnswer {
    told(id, graph().renumbered_own_first(id).await)
}

/// What the lookup of the record that `id` was an id of before says of it: that record, of whichever
/// project; that it was no record's; or, of a lookup that failed, that the page cannot tell, and
/// why, which is neither.
fn told(id: EntityId, record: Result<Option<EntityId>, ProjectGraphError>) -> FormerIdAnswer {
    match record {
        Ok(record) => record.map_or(FormerIdAnswer::NotFormer, FormerIdAnswer::Renumbered),
        Err(e) => {
            tracing::warn!("the lookup of the record that {id} was an id of before failed: {e}");
            FormerIdAnswer::Failed(e.to_string())
        }
    }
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
/// what [`read_each`] finds for them, by a read that the graph does not make where the node keeps no
/// former id (`fwd_core::project_graph::ProjectGraph::own_former_ids_starting`). For the task an
/// event's callback starts, where the page can wait for the daemon; nothing of the answer is kept
/// here once the task has it.
pub async fn own_former_ids_starting(typed: &[&str]) -> Result<FormerIds, RetrievalError> {
    let graph = &graph();
    let found = read_each(typed, |start| graph.own_former_ids_starting(start)).await?;
    Ok(FormerIds::from_views(&found))
}

/// All that `read` finds for the names `typed` that may be an id, one read for each, once
/// ([`may_be_ids`]), the reads side by side.
async fn read_each<'a, Found, Read>(
    typed: &[&'a str],
    read: impl FnMut(&'a str) -> Read,
) -> Result<Vec<Found>, RetrievalError>
where
    Read: Future<Output = Result<Vec<Found>, RetrievalError>>,
{
    let found = try_join_all(may_be_ids(typed).into_iter().map(read)).await?;
    Ok(found.into_iter().flatten().collect())
}

#[cfg(test)]
mod tests;
