//! The page's standing live queries and the lookups over them.
//!
//! A lookup is made inside a reactive closure (a memo, an effect, a closure a `view!` draws): it
//! makes that closure a reader of what it reads, and a lookup of a record the standing queries do
//! not hold names the record's id for the closure, which changes what a live read asks the daemon
//! for, and gives it back when the closure runs again or leaves the page (`followed.rs`). Made
//! where no reactive owner is, as in an event handler, a lookup names nothing, so a record of
//! another project that no closure names is not found there.
//!
//! One query per collection of the project's graph for the whole page (a project holds dozens to
//! hundreds of tasks, not millions), opened once after boot. Every read below is tracked by the reactive_graph
//! bridge, which turns it into a Leptos dependency, so any closure in a `view!` that calls these
//! re-renders when the daemon sends a change. A whole collection (`tasks()`) is copied whole, and
//! its reader runs again at any change to any member. One entity looked up by its id (`task(id)`),
//! or the relations at one entity (`relations_of`), is copied alone: its reader runs again when
//! that entity arrives or leaves ([`Arrivals`]), and, through the fields it reads, when it changes.
//! A row looks up what it names by id, so that the page's work at each change grows with the rows
//! that name what changed rather than with its rows times everything it holds (tasks GEQEKfUd,
//! unFIWd5c).
//!
//! The standing queries hold the project's records, which every list shows. A lookup by id answers
//! for a record of another project too, which the page names and does not list (the far end of a
//! relation, a message's author there, a dependency there, a relation a notification is about),
//! from the live reads `followed.rs` keeps; the record's project says whose it is ([`whose`]), and
//! the page names a record of another project with its project's name ([`named`]). The relations at
//! a record ([`relations_of`]) are those its project made and those another project made that
//! touch it, each kept while either read holds it ([`Ends`]).
//!
//! An id that the standing queries list no record by may be one a record had before the project's
//! records were renumbered. The page holds no collection of those: it asks the daemon about such an
//! id when it meets one (`store/former_id_lookups.rs`), a route's or a text's as a reader meets it
//! ([`current`]), and a name typed into a picker in the task the picker's callback starts
//! ([`own_former_ids_starting`]).

mod former_id_lookups;
mod standing_query;

pub use former_id_lookups::{own_former_ids_starting, NamesNow};

use ankurah::changes::{ChangeSet, ItemChange};
use ankurah::component::Views;
use ankurah::signals::{Get as AnkurahGet, Subscribe, SubscriptionGuard};
use ankurah::{EntityId, LiveQuery, View};
use ankurah_commons::records::TitleView;
use fwd_core::dormancy;
use fwd_core::former_ids::FormerIds;
use fwd_core::messages::migrated::MigratedMessage;
use fwd_core::messages::MessageParts;
use fwd_core::model::*;
use fwd_core::naming::{self, Named, Settled, Work};
use fwd_core::ops;
use fwd_core::project_graph::{
    Followed, InProjectView, ProjectGraph, ProjectRecord, RecordViews, SelectedQuery, Whose,
};
use fwd_core::rules::{self, Readiness, TaskSnapshot};
use leptos::prelude::{untrack, use_context, ArcRwSignal, ArcTrigger, Get, Notify, Track};
use send_wrapper::SendWrapper;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use wasm_bindgen_futures::spawn_local;

use crate::clock;
use crate::followed::{Answer, Following};
use crate::session::{self, graph};
use crate::thread::Model;
use former_id_lookups::{FormerIdLookups, Standing};
use standing_query::StandingQuery;
use std::fmt;

/// One kind of record the page reads, each as `R`, the view that names its project alone or beside
/// the views of its other components: its project's, which its lists show, and those it names and
/// does not list, wherever in the node they are (`followed.rs`).
struct Records<R: RecordViews> {
    listed: StandingQuery<R>,
    named: Following<R>,
}

impl<R: RecordViews> Records<R> {
    fn open(graph: &ProjectGraph, listed: SelectedQuery<R>) -> Result<Records<R>, ankurah::error::RetrievalError> {
        Ok(Records { listed: StandingQuery::new(listed), named: Following::new(graph.follow_live(&BTreeSet::new())?) })
    }
}

struct Store {
    /// The record of the project the page shows, which every record of its lists names.
    here: EntityId,
    tasks: Records<(TaskView, TaskParts)>,
    /// The project's relations, and those the page names by their ids wherever they were made (a
    /// notification's relation).
    relations: Records<RelationView>,
    /// The relations other projects made from or to the records whose relations a reader reads.
    relations_elsewhere: Following<RelationView>,
    /// Every project of the node, by whose names the page names a record of another project.
    projects: StandingQuery<ProjectView>,
    /// The collections the page reads beside its tasks and their relations, each opened only when
    /// the page names it.
    scopes: Option<Records<(ScopeView, TitleView)>>,
    principals: Option<Records<PrincipalView>>,
    messages: Option<Records<(PlacementView, MessageParts)>>,
    anchors: Option<Records<CodeAnchorView>>,
    decisions: Option<Records<(DecisionView, TitleView)>>,
    /// The messages a migration made, of every project, each with its mark: which of the messages
    /// the page shows, from wherever it reads them, are such ([`is_migrated`]). They are few.
    migrated_messages: Option<StandingQuery<MigratedMessage>>,
    /// Whether the daemon has answered every standing query above (`standing_loaded`).
    answered: ArcRwSignal<bool>,
    /// The ids readers meet that the queries above list no record by, and what the daemon answers
    /// of each (`current`).
    former_id_lookups: FormerIdLookups,
    /// The readers of each entity looked up by its id in the queries above.
    arrivals: Arrivals,
    /// The relations at each entity (`relations_of`).
    ends: Ends,
    /// What keeps the two above current, and has a failed read of `former_id_lookups`'s made again
    /// when the connection comes back, for as long as the page.
    _watching: Vec<SubscriptionGuard>,
    /// What the first open asked for, which holds for as long as the page.
    opened_with: OpenedWith,
}

/// What the store was opened with: what the task query selects and the collections opened beside
/// it. The collections are a set, so that a later open naming them in another order is admitted.
struct OpenedWith {
    tasks: Tasks,
    reads: BTreeSet<Collection>,
}

/// The tasks of the project the store's task query holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Tasks {
    /// Every task, as the app reads them.
    Every,
    /// The tasks a predicate selects, as the wallboard reads them.
    #[cfg(feature = "wallboard")]
    Selected(String),
}

impl fmt::Display for Tasks {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Tasks::Every => f.write_str("every task"),
            #[cfg(feature = "wallboard")]
            Tasks::Selected(predicate) => write!(f, "`{predicate}`"),
        }
    }
}

impl OpenedWith {
    fn new(tasks: Tasks, reads: &[Collection]) -> Self {
        OpenedWith { tasks, reads: reads.iter().copied().collect() }
    }

    /// A later open asking for `asked`: other tasks or other collections are refused, since the
    /// store cannot give them without opening again, and are never ignored.
    fn admit(&self, asked: &OpenedWith) -> Result<(), String> {
        if self.tasks != asked.tasks {
            Err(format!("the task query already selects {}, not {}", self.tasks, asked.tasks))
        } else if self.reads != asked.reads {
            Err(format!("the store already reads {:?}, not {:?}", self.reads, asked.reads))
        } else {
            Ok(())
        }
    }
}

/// A collection the store keeps a standing query on beside the tasks and their relations, which
/// every page reads. A page names the collections it reads, and the store opens those alone, so
/// that a page loads, caches and waits for nothing it never shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Collection {
    Scopes,
    Principals,
    Messages,
    Anchors,
    Decisions,
    /// The messages a migration made, which every page that names a message's author reads.
    MigratedMessages,
}

impl Collection {
    /// Every collection: the app's pages read them all between them.
    pub const ALL: [Collection; 6] = [
        Collection::Scopes,
        Collection::Principals,
        Collection::Messages,
        Collection::Anchors,
        Collection::Decisions,
        Collection::MigratedMessages,
    ];
}

static STORE: OnceLock<SendWrapper<Store>> = OnceLock::new();

/// Opens the app's standing queries: every task, and every collection.
pub fn open() -> Result<(), String> {
    open_with(Tasks::Every, &Collection::ALL)
}

/// Opens the standing queries on the project's graph: the tasks `tasks` names, their relations,
/// and the collections `reads` names, in any order. The store lives as long as the page, so its
/// first open binds both: other tasks or other collections are refused, never ignored
/// ([`OpenedWith`]).
pub fn open_with(tasks: Tasks, reads: &[Collection]) -> Result<(), String> {
    let asked = OpenedWith::new(tasks, reads);
    if let Some(store) = STORE.get() {
        return store.opened_with.admit(&asked);
    }
    let graph = graph();
    let refused =
        |what: &'static str| move |e: ankurah::error::RetrievalError| format!("the {what} query was refused: {e}");
    // The query of each collection `reads` names, and none for the others.
    let named = |collection| asked.reads.contains(&collection);
    // Each collection's records of the project, and the reads of those of that kind the page names.
    fn records<R: RecordViews>(
        graph: &ProjectGraph,
        listed: Result<SelectedQuery<R>, ankurah::error::RetrievalError>,
    ) -> Result<Records<R>, ankurah::error::RetrievalError> {
        Records::open(graph, listed?)
    }
    let tasks = records(
        &graph,
        match &asked.tasks {
            Tasks::Every => graph.query_all::<(TaskView, TaskParts)>(),
            #[cfg(feature = "wallboard")]
            Tasks::Selected(predicate) => graph.query::<(TaskView, TaskParts)>(predicate.as_str()),
        },
    )
    .map_err(refused("tasks"))?;
    let relations = records(&graph, graph.query_all::<RelationView>()).map_err(refused("relations"))?;
    let relations_elsewhere = graph
        .relations_made_elsewhere_live(&BTreeSet::new())
        .map(Following::new)
        .map_err(refused("relations made elsewhere"))?;
    let projects = graph.query_projects().map(StandingQuery::new).map_err(refused("projects"))?;
    let scopes = named(Collection::Scopes)
        .then(|| records(&graph, graph.query_all::<(ScopeView, TitleView)>()).map_err(refused("scopes")))
        .transpose()?;
    let principals = named(Collection::Principals)
        .then(|| records(&graph, graph.query_all::<PrincipalView>()).map_err(refused("principals")))
        .transpose()?;
    let messages = named(Collection::Messages)
        .then(|| records(&graph, graph.query_all::<(PlacementView, MessageParts)>()).map_err(refused("messages")))
        .transpose()?;
    let anchors = named(Collection::Anchors)
        .then(|| records(&graph, graph.query_all::<CodeAnchorView>()).map_err(refused("anchors")))
        .transpose()?;
    let decisions = named(Collection::Decisions)
        .then(|| records(&graph, graph.query_all::<(DecisionView, TitleView)>()).map_err(refused("decisions")))
        .transpose()?;
    let migrated_messages = named(Collection::MigratedMessages)
        .then(|| graph.query_migrated_messages().map(StandingQuery::new).map_err(refused("migrated messages")))
        .transpose()?;
    // Watched from before any of them answers, so that every arrival is heard.
    let (arrivals, ends) = (Arrivals::default(), Ends::default());
    let mut watching = vec![
        ends.watch(&relations.listed, RelationRead::Project),
        arrivals.watch(relations_elsewhere.live().live()),
        ends.watch(relations_elsewhere.live().live(), RelationRead::MadeElsewhere),
        arrivals.watch(&projects),
    ];
    watching.extend(migrated_messages.as_ref().map(|query| arrivals.hear(query, |(placement, _)| placement.id())));
    for records in [
        Some(arrivals.watch_records(&tasks)),
        Some(arrivals.watch_records(&relations)),
        scopes.as_ref().map(|r| arrivals.watch_records(r)),
        principals.as_ref().map(|r| arrivals.watch_records(r)),
        messages.as_ref().map(|r| arrivals.watch_records(r)),
        anchors.as_ref().map(|r| arrivals.watch_records(r)),
        decisions.as_ref().map(|r| arrivals.watch_records(r)),
    ]
    .into_iter()
    .flatten()
    {
        watching.extend(records);
    }
    let former_id_lookups = FormerIdLookups::default();
    watching.push(former_id_lookups.ask_again_on_return(&connected(), FormerIdLookups::settle));
    let store = Store {
        here: graph.record(),
        tasks,
        relations,
        relations_elsewhere,
        projects,
        scopes,
        principals,
        messages,
        anchors,
        decisions,
        migrated_messages,
        answered: ArcRwSignal::new(false),
        former_id_lookups,
        arrivals,
        ends,
        _watching: watching,
        opened_with: asked,
    };
    STORE.set(SendWrapper::new(store)).ok();
    spawn_local(note_the_daemons_answers());
    Ok(())
}

/// Whether the page is connected to the daemon, for what asks the daemon again when the connection
/// comes back: the socket client tells its listeners that it is up once for each connection, when
/// the daemon can be asked.
pub fn connected() -> impl Subscribe<bool> {
    session::client().connection_state().map(|state| state.to_string() == "Connected")
}

fn store() -> &'static Store {
    STORE.get().expect("store opened by App")
}

/// The standing query of `collection`, which the page must have named when it opened the store:
/// reading one it did not name is the page's mistake, and stops it rather than show nothing.
fn opened<T>(query: &Option<T>, collection: Collection) -> &T {
    query.as_ref().unwrap_or_else(|| panic!("the page reads {collection:?}, which it did not open the store with"))
}

// Each kind's records, by the store they are read from: what a lookup that names an id of that
// kind reads, and what gives the id back once its reader has gone.
fn task_records(store: &Store) -> &Records<(TaskView, TaskParts)> {
    &store.tasks
}
fn relation_records(store: &Store) -> &Records<RelationView> {
    &store.relations
}
fn scope_records(store: &Store) -> &Records<(ScopeView, TitleView)> {
    opened(&store.scopes, Collection::Scopes)
}
fn principal_records(store: &Store) -> &Records<PrincipalView> {
    opened(&store.principals, Collection::Principals)
}
fn message_records(store: &Store) -> &Records<(PlacementView, MessageParts)> {
    opened(&store.messages, Collection::Messages)
}
fn anchor_records(store: &Store) -> &Records<CodeAnchorView> {
    opened(&store.anchors, Collection::Anchors)
}
fn decision_records(store: &Store) -> &Records<(DecisionView, TitleView)> {
    opened(&store.decisions, Collection::Decisions)
}
/// The messages a migration made, which the page lists nowhere.
fn migrated_messages(store: &Store) -> &StandingQuery<MigratedMessage> {
    opened(&store.migrated_messages, Collection::MigratedMessages)
}

pub fn tasks() -> Vec<(TaskView, TaskParts)> {
    store().tasks.listed.get()
}
pub fn relations() -> Vec<RelationView> {
    store().relations.listed.get()
}
/// Every scope of the project, each with its title.
pub fn scopes() -> Vec<(ScopeView, TitleView)> {
    scope_records(store()).listed.get()
}
pub fn principals() -> Vec<PrincipalView> {
    principal_records(store()).listed.get()
}
pub fn messages() -> Vec<(PlacementView, MessageParts)> {
    message_records(store()).listed.get()
}

/// What the page can say of what [`messages`] does not hold: that the project has no such message
/// once the daemon has answered the query, that it is still loading, or that the query did not load,
/// so that nobody takes a comment the page could not read for one that was never written. Read inside
/// a closure, which then runs again when that changes.
pub fn messages_answer() -> Answer {
    message_records(store()).listed.answer()
}

/// What the page can say of a task that [`tasks`] does not hold, as [`messages_answer`] says it.
pub fn tasks_answer() -> Answer {
    task_records(store()).listed.answer()
}

/// What the page can say of a scope that [`scopes`] does not hold, as [`messages_answer`] says it.
pub fn scopes_answer() -> Answer {
    scope_records(store()).listed.answer()
}

/// What the page can say of a principal that [`principals`] does not hold, as [`messages_answer`] says it.
fn principals_answer() -> Answer {
    principal_records(store()).listed.answer()
}

/// What the page can say of a highlight that the project's do not hold, as [`messages_answer`] says it.
fn anchors_answer() -> Answer {
    anchor_records(store()).listed.answer()
}

/// What the page can say of a decision that [`decisions`] does not hold, as [`messages_answer`] says it.
pub fn decisions_answer() -> Answer {
    decision_records(store()).listed.answer()
}

/// What the page can say of a relation that [`relations`] does not hold, as [`messages_answer`] says
/// it: that a task is worked in no scope only once the daemon has answered the query.
pub fn relations_answer() -> Answer {
    store().relations.listed.answer()
}

/// Whether a migration made the message `message`, of whichever project, as far as the page has read
/// ([`migrated_answer`]): read inside a closure, which then runs again when it learns of the mark.
pub fn is_migrated(message: EntityId) -> bool {
    member(migrated_messages(store()), message).is_some()
}

/// What the page can say of a message that [`is_migrated`] does not find, as [`messages_answer`] says
/// it: that no migration made it only once the daemon has answered the query.
pub fn migrated_answer() -> Answer {
    migrated_messages(store()).answer()
}

/// Every decision of the project, each with its title, by number (`ops::decisions_by_number`).
pub fn decisions() -> Vec<(DecisionView, TitleView)> {
    ops::decisions_by_number(decision_records(store()).listed.get())
}

/// The record `id` names now: the one it was renumbered to when it is an id a record had before,
/// of this project or, where the project keeps no such former id, of any other, and itself
/// otherwise. An id the standing queries list a record by is taken as it is; any other is asked of
/// the daemon once they have answered, and is itself until the daemon has answered for it
/// (`store/former_id_lookups.rs`). Read inside a closure, which names the id until it runs again or
/// leaves the page, and runs again when the daemon answers.
pub fn current(id: EntityId) -> EntityId {
    store().former_id_lookups.current(id, standing_of(id))
}

/// Which record `id` names now, and whether the page can tell yet: as [`current`], for a reader
/// that does something once from the answer and must not take an id still being asked about for the
/// record's own.
pub fn names_now(id: EntityId) -> NamesNow {
    store().former_id_lookups.names_now(id, standing_of(id))
}

/// What the standing queries say of `id`, which a reader meets.
fn standing_of(id: EntityId) -> Standing {
    let store = store();
    // Every standing query is asked: those of the kinds the page draws and, beside them, the
    // project's relations and the node's projects, whose ids a text may hold too.
    let lists_it = kinds_read(store).into_iter().any(|model| listed(store, model, id))
        || member(&store.relations.listed, id).is_some()
        || member(&store.projects, id).is_some();
    Standing::of(lists_it, standing_loaded)
}

/// Whether the daemon has answered every standing query, so that an empty result means none
/// rather than not yet, and a choice made once from them, such as the card the Inbox or the
/// Questions page selects first or the scope the Graph and Decisions pages open on, is made from
/// everything there is. Each query first answers from this load's own browser storage, which
/// starts empty on every load, and then receives the daemon's answer in small batches (some 70 ms
/// after a fresh load, longer over a LAN): a page that took the first answer for the daemon's said
/// it had nothing while what it shows was on its way (the Inbox's "Nothing waiting.": task
/// tcUrcN1T), and a first card chosen then was whichever arrived first (the oldest, in the check
/// that found it: task PVZ3Ovza). Every page waits on this one signal, so no caller has to
/// remember that the first answer is not the daemon's; what a page says while it waits is
/// `empty.rs`'s. Asked inside a closure, it makes the closure a dependent of the answer, so the
/// closure asks again once the daemon has answered.
pub fn standing_loaded() -> bool {
    store().answered.get()
}

/// Notes which of the standing queries the page opened the daemon has answered, each as it is answered,
/// and then that all of them are. The daemon answers them side by side.
async fn note_the_daemons_answers() {
    let store = store();
    let mut notes = vec![
        store.tasks.listed.note_answer("tasks"),
        store.relations.listed.note_answer("relations"),
        store.projects.note_answer("projects"),
    ];
    notes.extend(store.scopes.as_ref().map(|scopes| scopes.listed.note_answer("scopes")));
    notes.extend(store.principals.as_ref().map(|principals| principals.listed.note_answer("principals")));
    notes.extend(store.messages.as_ref().map(|messages| messages.listed.note_answer("messages")));
    notes.extend(store.anchors.as_ref().map(|anchors| anchors.listed.note_answer("anchors")));
    notes.extend(store.decisions.as_ref().map(|decisions| decisions.listed.note_answer("decisions")));
    notes.extend(store.migrated_messages.as_ref().map(|migrated| migrated.note_answer("migrated messages")));
    standing_query::note_all(notes, store.answered.clone()).await;
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// What one change in a query's change set says of the entity it names: that it came into the
/// query's results, or went out of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Moved {
    Arrived,
    Left,
}

/// What `change` says: an `Initial` (the first answer) or an `Add` that its entity arrived, a
/// `Remove` that it left, and an `Update`, a change to an entity that stays, neither.
fn moved<I>(change: &ItemChange<I>) -> Option<Moved> {
    match change {
        ItemChange::Initial { .. } | ItemChange::Add { .. } => Some(Moved::Arrived),
        ItemChange::Remove { .. } => Some(Moved::Left),
        ItemChange::Update { .. } => None,
    }
}

/// The readers of entities looked up by their ids, each run again when the entity it looked up
/// arrives in or leaves a query this watches, as the query's change sets name it. The result set's
/// own lookup (`by_id`) runs its reader again whenever any member arrives or leaves, so every row
/// that looked up a message ran again as each message of a load arrived (task unFIWd5c). An id
/// names one entity whatever its collection, so one `Arrivals` serves several queries.
///
/// It holds a trigger for each id looked up, which goes when its entity leaves (the readers run
/// again, and one that reads the id again makes a new trigger). reactive_graph does not say
/// whether a trigger has a reader left, so a trigger whose readers are all gone stays until then:
/// the map holds at most one small entry for each id the page has looked up. The page looks up
/// the entities its standing queries hold in full, by which the map grows as they do, by far less;
/// and it looks up ids it never holds, whose entries stay, since nothing arrives or leaves by them.
/// Those are ids that records had before they were renumbered, which a route or a text still names
/// (`store/former_id_lookups.rs`), of which there are no more than the node's former ids; and ids
/// that nothing has or had, which a route or a text may hold too, and which nothing bounds but what
/// the page is given to read.
#[derive(Clone, Default)]
pub struct Arrivals(Arc<Mutex<HashMap<EntityId, ArcTrigger>>>);

impl Arrivals {
    /// Hears what `query`, a query of one view, gains and loses, for as long as the guard is kept.
    pub fn watch<V: View + Views + Clone + Send + Sync + 'static>(&self, query: &LiveQuery<V>) -> SubscriptionGuard {
        self.hear(query, V::id)
    }

    /// Hears what both reads of a kind of record gain and lose: the project's, and those the page
    /// names. A change's item is the whole read, whose record is the one its own view names.
    fn watch_records<R: RecordViews>(&self, records: &Records<R>) -> [SubscriptionGuard; 2] {
        let id = |read: &R| read.own().id();
        [self.hear(&records.listed, id), self.hear(records.named.live().live(), id)]
    }

    /// Hears what `query` gains and loses, `id` giving the id of the record a change's item reads.
    fn hear<R>(&self, query: &LiveQuery<R>, id: fn(&R) -> EntityId) -> SubscriptionGuard
    where
        R: Views + Clone + Send + Sync + 'static,
    {
        let arrivals = self.clone();
        query.subscribe(move |changes: ChangeSet<R>| arrivals.run_readers_of(&changes.changes, id))
    }

    /// Runs again the readers of each record that `changes` say arrived or left, `id` giving the
    /// id of the record a change's item reads.
    fn run_readers_of<R>(&self, changes: &[ItemChange<R>], id: fn(&R) -> EntityId) {
        for change in changes {
            match moved(change) {
                Some(Moved::Arrived) => self.fire(id(change.entity())),
                Some(Moved::Left) => self.forget(id(change.entity())),
                None => {}
            }
        }
    }

    /// The member `id` of `query`, a query this watches, found by its id without copying the others:
    /// read inside a closure, which then runs again when it arrives or leaves, and, through the
    /// fields the closure reads, when it changes, but not when another member does.
    pub fn member<R: Views + Clone + 'static>(&self, query: &LiveQuery<R>, id: EntityId) -> Option<R> {
        self.track(id);
        untrack(|| query.resultset().by_id(&id))
    }

    /// Makes the closure reading `id` run again when the entity arrives or leaves.
    fn track(&self, id: EntityId) {
        let trigger = lock(&self.0).entry(id).or_default().clone();
        trigger.track();
    }

    /// Runs again every closure that read `id`.
    fn fire(&self, id: EntityId) {
        let trigger = lock(&self.0).get(&id).cloned();
        if let Some(trigger) = trigger {
            trigger.notify();
        }
    }

    /// Runs again every closure that read `id`, whose entity left, and drops its trigger.
    fn forget(&self, id: EntityId) {
        let trigger = lock(&self.0).remove(&id);
        if let Some(trigger) = trigger {
            trigger.notify();
        }
    }
}

/// One of the two reads of relations [`Ends`] keeps the ends of: the project's own, and the read of
/// those other projects made that touch the records whose relations a reader reads. A relation whose
/// project changes, as one from a task that moves does, leaves one and arrives in the other, and the
/// two say so in either order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum RelationRead {
    Project,
    MadeElsewhere,
}

/// The ids of the relations at each entity, from or to it, in the order the relations queries hold
/// them (by id), kept from the queries' change sets, with the readers of each entity's. Each
/// relation is kept with the reads that hold it, and stays at its ends while either does, so that
/// one read's departure never takes away what the other holds.
#[derive(Clone, Default)]
struct Ends {
    by_entity: Arc<Mutex<HashMap<EntityId, RelationsAt>>>,
    readers: Arrivals,
}

/// The relations at one entity, by id, each with the reads that hold it.
type RelationsAt = BTreeMap<EntityId, BTreeSet<RelationRead>>;

impl Ends {
    /// Keeps the ends of what `relations`, the read `read`, gains and loses, for as long as the
    /// guard is kept. A relation's ends never change once it is written.
    fn watch(&self, relations: &LiveQuery<RelationView>, read: RelationRead) -> SubscriptionGuard {
        let ends = self.clone();
        relations.subscribe(move |changes: ChangeSet<RelationView>| {
            for change in &changes.changes {
                let Some(moved) = moved(change) else { continue };
                let arrived = moved == Moved::Arrived;
                let r = change.entity();
                // Untracked: this runs inside whatever the change interrupted.
                let Some((from, to)) = untrack(|| Some((r.from_id().ok()?, r.to_id().ok()?))) else { continue };
                ends.place(from, r.id(), read, arrived);
                if to != from {
                    ends.place(to, r.id(), read, arrived);
                }
            }
        })
    }

    /// Records that `read` holds the relation at the entity when it `arrived`, else that it no
    /// longer does, dropping a relation no read holds and an entity left with none, and runs the
    /// entity's readers again when the relations at it changed.
    fn place(&self, entity: EntityId, relation: EntityId, read: RelationRead, arrived: bool) {
        let changed = {
            let mut by_entity = lock(&self.by_entity);
            let at = by_entity.entry(entity).or_default();
            let held = at.contains_key(&relation);
            if arrived {
                at.entry(relation).or_default().insert(read);
            } else if let Some(reads) = at.get_mut(&relation) {
                reads.remove(&read);
                if reads.is_empty() {
                    at.remove(&relation);
                }
            }
            let changed = held != at.contains_key(&relation);
            if at.is_empty() {
                by_entity.remove(&entity);
            }
            changed
        };
        if changed {
            self.readers.fire(entity);
        }
    }

    /// The ids of the relations at `id`, read inside a closure, which then runs again when one of
    /// them arrives or leaves.
    fn of(&self, id: EntityId) -> Vec<EntityId> {
        self.readers.track(id);
        lock(&self.by_entity).get(&id).map(|at| at.keys().copied().collect()).unwrap_or_default()
    }
}

/// The member `id` of `query`, one of the standing queries ([`Arrivals::member`]).
fn member<R: Views + Clone + 'static>(query: &LiveQuery<R>, id: EntityId) -> Option<R> {
    store().arrivals.member(query, id)
}

/// The record `id` of the kind `records` reads: the project's, else one the page names wherever it
/// is, which the reader asking names until it runs again or leaves the page (`followed.rs`). Before
/// the daemon has answered the standing queries, a record of the project may still be on its way,
/// so nothing is named yet, and the reader runs again once they have answered.
fn look_up<R: RecordViews>(records: fn(&Store) -> &Records<R>, id: EntityId) -> Option<R> {
    let store = store();
    if let Some(found) = member(&records(store).listed, id) {
        return Some(found);
    }
    if !standing_loaded() {
        return None;
    }
    name(move |store| &records(store).named, id);
    member(records(store).named.live().live(), id)
}

/// Names `id` in the read `following` gives, for the reader running now, and tells the read when
/// that changes the ids it reads for.
fn name<R, F>(following: F, id: EntityId)
where
    R: RecordViews,
    F: Fn(&'static Store) -> &'static Following<R> + Copy + Send + Sync + 'static,
{
    let ask = move || Following::ask(move || following(store()));
    let let_go = move || {
        if following(store()).give_back(id) {
            ask();
        }
    };
    if following(store()).name(id, let_go) {
        ask();
    }
}

/// What the page can say of `id`, a record of the kind `records` reads that a lookup did not find:
/// read inside a closure, which then runs again when the daemon answers.
fn answer_for<R: RecordViews>(records: fn(&Store) -> &Records<R>, id: EntityId) -> Answer {
    if !standing_loaded() {
        return Answer::Waiting;
    }
    name(move |store| &records(store).named, id);
    records(store()).named.answer_for(id)
}

// A lookup by id answers for the project's records and for those the page names in other projects;
// [`whose`] tells them apart.
pub fn task(id: EntityId) -> Option<(TaskView, TaskParts)> {
    look_up(task_records, id)
}
pub fn scope(id: EntityId) -> Option<(ScopeView, TitleView)> {
    look_up(scope_records, id)
}
pub fn message(id: EntityId) -> Option<(PlacementView, MessageParts)> {
    look_up(message_records, id)
}
pub fn anchor(id: EntityId) -> Option<CodeAnchorView> {
    look_up(anchor_records, id)
}
pub fn decision(id: EntityId) -> Option<(DecisionView, TitleView)> {
    look_up(decision_records, id)
}
pub fn principal(id: EntityId) -> Option<PrincipalView> {
    look_up(principal_records, id)
}

/// The kinds of record the page reads, in the order an id of a kind it does not know is looked up.
fn kinds_read(store: &Store) -> Vec<Model> {
    [
        (Model::Task, true),
        (Model::Decision, store.decisions.is_some()),
        (Model::Message, store.messages.is_some()),
        (Model::Scope, store.scopes.is_some()),
        (Model::Anchor, store.anchors.is_some()),
        (Model::Principal, store.principals.is_some()),
    ]
    .into_iter()
    .filter_map(|(model, read)| read.then_some(model))
    .collect()
}

/// Whether the project's records of the kind `model` hold `id`.
fn listed(store: &Store, model: Model, id: EntityId) -> bool {
    match model {
        Model::Task => member(&task_records(store).listed, id).is_some(),
        Model::Decision => member(&decision_records(store).listed, id).is_some(),
        Model::Message => member(&message_records(store).listed, id).is_some(),
        Model::Scope => member(&scope_records(store).listed, id).is_some(),
        Model::Anchor => member(&anchor_records(store).listed, id).is_some(),
        Model::Principal => member(&principal_records(store).listed, id).is_some(),
    }
}

/// Whether the page holds `id` as a record of the kind `model`, the project's or one it names.
fn held(model: Model, id: EntityId) -> bool {
    match model {
        Model::Task => task(id).is_some(),
        Model::Decision => decision(id).is_some(),
        Model::Message => message(id).is_some(),
        Model::Scope => scope(id).is_some(),
        Model::Anchor => anchor(id).is_some(),
        Model::Principal => principal(id).is_some(),
    }
}

/// The kind of record `id` is, as the page holds it: the project's records of every kind are asked
/// first, so that a record of the project names nothing in the reads of other projects' records;
/// then the reads of each kind in turn, up to the one holding it. None while nothing holds it.
pub fn kind_of(id: EntityId) -> Option<Model> {
    let kinds = kinds_read(store());
    let here = kinds.iter().copied().find(|model| listed(store(), *model, id));
    here.or_else(|| kinds.into_iter().find(|model| held(*model, id)))
}

/// The relation `id`, whichever project made it: the project's, or one the page names wherever it
/// was made, as a notification about a relation of another project names it, which the reader
/// asking names as a lookup of a record of any kind does ([`look_up`]); meanwhile, one another
/// project made that touches a record whose relations a reader reads ([`relations_of`]).
pub fn relation(id: EntityId) -> Option<RelationView> {
    look_up(relation_records, id).or_else(|| member(store().relations_elsewhere.live().live(), id))
}

/// The task `id` as the page follows it, as the command line follows a dependency
/// (`fwd_core::project_graph::ProjectGraph::follow`): held, with its project, or not held by the
/// node; none while the page cannot tell yet.
pub fn followed_task(id: EntityId) -> Option<Followed<TaskView>> {
    match task(id) {
        Some((found, _)) => Some(Followed::Held { record: found.id(), project: whose(&found)?, found }),
        None => (answer_for(task_records, id) == Answer::NotHeld).then_some(Followed::NotHeld),
    }
}

/// What the page can say of `id`, which it looked up as a record of the kind `model` names and did
/// not find, or of every kind for none: loading, until the daemon has answered for it, then that
/// the node holds no such record. An id that a reader also asked the daemon about as one a record
/// may have had before ([`current`]) is loading until that read has answered too, and could not be
/// read where it failed: that the node holds no record by such an id does not say that it names
/// none. Read inside a closure, which then runs again when that changes. Of such an id's read it
/// hears only where a reader has named the id through [`current`] first: a closure that asks here
/// before any has is not run again when one does.
pub fn answer(id: EntityId, model: Option<Model>) -> Answer {
    if let Some(unanswered) = store().former_id_lookups.unanswered(id) {
        return unanswered;
    }
    let of = |model| match model {
        Model::Task => answer_for(task_records, id),
        Model::Decision => answer_for(decision_records, id),
        Model::Message => answer_for(message_records, id),
        Model::Scope => answer_for(scope_records, id),
        Model::Anchor => answer_for(anchor_records, id),
        Model::Principal => answer_for(principal_records, id),
    };
    match model {
        Some(model) => of(model),
        // Not held only when no read of any kind holds it; every kind is asked at once.
        None => {
            let answers: Vec<Answer> = kinds_read(store()).into_iter().map(of).collect();
            answers.into_iter().find(|a| *a != Answer::NotHeld).unwrap_or(Answer::NotHeld)
        }
    }
}

/// Why the page could not read `id`, a record of the kind `model` names that it does not hold; none for
/// one it holds, one on its way and one there is none of. Read inside a closure, which then runs again
/// when that changes.
pub fn read_failure(id: EntityId, model: Model) -> Option<String> {
    if held(model, id) {
        return None;
    }
    failure(answer(id, Some(model)))
}

/// Why one of the standing queries did not load, so that what the page draws from it is not all there
/// is. On the daemon's page a query that failed is not made again while the page lives; on a server's it
/// is asked for again (`kept_query.rs`), and says nothing of a failure from then until it fails again.
pub fn standing_failure() -> Option<String> {
    let answers: [fn() -> Answer; 8] = [
        tasks_answer,
        relations_answer,
        scopes_answer,
        principals_answer,
        messages_answer,
        decisions_answer,
        anchors_answer,
        migrated_answer,
    ];
    answers.into_iter().find_map(|answer| failure(answer()))
}

fn failure(answer: Answer) -> Option<String> {
    match answer {
        Answer::Failed(why) => Some(why),
        Answer::Waiting | Answer::NotHeld => None,
    }
}

/// The project that a note above a record has named, provided as a context to the views beneath that
/// note: [`named`] leaves it unsaid there, and says every other, the page's own among them. It decides
/// what is said alone. What may be changed from the page is asked of [`is_this_projects`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProjectSaidAbove(pub EntityId);

/// Whose record `view` is: the project's, or another project's; none while the page has not read that
/// project yet. Read inside a closure, which then runs again when it has.
pub fn whose<V: InProjectView>(view: &V) -> Option<Whose> {
    project_whose(view.project_id().ok()?, store().here, project_record)
}

/// The record of `project`, one of the node's, once the page has read it.
fn project_record(project: EntityId) -> Option<ProjectRecord> {
    member(&store().projects, project).and_then(|p| ProjectRecord::of(&p).ok())
}

/// Whose record one naming `project` is, to a reader of the project whose record is `here`: that
/// project's, or the project `named` gives, none while it gives none.
fn project_whose(
    project: EntityId,
    here: EntityId,
    named: impl FnOnce(EntityId) -> Option<ProjectRecord>,
) -> Option<Whose> {
    if project == here {
        Some(Whose::This)
    } else {
        named(project).map(Whose::Other)
    }
}

/// Whether `record` is one of the project the page shows. The page can always tell of its own records; a
/// record of another project is never one, whether or not the page has read that project yet.
pub fn is_this_projects<R: RecordViews>(record: &R) -> bool {
    whose(record.own()) == Some(Whose::This)
}

/// The project `view`'s record is in, when that is another than the page's: where a link to it
/// leads.
pub fn elsewhere<V: InProjectView>(view: &V) -> Option<ProjectRecord> {
    match whose(view)? {
        Whose::This => None,
        Whose::Other(project) => Some(project),
    }
}

/// `name`, which names `view`'s record, as the page shows it: with its project's name after it when
/// it is another project's (`fwd_core::ops::in_project`: "Ship the connector in beta"), since a
/// title, a handle or a number names something else there. Another than the page's, or, beneath a note
/// that names a project, than that one ([`ProjectSaidAbove`]). Read inside a closure of a view.
pub fn named<V: InProjectView>(name: String, view: &V) -> String {
    let unsaid = use_context::<ProjectSaidAbove>().map_or(store().here, |said| said.0);
    in_project(name, view.project_id().ok(), unsaid, project_record)
}

/// `name`, of a record of `project`, as [`named`] shows it where `unsaid` is the project that is not
/// named: `read` gives the record of any other, and while it gives none, the name says that it is
/// another project's.
fn in_project(
    name: String,
    project: Option<EntityId>,
    unsaid: EntityId,
    read: impl FnOnce(EntityId) -> Option<ProjectRecord>,
) -> String {
    match project.and_then(|project| project_whose(project, unsaid, read)) {
        Some(whose) => ops::in_project(name, &whose),
        None => format!("{name} in another project"),
    }
}

/// How the page names `id`, a record of the kind `model` names (of any kind for none) that it does
/// not hold: the start of its id alone while the daemon has not answered for it, and where a read
/// of it failed; then, once the daemon has answered that the node holds no such record, the start
/// of its id and that it cannot be followed here (`fwd_core::ops::not_followed`), as the command
/// line names it.
pub fn unheld(id: EntityId, model: Option<Model>) -> String {
    match answer(id, model) {
        Answer::NotHeld => ops::not_followed(&id.to_base64()),
        Answer::Waiting | Answer::Failed(_) => crate::fmt::short(id),
    }
}

/// The relations from or to `id`, those its project made and those another project made, in the
/// order each query holds them: read inside a closure, which then runs again when one of them
/// arrives or leaves, and, through the fields the closure reads, when one of them changes. The
/// relations made elsewhere are read for as long as the reader reads them, once the daemon has
/// answered the standing queries.
pub fn relations_of(id: EntityId) -> Vec<RelationView> {
    if standing_loaded() {
        name(|store| &store.relations_elsewhere, id);
    }
    held_relations(id)
}

/// The relations from the task `id`: those its project made. The standing query holds them for a
/// task of the project, whose relations no other project makes (a command on a record runs in the
/// record's project); for a task of another project they are read as [`relations_of`] reads them.
pub fn relations_from(task: EntityId) -> Vec<RelationView> {
    let ours = member(&store().tasks.listed, task).is_some();
    let at = if ours { held_relations(task) } else { relations_of(task) };
    at.into_iter().filter(|r| r.from_id().ok() == Some(task)).collect()
}

/// The relations at `id` the store holds now, from either query.
fn held_relations(id: EntityId) -> Vec<RelationView> {
    let store = store();
    let ids = store.ends.of(id);
    let elsewhere = store.relations_elsewhere.live().live();
    untrack(|| {
        ids.into_iter()
            .filter_map(|r| store.relations.listed.resultset().by_id(&r).or_else(|| elsewhere.resultset().by_id(&r)))
            .collect()
    })
}
/// The principal `name` names among the page's principals, active or not, read as every typed name
/// is (`fwd_core::naming::resolve`: its name, or its id, an id it had before it was renumbered,
/// among `former`, counting as its id): none while no principal has it, and a sentence listing them
/// when two or more share it, each with the scopes its work is in (docs/design/agents-and-inbox.md,
/// "A principal's name").
pub fn principal_named(name: &str, former: &FormerIds) -> Result<Option<PrincipalView>, String> {
    let principals = principals();
    match naming::resolve(&principals, name, None, former) {
        Named::One(p) => Ok(Some(p.clone())),
        Named::NoOne => Ok(None),
        Named::Shared(several) => Err(refusal(name, &several, false)),
        Named::Started(several) => Err(refusal(name, &several, true)),
    }
}

/// What `name` names among the page's principals whatever ids they had before they were
/// renumbered, of which the page holds none (`fwd_core::naming::settled`): the principal that has
/// the name or whose whole id it is, or the sentence that refuses a name two or more share. None
/// where the daemon decides: for a name no principal has by its name or by its whole id, the start
/// of an id among them, which waits for the project's former ids, and for one a single principal
/// has among a list that may lack others ([`settled_among`]).
pub fn principal_settled(name: &str) -> Option<Result<EntityId, String>> {
    let principals = principals();
    let named = match naming::settled(&principals, name, None)? {
        Settled::One(p) => Ok(p.id()),
        Settled::Shared(several) => Err(refusal(name, &several, false)),
    };
    settled_among(named, principals_answer())
}

/// What the page's list of principals settles of a name that names `named` in it, where the page can
/// say `list` of a principal the list does not hold ([`principals_answer`]): its one holder only once
/// the daemon has answered for the list. Principals arrive in batches, and until then, as for good
/// where the list did not load, another that shares the name may be missing. A name the list shows as
/// shared is refused at once, since no arrival makes it one principal's.
fn settled_among(named: Result<EntityId, String>, list: Answer) -> Option<Result<EntityId, String>> {
    match named {
        Ok(_) if list != Answer::NotHeld => None,
        named => Some(named),
    }
}

/// The sentence that refuses `name`, which the `several` principals share, or whose ids it starts
/// (`started`), each listed with the scopes its work is in, from the page's standing queries.
fn refusal(name: &str, several: &[&PrincipalView], started: bool) -> String {
    let held = Held::now();
    naming::refusal(name, several, started, |id| held.scope_titles_of(id))
}

/// The project's former ids that a name typed for a principal may be, by which
/// [`principal_named`] then reads the name: those that start with it, asked of the daemon when no
/// principal the page holds has it as its name or its whole id and it may be an id, by the
/// condition a command reads them on (`fwd_core::naming::former_id_start`), and none otherwise. For
/// the task an event's callback starts, where the page can wait for the daemon.
pub async fn former_ids_for_principal_named(name: &str) -> Result<FormerIds, ankurah::error::RetrievalError> {
    let principals = principals();
    own_former_ids_starting(naming::former_id_start(&principals, name, None).as_slice()).await
}

/// The handle of principal `id` while no other principal of the project has it, which is when the
/// handle, typed, names that principal; none for a handle two or more share, or a principal the
/// page does not hold.
pub fn unique_handle(id: EntityId) -> Option<String> {
    let principals = principals();
    let handle = principals.iter().find(|p| p.id() == id)?.handle().ok()?;
    (naming::by_name(&principals, &handle, None).len() == 1).then_some(handle)
}

/// The titles of the scopes principal `id`'s work is in, the most recent first, from the page's
/// standing queries (`fwd_core::naming::scopes_of`): what tells apart principals sharing a name.
pub fn scope_titles_of(id: EntityId) -> Vec<String> {
    Held::now().scope_titles_of(id)
}

/// The standing queries a principal's scopes are read from, taken once for as many principals as
/// a list asks about.
struct Held {
    tasks: Vec<(TaskView, TaskParts)>,
    relations: Vec<RelationView>,
    scopes: Vec<(ScopeView, TitleView)>,
    messages: Vec<(PlacementView, MessageParts)>,
    migrated: Vec<MigratedMessage>,
}

impl Held {
    fn now() -> Held {
        Held {
            tasks: tasks(),
            relations: relations(),
            scopes: scopes(),
            messages: messages_once_marks_are_read(migrated_answer(), messages),
            migrated: migrated_messages(store()).get(),
        }
    }

    fn scope_titles_of(&self, id: EntityId) -> Vec<String> {
        let work = Work {
            tasks: &self.tasks,
            relations: &self.relations,
            scopes: &self.scopes,
            messages: &self.messages,
            migrated: &self.migrated,
        };
        naming::scope_titles(&naming::scopes_of(id, &work), &self.scopes)
    }
}

/// The `messages` a principal's scopes may be read from, by what the page can say of a message it
/// holds no migration's mark for (`marks`, [`migrated_answer`]): all of them once the daemon has
/// answered for the marks, by which `naming::scopes_of` then leaves out those a migration made, and
/// none until then or where the marks could not be read. A message a migration made looks like any
/// other without its mark, and would give the author it names, who may never have written it, a scope
/// to be told apart by. Tasks and scopes carry no such mark, and count meanwhile.
fn messages_once_marks_are_read<M>(marks: Answer, messages: impl FnOnce() -> Vec<M>) -> Vec<M> {
    match marks {
        Answer::NotHeld => messages(),
        Answer::Waiting | Answer::Failed(_) => Vec::new(),
    }
}

/// One heading of a principal picker (the header's `as`, the Ask box's recipient, a task's
/// assignee, the Inbox's and the Questions page's selector of whose they show).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub label: &'static str,
    /// Each member's id and what its option says (its handle, with the scopes its work is in beside
    /// a handle two or more principals share: `fwd_core::naming::option_texts`), by handle.
    pub members: Vec<(EntityId, String)>,
}

/// The headings, in the order the pickers list them: people, then agents by the role each selected
/// (the leads, one per session that coordinates the project's work; the triage agents, one per
/// scope and one that serves a small project whole; the implementers; the reviewers), then agents
/// with no role, which a graph from before the fixed roles can hold, and last the dormant agents,
/// whatever their role (docs/design/web-ui.md, "Who acts").
const GROUPS: [&str; 7] = ["people", "leads", "triage", "implementers", "reviewers", "agents", DORMANT];

/// The heading of the agents that have written nothing for twelve hours, below every other, so
/// that the users left behind by finished agents do not crowd out the agents at work, while each
/// stays choosable (docs/DECISIONS.md, D123; `fwd_core::dormancy`).
const DORMANT: &str = "dormant";

/// The heading of a principal's role. An agent's role is a default, not a rule
/// (docs/design/data-model.md, "Rights"), so this sorts the pickers and decides nothing else.
fn role_heading(p: &PrincipalView) -> &'static str {
    match (p.kind().ok(), fwd_core::ops::role_of(p)) {
        (Some(PrincipalKind::Human), _) => "people",
        (_, Some(AgentRole::Lead)) => "leads",
        (_, Some(AgentRole::Triage)) => "triage",
        (_, Some(AgentRole::Implementer)) => "implementers",
        (_, Some(AgentRole::Reviewer)) => "reviewers",
        (_, None) => "agents",
    }
}

/// Where a heading comes among [`GROUPS`], which orders the dormant agents by their roles as the
/// headings order the others.
fn rank(heading: &str) -> usize {
    GROUPS.iter().position(|g| *g == heading).unwrap_or(GROUPS.len())
}

/// One principal as a picker lists it: its id, the heading it goes under, the place of its role's
/// heading ([`rank`]), its handle and what its option says.
struct Listed {
    id: EntityId,
    heading: &'static str,
    role: usize,
    handle: String,
    text: String,
}

/// `listed` under their headings, in the order of [`GROUPS`], with the empty headings left out;
/// under each, by role, which orders the dormant agents as the headings above order the others,
/// then by handle, then by what the options say.
fn grouped(mut listed: Vec<Listed>) -> Vec<Group> {
    listed.sort_by(|a, b| (a.role, &a.handle, &a.text).cmp(&(b.role, &b.handle, &b.text)));
    let mut groups: Vec<Group> = GROUPS.iter().map(|label| Group { label, members: Vec::new() }).collect();
    for one in listed {
        if let Some(group) = groups.iter_mut().find(|g| g.label == one.heading) {
            group.members.push((one.id, one.text));
        }
    }
    groups.retain(|g| !g.members.is_empty());
    groups
}

/// An option's `text` with its words in brackets after it: `role` for a dormant agent, which is
/// listed under no heading of its role, then `serving` for a triage agent, what it serves
/// ("impl-alice (implementer)", "triage-repl (triage, serving Replication)", "triage-repl (serving
/// Replication)").
fn with_words(text: String, role: Option<String>, serving: Option<String>) -> String {
    let words: Vec<String> = role.into_iter().chain(serving).collect();
    if words.is_empty() {
        text
    } else {
        format!("{text} ({})", words.join(", "))
    }
}

/// The principals that belong to the project the page shows, grouped for a picker; empty headings
/// are left out. A graph holds every principal that ever ran a command in the project, a session
/// that only read it included, and a picker offers only those that belong (docs/DECISIONS.md,
/// D106; `fwd_core::ops::belongs`). `keep` is listed whether or not it belongs, so a picker never
/// shows another principal than the one it holds: the one the page acts as, and the one whose
/// questions the page shows. A handle two or more principals of the project share, whether or not
/// the others are offered, carries the scopes each one's work is in, so that the options can be
/// told apart (docs/DECISIONS.md, D107; `fwd_core::naming::shows_scopes`). An agent dormant
/// by the page's clock as it draws the picker goes under the last heading, "dormant", with its role
/// beside its name (docs/DECISIONS.md, D123).
pub fn principal_groups(keep: Option<EntityId>) -> Vec<Group> {
    let all = principals();
    let listed: Vec<&PrincipalView> =
        all.iter().filter(|p| fwd_core::ops::belongs(p) || Some(p.id()) == keep).collect();
    let shown: Vec<(&PrincipalView, String, bool)> = listed
        .iter()
        .map(|p| {
            let handle = p.handle().unwrap_or_default();
            let shows = naming::shows_scopes(&all, &handle);
            (*p, handle, shows)
        })
        .collect();
    // The work behind the scopes, read once, and only when some name is shared.
    let held = shown.iter().any(|(_, _, shows)| *shows).then(Held::now);
    let offered: Vec<naming::Offered> = shown
        .into_iter()
        .map(|(p, handle, shows)| {
            let scopes = held.as_ref().filter(|_| shows).map(|held| held.scope_titles_of(p.id()));
            (p.id(), handle, scopes)
        })
        .collect();
    let texts = naming::option_texts(&offered);
    let now = fwd_core::now_ms();
    let entries: Vec<Listed> = texts
        .into_iter()
        .zip(&listed)
        .zip(offered)
        .map(|((text, p), (id, handle, _))| {
            let role = role_heading(p);
            let dormant = dormancy::is_dormant(p, now);
            // A dormant agent's option names its role, which no heading says, and a triage agent's
            // says what it serves, so that whoever asks one by name, or reads its questions, sees
            // which scopes it answers first for (docs/DECISIONS.md, D122).
            let text = with_words(text, dormant.then(|| naming::what(p)), serving_words(p));
            Listed { id, heading: if dormant { DORMANT } else { role }, role: rank(role), handle, text }
        })
        .collect();
    grouped(entries)
}

/// What a triage agent's option in a picker says it serves, as `fwd principal list` says it:
/// "serving Replication", "serving Replication and the whole project", "serving nothing"; none for
/// any other principal.
fn serving_words(p: &PrincipalView) -> Option<String> {
    if fwd_core::ops::role_of(p) != Some(AgentRole::Triage) {
        return None;
    }
    let serving = fwd_core::ops::Serving::of(p);
    let mut served: Vec<String> = serving.scopes.iter().map(|s| scope_label(*s)).collect();
    if serving.project_wide {
        served.push("the whole project".to_string());
    }
    Some(match served.split_last() {
        None => "serving nothing".to_string(),
        Some((last, [])) => format!("serving {last}"),
        Some((last, rest)) => format!("serving {} and {last}", rest.join(", ")),
    })
}

/// The triage agent that answers first for the questions asked of `scope`, or of no scope when it
/// is none, chosen as the routing service chooses it (`fwd_core::ops::front_line`): the scope's own,
/// else the one that serves the whole project; none while neither exists, when such a question
/// waits on every Questions page (docs/DECISIONS.md, D122).
pub fn front_line(scope: Option<EntityId>) -> Option<EntityId> {
    fwd_core::ops::front_line(&principals(), scope).map(|f| f.agent)
}

/// A principal's handle, with its project's name after it when the principal is another project's
/// ("alice in beta"); a short id while the principal has not arrived, and that it cannot be
/// followed here once the daemon has answered that the node holds no such principal.
pub fn handle_of(id: EntityId) -> String {
    match principal(id) {
        Some(p) => named(p.handle().unwrap_or_default(), &p),
        None => unheld(id, Some(Model::Principal)),
    }
}

/// The handle of `author`, who wrote `record`, beside the record's name where that names the
/// record's own project ([`named`]): the author's project is named only when it is neither the
/// page's nor the record's, which the record's name tells already ("alice “ship it” in beta", not
/// "alice in beta “ship it” in beta"); otherwise as [`handle_of`] names a principal.
pub fn handle_beside<V: InProjectView>(author: EntityId, record: &V) -> String {
    match principal(author) {
        Some(p) if p.project_id().is_ok_and(|theirs| record.project_id().is_ok_and(|its| its == theirs)) => {
            p.handle().unwrap_or_default()
        }
        _ => handle_of(author),
    }
}

/// The scope a task is worked in, named for a list: its name, with its project's name after it when
/// it is another project's, or the start of its id while the page does not hold it. Until 2026-09-29
/// its owner's handle followed the name; a scope has no owner now (docs/DECISIONS.md, D108, "A scope
/// has no owner: scopes are not assigned to principals").
pub fn scope_label(scope: EntityId) -> String {
    match self::scope(scope) {
        Some((s, title)) => named(title.title().unwrap_or_default(), &s),
        None => unheld(scope, Some(Model::Scope)),
    }
}

/// A task's title as the page names it where it shows again: with its project's name after it
/// when it is another project's; the start of its id while the page does not hold it, or with
/// the words that it cannot be followed here.
pub fn task_title(id: EntityId) -> String {
    match task(id) {
        Some((t, (title, ..))) => named(title.title().unwrap_or_default(), &t),
        None => unheld(id, Some(Model::Task)),
    }
}

/// The scopes a task is worked in, any number of them (docs/DECISIONS.md, D136, "A task may be
/// worked in several scopes", 2026-10-03), read from `relations`, the page's or the task's own, in
/// the order the command line lists them (`fwd_core::ops::scopes_in`): the targets of its accepted
/// `worked_in` relations. Until 2026-10-03 the page read the first of them alone, a task having
/// one scope.
pub fn task_scopes(task: EntityId, relations: &[RelationView]) -> Vec<EntityId> {
    fwd_core::ops::scopes_in(task, relations)
}

/// The scopes one task is worked in ([`task_scopes`]), its relations looked up by its id rather than
/// among a copy of every relation: read inside a closure, which runs again when one arrives, leaves
/// or changes.
pub fn scopes_of_task(task: EntityId) -> Vec<EntityId> {
    task_scopes(task, &relations_from(task))
}

/// The same three-valued answer the CLI gives (`fwd_core::ops::readiness`), each dependency
/// followed wherever it leads and looked up by id: a finished task of another project counts as
/// finished, an unfinished one blocks and is named with its project, and one the node does not hold
/// blocks as one that cannot be followed here. Read inside a closure, which runs again when a
/// dependency or its status changes.
pub fn readiness(task: &TaskView) -> Readiness {
    rules::readiness(&snapshot(task), &dependencies(task.id()), clock::present())
}

/// Whether nothing holds `task` up, as far as the page can tell (`fwd_core::rules::nothing_holds_up`).
pub fn nothing_holds_up(task: &TaskView) -> bool {
    rules::nothing_holds_up(&snapshot(task), &dependencies(task.id()), clock::present())
}

/// What the rules read of `task` itself.
fn snapshot(task: &TaskView) -> TaskSnapshot {
    TaskSnapshot {
        id: task.id(),
        status: task.status().unwrap_or(TaskStatus::Proposed),
        not_before: task.not_before().unwrap_or(None),
    }
}

/// The accepted `depends_on` targets of the task `id`, each as readiness weighs it.
pub fn dependencies(id: EntityId) -> Vec<rules::Dependency> {
    relations_from(id)
        .iter()
        .filter(|r| r.kind().ok() == Some(RelationKind::DependsOn) && r.status().ok() == Some(RelationStatus::Accepted))
        .filter_map(|r| r.to_id().ok())
        .map(|to| dependency(to, followed_task(to).map(status_of)))
        .collect()
}

/// What readiness weighs of a followed task: its status, which a fault can leave unread.
fn status_of(followed: Followed<TaskView>) -> Followed<Option<TaskStatus>> {
    match followed {
        Followed::Held { record, project, found } => Followed::Held { record, project, found: found.status().ok() },
        Followed::NotHeld => Followed::NotHeld,
    }
}

/// The dependency on `to` as readiness weighs it, from what the page holds of it (`found`, none
/// while it cannot tell yet): a task of the project with its status, a task of another project with
/// that project's name and its status, and one the node does not hold, which cannot be followed
/// here. Until the page can tell, or while a status cannot be read, it is unknown, which a known
/// blocker outweighs (`fwd_core::rules::readiness`).
fn dependency(to: EntityId, found: Option<Followed<Option<TaskStatus>>>) -> rules::Dependency {
    match found {
        None => rules::Dependency::Here(to, None),
        Some(Followed::NotHeld) => rules::Dependency::NotHeld(to),
        Some(Followed::Held { record, project: Whose::This, found }) => rules::Dependency::Here(record, found),
        Some(Followed::Held { record, project: Whose::Other(p), found: Some(status) }) => {
            rules::Dependency::Elsewhere { task: record, project: p.name, status }
        }
        Some(Followed::Held { record, found: None, .. }) => rules::Dependency::Here(record, None),
    }
}

pub fn message_count(task: EntityId, messages: &[(PlacementView, MessageParts)]) -> usize {
    let on_it = |(_, (_, _, routing)): &&(PlacementView, MessageParts)| {
        routing.task().ok().flatten().and_then(|r| r.id().ok()) == Some(task)
    };
    messages.iter().filter(on_it).count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use leptos::prelude::ArcMemo;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn id(n: u8) -> EntityId {
        EntityId::from_bytes([n; 32])
    }

    /// A reader of what `read` returns, counting how many times it has run.
    fn reader<T: PartialEq + Send + Sync + 'static>(
        read: impl Fn() -> T + Send + Sync + 'static,
    ) -> (ArcMemo<T>, Arc<AtomicUsize>) {
        let runs = Arc::new(AtomicUsize::new(0));
        let counted = runs.clone();
        let memo = ArcMemo::new(move |_| {
            counted.fetch_add(1, Ordering::SeqCst);
            read()
        });
        (memo, runs)
    }

    fn beta() -> ProjectRecord {
        ProjectRecord { record: id(20), uuid: uuid::Uuid::nil(), name: "beta".into() }
    }

    #[test]
    fn a_record_is_the_pages_own_or_another_projects_by_the_project_it_names() {
        let (here, there) = (id(10), id(20));
        assert_eq!(project_whose(here, here, |_| panic!("the page's own project is not looked up")), Some(Whose::This));
        assert_eq!(project_whose(there, here, |p| (p == there).then(beta)), Some(Whose::Other(beta())));
        assert_eq!(project_whose(there, here, |_| None), None, "not yet: the project has not been read");
    }

    /// On a page of alpha, beside beta and gamma: with no note above, a thing of alpha says its name alone
    /// and every other its project. Beneath a note that names beta, a thing of beta says its name alone,
    /// and alpha's say theirs as gamma's do.
    #[test]
    fn a_name_says_every_project_but_the_pages_or_the_one_a_note_above_has_named() {
        let (alpha, beta, gamma) = (id(10), id(20), id(30));
        let read = |project| {
            let name =
                [(alpha, "alpha"), (beta, "beta"), (gamma, "gamma")].into_iter().find(|(id, _)| *id == project)?;
            Some(ProjectRecord { record: project, uuid: uuid::Uuid::nil(), name: name.1.into() })
        };
        let says = |project, unsaid| in_project("Ship the connector".into(), Some(project), unsaid, read);
        let names = [alpha, beta, gamma].map(|project| says(project, alpha));
        assert_eq!(names, ["Ship the connector", "Ship the connector in beta", "Ship the connector in gamma"]);
        let names = [alpha, beta, gamma].map(|project| says(project, beta));
        assert_eq!(names, ["Ship the connector in alpha", "Ship the connector", "Ship the connector in gamma"]);
    }

    #[test]
    fn a_name_is_another_projects_while_the_page_cannot_tell_which() {
        let says = |project| in_project("Ship the connector".into(), project, id(10), |_| None);
        assert_eq!(says(Some(id(20))), "Ship the connector in another project", "never as its own");
        assert_eq!(says(None), "Ship the connector in another project", "a record whose project cannot be read");
        assert_eq!(says(Some(id(10))), "Ship the connector", "the project not named is not looked up");
    }

    #[test]
    fn a_name_is_its_one_holders_only_once_the_list_of_principals_has_loaded() {
        let shared = || Err("2 principals of this project are named `impl`".to_string());
        for list in [Answer::Waiting, Answer::Failed("the daemon is away".into())] {
            assert_eq!(settled_among(Ok(id(1)), list.clone()), None, "{list:?}: another may share it");
            assert_eq!(settled_among(shared(), list.clone()), Some(shared()), "{list:?}");
        }
        assert_eq!(settled_among(Ok(id(1)), Answer::NotHeld), Some(Ok(id(1))));
        assert_eq!(settled_among(shared(), Answer::NotHeld), Some(shared()));
    }

    #[test]
    fn messages_are_handed_on_only_once_the_marks_of_a_migration_have_loaded() {
        let held = || vec!["a comment carried over", "a comment"];
        for marks in [Answer::Waiting, Answer::Failed("the daemon is away".into())] {
            let handed_on = messages_once_marks_are_read(marks.clone(), held);
            assert!(handed_on.is_empty(), "{marks:?}: any of {handed_on:?} may be a migration's");
        }
        assert_eq!(messages_once_marks_are_read(Answer::NotHeld, held), held(), "the marks go on beside them");
    }

    /// The readiness of an open task with these dependencies, as the page weighs each one it found.
    fn ready_with(found: Vec<(EntityId, Option<Followed<Option<TaskStatus>>>)>) -> Readiness {
        let task = TaskSnapshot { id: id(1), status: TaskStatus::Open, not_before: None };
        let deps: Vec<rules::Dependency> = found.into_iter().map(|(to, found)| dependency(to, found)).collect();
        rules::readiness(&task, &deps, 0)
    }

    #[test]
    fn a_dependency_of_another_project_gates_readiness_as_the_command_line_weighs_it() {
        use rules::{NotReadyReason, UnknownReason};
        let far = id(2);
        let there = |status| Some(Followed::Held { record: far, project: Whose::Other(beta()), found: Some(status) });
        assert_eq!(ready_with(vec![(far, there(TaskStatus::Done))]), Readiness::Ready, "done there counts as done");
        assert_eq!(
            ready_with(vec![(far, there(TaskStatus::InProgress))]),
            Readiness::NotReady(vec![NotReadyReason::BlockedByTaskIn { task: far, project: "beta".into() }]),
            "unfinished there blocks, named with its project"
        );
        assert_eq!(
            ready_with(vec![(far, Some(Followed::NotHeld))]),
            Readiness::NotReady(vec![NotReadyReason::DependencyNotHeld(far)]),
            "one the node does not hold blocks, as one that cannot be followed here"
        );
        let here = |status| Some(Followed::Held { record: id(3), project: Whose::This, found: Some(status) });
        assert_eq!(ready_with(vec![(id(3), here(TaskStatus::Done)), (far, there(TaskStatus::Done))]), Readiness::Ready);
        assert_eq!(
            ready_with(vec![(far, None)]),
            Readiness::Unknown(vec![UnknownReason::DependencyUnavailable(far)]),
            "until the daemon has answered for it, the page cannot tell"
        );
        assert_eq!(
            ready_with(vec![(far, None), (id(3), here(TaskStatus::Open))]),
            Readiness::NotReady(vec![NotReadyReason::BlockedBy(id(3))]),
            "a known blocker outweighs one the page cannot tell yet"
        );
    }

    #[test]
    fn a_later_open_naming_the_same_collections_in_another_order_is_admitted() {
        use Collection::{Messages, Principals, Scopes};
        let opened = OpenedWith::new(Tasks::Every, &[Scopes, Principals, Messages]);
        assert_eq!(opened.admit(&OpenedWith::new(Tasks::Every, &[Messages, Scopes, Principals])), Ok(()));
        assert_eq!(opened.admit(&OpenedWith::new(Tasks::Every, &[Scopes, Principals, Messages])), Ok(()));
    }

    #[test]
    fn a_later_open_naming_other_collections_is_refused() {
        use Collection::{Anchors, Messages, Principals, Scopes};
        let opened = OpenedWith::new(Tasks::Every, &[Scopes, Principals, Messages]);
        assert_eq!(
            opened.admit(&OpenedWith::new(Tasks::Every, &[Principals, Scopes])),
            Err("the store already reads {Scopes, Principals, Messages}, not {Scopes, Principals}".to_owned()),
            "one fewer"
        );
        assert!(
            opened.admit(&OpenedWith::new(Tasks::Every, &[Messages, Anchors, Scopes, Principals])).is_err(),
            "one more"
        );
    }

    #[cfg(feature = "wallboard")]
    #[test]
    fn a_later_open_selecting_other_tasks_is_refused() {
        use Collection::{Messages, Principals, Scopes};
        let opened = OpenedWith::new(Tasks::Every, &[Scopes, Principals, Messages]);
        assert_eq!(
            opened.admit(&OpenedWith::new(Tasks::Selected("status = 'open'".into()), &[Scopes, Principals, Messages])),
            Err("the task query already selects every task, not `status = 'open'`".to_owned()),
        );
    }

    #[test]
    fn a_change_set_says_which_entities_arrived_and_which_left() {
        assert_eq!(moved(&ItemChange::Initial { item: 1u8 }), Some(Moved::Arrived), "in the first answer");
        assert_eq!(moved(&ItemChange::Add { item: 2u8, events: vec![] }), Some(Moved::Arrived));
        assert_eq!(moved(&ItemChange::Remove { item: 3u8, events: vec![] }), Some(Moved::Left));
        assert_eq!(moved(&ItemChange::Update { item: 4u8, events: vec![] }), None, "a change to one that stays");
    }

    #[test]
    fn an_arrival_runs_again_only_the_readers_of_what_arrived() {
        let arrivals = Arrivals::default();
        let (one, runs) = reader({
            let arrivals = arrivals.clone();
            move || arrivals.track(id(1))
        });
        one.get();
        assert_eq!(runs.load(Ordering::SeqCst), 1);
        arrivals.fire(id(2));
        one.get();
        assert_eq!(runs.load(Ordering::SeqCst), 1, "another entity arrived: the reader of 1 does not run again");
        arrivals.fire(id(1));
        one.get();
        assert_eq!(runs.load(Ordering::SeqCst), 2, "1 arrived or left: its reader runs again");
    }

    /// A change's item is a read of a record through several views, whose record is the one that
    /// one of them names: here a pair of the record's id and its title.
    #[test]
    fn a_change_set_runs_again_the_readers_of_the_records_that_arrived_or_left_and_no_others() {
        type Read = (EntityId, &'static str);
        let arrivals = Arrivals::default();
        let looks_up = |n: u8| {
            let arrivals = arrivals.clone();
            reader(move || arrivals.track(id(n)))
        };
        let (one, two) = (looks_up(1), looks_up(2));
        let runs = || {
            one.0.get();
            two.0.get();
            (one.1.load(Ordering::SeqCst), two.1.load(Ordering::SeqCst))
        };
        let hear = |changes: &[ItemChange<Read>]| arrivals.run_readers_of(changes, |read| read.0);
        assert_eq!(runs(), (1, 1));

        hear(&[ItemChange::Initial { item: (id(3), "Name it") }, ItemChange::Initial { item: (id(1), "Ship it") }]);
        assert_eq!(runs(), (2, 1), "1 came in the first answer, after one no reader looked up");
        hear(&[ItemChange::Update { item: (id(1), "Ship them"), events: vec![] }]);
        assert_eq!(runs(), (2, 1), "1 changed and stays: its readers follow the fields they read");
        // One set names a record no reader looked up, then that 2 arrived and that 1 left.
        hear(&[
            ItemChange::Add { item: (id(4), "Sign it"), events: vec![] },
            ItemChange::Add { item: (id(2), "Test it"), events: vec![] },
            ItemChange::Remove { item: (id(1), "Ship them"), events: vec![] },
        ]);
        assert!(!lock(&arrivals.0).contains_key(&id(1)), "1 left: its trigger is forgotten");
        assert_eq!(runs(), (3, 2), "and the readers of both ran again");
    }

    #[test]
    fn the_relations_at_an_entity_follow_their_arrivals_in_the_querys_order() {
        use RelationRead::Project;
        let ends = Ends::default();
        let (task, other) = (id(1), id(9));
        let (at_task, runs) = reader({
            let ends = ends.clone();
            move || ends.of(task)
        });
        assert_eq!(at_task.get(), Vec::<EntityId>::new());
        ends.place(task, id(4), Project, true);
        ends.place(task, id(2), Project, true);
        ends.place(task, id(2), Project, true);
        assert_eq!(at_task.get(), vec![id(2), id(4)], "by id, as the query holds them, each once");
        let before = runs.load(Ordering::SeqCst);
        ends.place(other, id(3), Project, true);
        ends.place(task, id(5), Project, false);
        at_task.get();
        assert_eq!(runs.load(Ordering::SeqCst), before, "another entity's relation, or one it never had, runs nothing");
        ends.place(task, id(4), Project, false);
        assert_eq!(at_task.get(), vec![id(2)]);
        assert_eq!(ends.of(other), vec![id(3)]);
        // An entity left with no relation leaves no entry, and taking away one it never had makes
        // none.
        ends.place(task, id(2), Project, false);
        assert_eq!(at_task.get(), Vec::<EntityId>::new());
        ends.place(id(7), id(8), Project, false);
        let held: Vec<EntityId> = lock(&ends.by_entity).keys().copied().collect();
        assert_eq!(held, vec![other]);
    }

    /// A relation whose project changes leaves the project's read and arrives in the read of those
    /// made elsewhere, or the other way round, and the two say so in either order. When the read
    /// it arrives in says so first, it stays at its ends throughout and their readers do not run
    /// again; when the read it leaves says so first, no read holds it until the other says it
    /// arrived, and it is away from its ends meanwhile. One that both reads hold stays while either
    /// does, and goes with the last.
    #[test]
    fn a_relation_stays_at_its_ends_while_either_read_holds_it_whichever_says_so_first() {
        use RelationRead::{MadeElsewhere, Project};
        let ends = Ends::default();
        let (task, r) = (id(1), id(4));
        let (at_task, runs) = reader({
            let ends = ends.clone();
            move || ends.of(task)
        });
        ends.place(task, r, Project, true);
        assert_eq!(at_task.get(), vec![r]);
        // It arrives in the other read before it leaves the project's.
        let before = runs.load(Ordering::SeqCst);
        ends.place(task, r, MadeElsewhere, true);
        ends.place(task, r, Project, false);
        assert_eq!(at_task.get(), vec![r], "arrival, then departure");
        assert_eq!(runs.load(Ordering::SeqCst), before, "nothing at the task changed, so its reader did not run again");
        // It leaves the other read before it arrives back in the project's.
        ends.place(task, r, MadeElsewhere, false);
        assert_eq!(at_task.get(), Vec::<EntityId>::new(), "between the departure and the arrival no read holds it");
        ends.place(task, r, Project, true);
        assert_eq!(at_task.get(), vec![r], "departure, then arrival");
        // Held by both, it stays while either does.
        ends.place(task, r, MadeElsewhere, true);
        ends.place(task, r, Project, false);
        assert_eq!(at_task.get(), vec![r], "dropped by one of the two that held it");
        ends.place(task, r, MadeElsewhere, false);
        assert_eq!(at_task.get(), Vec::<EntityId>::new(), "dropped by both");
        assert!(lock(&ends.by_entity).is_empty(), "an entity left with no relation leaves no entry");
    }

    #[test]
    fn a_trigger_goes_when_its_entity_leaves_and_comes_back_with_a_reader_that_reads_it_again() {
        let arrivals = Arrivals::default();
        let held = |arrivals: &Arrivals| lock(&arrivals.0).len();
        let (one, runs) = reader({
            let arrivals = arrivals.clone();
            move || arrivals.track(id(1))
        });
        one.get();
        assert_eq!(held(&arrivals), 1);
        arrivals.forget(id(1));
        assert_eq!(held(&arrivals), 0, "its entity left");
        one.get();
        assert_eq!(runs.load(Ordering::SeqCst), 2, "its reader ran again");
        assert_eq!(held(&arrivals), 1, "and read it again");
        arrivals.forget(id(2));
        assert_eq!(held(&arrivals), 1, "an id no one read has nothing to drop");
    }

    /// Principal `n` as a picker lists it, under the heading of `role`, or under "dormant".
    fn listed(n: u8, role: &'static str, dormant: bool, handle: &str) -> Listed {
        Listed {
            id: EntityId::from_bytes([n; 32]),
            heading: if dormant { DORMANT } else { role },
            role: rank(role),
            handle: handle.into(),
            text: handle.into(),
        }
    }

    #[test]
    fn a_picker_lists_the_dormant_agents_last_under_a_heading_of_their_own_in_the_order_of_their_roles() {
        let groups = grouped(vec![
            listed(1, "implementers", true, "impl-alpha"),
            listed(2, "implementers", false, "impl-zed"),
            listed(3, "people", false, "dnorman"),
            listed(4, "leads", true, "lead-old"),
            listed(5, "implementers", false, "impl-beta"),
            listed(6, "reviewers", true, "a-reviewer"),
            listed(7, "triage", false, "triage-bot"),
        ]);
        let shown: Vec<(&str, Vec<&str>)> =
            groups.iter().map(|g| (g.label, g.members.iter().map(|(_, text)| text.as_str()).collect())).collect();
        assert_eq!(
            shown,
            vec![
                ("people", vec!["dnorman"]),
                ("triage", vec!["triage-bot"]),
                ("implementers", vec!["impl-beta", "impl-zed"]),
                ("dormant", vec!["lead-old", "impl-alpha", "a-reviewer"]),
            ],
            "the others under their roles by name, the dormant ones last, by role and then by name"
        );
        let awake = grouped(vec![listed(1, "implementers", false, "impl-a")]);
        assert!(awake.iter().all(|g| g.label != DORMANT), "no dormant heading while no agent is dormant");
    }

    #[test]
    fn a_dormant_agents_option_names_its_role_and_a_triage_agents_what_it_serves() {
        let words = |role: Option<&str>, serving: Option<&str>| {
            with_words("triage-repl".into(), role.map(String::from), serving.map(String::from))
        };
        assert_eq!(words(None, None), "triage-repl");
        assert_eq!(words(None, Some("serving Replication")), "triage-repl (serving Replication)");
        assert_eq!(words(Some("triage"), Some("serving Replication")), "triage-repl (triage, serving Replication)");
        assert_eq!(words(Some("implementer"), None), "triage-repl (implementer)");
    }
}
