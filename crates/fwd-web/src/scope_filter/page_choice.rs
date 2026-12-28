//! The scope choice of the page showing: the one it lists by, the one its links carry, the one it
//! keeps from route to route and the one it opens on.
//!
//! The choice belongs to the routes of the Questions, Tasks, Decisions and Graph pages, so it survives
//! choosing a task, a reload and the browser's back button: the header's select shows what the route
//! says, and choosing takes the page to its route with the new choice. The page also keeps the last
//! choice a route named for as long as it lives, so the choice follows the person from page to page
//! ([`follow`]): the nav's links carry it, and a route that names none (a link naming a task or a
//! ruling alone) takes it. While the page has none yet, a route that names none opens on the scope
//! [`start_on`] picks, by the task or the ruling the route names, once the page can tell which record
//! that is: an address written before the project's records were renumbered names it by the id it had
//! then. The scope such an address names is one of those ids too, so the page lists by the scope it
//! names now, and goes on asking which that is where the person leaves for a route that names none
//! before the page can tell ([`CurrentChoice`]).

use super::ScopeChoice;
use crate::followed::Answer;
use crate::route::{self, Route};
use crate::store::NamesNow;
use crate::{session, store};
use ankurah::EntityId;
use fwd_core::model::{ScopeStatus, TaskStatus};
use fwd_core::ops;
use fwd_core::project_graph::{RecordViews, Whose};
use leptos::prelude::*;
use std::sync::OnceLock;

/// The choice the four pages share, for as long as the page lives: the one the last of their
/// routes named, or the one the page picked to open on. None until one of them has shown. A scope is
/// kept by the id its route had until the page can tell which record that is, so that a page which
/// lists nothing by scope, come to meanwhile, waits for it too ([`CurrentChoice::of`]).
fn kept() -> ArcRwSignal<Option<ScopeChoice>> {
    static KEPT: OnceLock<ArcRwSignal<Option<ScopeChoice>>> = OnceLock::new();
    KEPT.get_or_init(|| ArcRwSignal::new(None)).clone()
}

/// The choice on the route showing, as far as the page can tell: the one the route names, else the one
/// the page keeps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CurrentChoice {
    /// The route names none, and the page keeps none.
    None,
    /// This one, a scope by the id it has now.
    Known(ScopeChoice),
    /// A scope, by this id, of which the page cannot tell yet which record it names.
    Waiting(EntityId),
    /// A scope, by this id, whose read failed. It is made again when the connection comes back.
    Failed(EntityId),
}

impl CurrentChoice {
    /// The choice `here` names, else `kept`, the page's own, `names_now` (`store::names_now`) saying
    /// which record the id of a scope names now. Nothing is in a scope by an id it had before it was
    /// renumbered, so a list kept by that id would say that no task matches. The page's own is asked
    /// about too, since the route that named it may have been left before the page could tell.
    fn of(here: &Route, kept: Option<ScopeChoice>, names_now: impl FnOnce(EntityId) -> NamesNow) -> CurrentChoice {
        match here.scope().or(kept) {
            None => CurrentChoice::None,
            Some(ScopeChoice::Scope(id)) => match names_now(id) {
                NamesNow::Record(scope) => CurrentChoice::Known(ScopeChoice::Scope(scope)),
                NamesNow::Waiting => CurrentChoice::Waiting(id),
                NamesNow::Failed => CurrentChoice::Failed(id),
            },
            Some(choice) => CurrentChoice::Known(choice),
        }
    }
}

/// The choice on `route`, the one the page shows, as it changes and as `kept`, the page's own, does
/// ([`CurrentChoice::of`]).
fn current_choice(
    route: ArcRwSignal<Route>,
    kept: RwSignal<Option<ScopeChoice>>,
    names_now: impl Fn(EntityId) -> NamesNow + Send + Sync + 'static,
) -> Memo<CurrentChoice> {
    Memo::new(move |_| route.with(|here| CurrentChoice::of(here, kept.get(), &names_now)))
}

/// What the page does with its choice when the route has changed ([`settle`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Settle {
    /// The route's page lists nothing by scope and the page has no choice: it goes on without one.
    Stay,
    /// This choice is the page's from now on: the one the route names, a scope by the id it has now, or
    /// by the route's while the page cannot tell which record that is; or, where the route's page lists
    /// nothing by scope, the one the page had.
    Take(ScopeChoice),
    /// The route names none: put the page's choice, this one, in it.
    FillIn(ScopeChoice),
    /// The route names none and the page has no choice yet: pick the one it opens on
    /// ([`start_on`]), once the daemon has answered, and put that in it.
    Pick,
    /// The id of this scope, the page's from now on, could not be read: the page lists by
    /// [`opening_scope`] meanwhile, since that read says nothing of the list, and does not keep that.
    ListForNow(ScopeChoice),
}

/// What the page does on the route `here`, its choice there being `current`.
fn settle(here: &Route, current: CurrentChoice) -> Settle {
    let Some(choice) = links_carry(current) else {
        return if here.filtered() { Settle::Pick } else { Settle::Stay };
    };
    if here.filtered() && here.scope().is_none() {
        Settle::FillIn(choice)
    } else if matches!(current, CurrentChoice::Failed(_)) {
        Settle::ListForNow(choice)
    } else {
        Settle::Take(choice)
    }
}

impl Settle {
    /// Has the page keep and list by what this step says, `kept` being its own choice and `for_now` the
    /// one it lists by only for now, and answers the choice to put in its route, if any. `start` says
    /// where the page starts once it can be asked ([`start_on`]), and `opening` is [`opening_scope`].
    #[must_use = "the choice is the caller's to put in the route"]
    fn apply(
        self,
        kept: RwSignal<Option<ScopeChoice>>,
        for_now: RwSignal<Option<ScopeChoice>>,
        start: impl FnOnce() -> Option<Start>,
        opening: impl FnOnce() -> ScopeChoice,
    ) -> Option<ScopeChoice> {
        let keep = |choice| {
            if kept.get_untracked() != Some(choice) {
                kept.set(Some(choice));
            }
        };
        match self {
            Settle::Stay => None,
            Settle::Take(choice) => {
                keep(choice);
                None
            }
            Settle::FillIn(choice) => Some(choice),
            Settle::Pick => start().and_then(|start| start.apply(kept, for_now)),
            Settle::ListForNow(choice) => {
                keep(choice);
                for_now.set(Some(opening()));
                None
            }
        }
    }
}

/// The choice the page lists by where its choice is `current`, none while it cannot tell: the
/// route's, or the page's own until the page has put it in a route that names none, so that a page
/// reached by such a route lists by it at once; and `for_now` where the read of an id failed, of that
/// scope, or of the task or decision the route names while the page has no choice yet, and where the
/// page has none because a list it would pick from did not load.
fn lists_by(current: CurrentChoice, for_now: Option<ScopeChoice>) -> Option<ScopeChoice> {
    match current {
        CurrentChoice::Known(choice) => Some(choice),
        CurrentChoice::Waiting(_) => None,
        CurrentChoice::Failed(_) | CurrentChoice::None => for_now,
    }
}

/// The choice a link to one of the four pages carries where the page's choice is `current`: the one the
/// page lists by ([`lists_by`]) where that is the route's or the page's own. One the page lists by only
/// for now is in no link, since the page a link leads to takes the choice its route names for its own.
/// Where the page cannot tell which scope it is, since the read of its id is under way or failed, a link
/// carries that scope by the id the page has for it, so that the next page waits for the same answer or
/// asks again: a link without it would lead to a page of another scope, and the form for a new task would
/// make the task there. Where there is none, a link carries none, and the next page picks.
fn links_carry(current: CurrentChoice) -> Option<ScopeChoice> {
    match current {
        CurrentChoice::Known(choice) => Some(choice),
        CurrentChoice::Waiting(scope) | CurrentChoice::Failed(scope) => Some(ScopeChoice::Scope(scope)),
        CurrentChoice::None => None,
    }
}

/// The scope choice as the page showing uses it ([`follow`]). The two differ only while the page
/// cannot tell which scope its choice is, and while it lists by a choice for now, where a read failed.
#[derive(Clone, Copy)]
pub struct PageScope {
    /// The choice the page lists by, which the header's select shows: none while the page has yet to
    /// pick the one it opens on, or cannot tell which scope its choice is.
    pub listed: Memo<Option<ScopeChoice>>,
    /// The choice a link to one of the four pages carries ([`links_carry`]).
    pub linked: Memo<Option<ScopeChoice>>,
}

impl PageScope {
    /// For the page's choice, `current`, and the one it lists by only for now, `for_now`: each
    /// changes as these do.
    fn of(current: Memo<CurrentChoice>, for_now: RwSignal<Option<ScopeChoice>>) -> PageScope {
        PageScope {
            listed: Memo::new(move |_| lists_by(current.get(), for_now.get())),
            linked: Memo::new(move |_| links_carry(current.get())),
        }
    }
}

/// Keeps the page's scope choice as the route changes, and answers the choice the page showing lists
/// by and the one its links carry ([`PageScope`]), on every page. A choice the route names is the
/// page's from then on. While the page cannot tell which scope it is, the page goes on asking on
/// whatever route the person comes to, until it can tell or a route names another ([`CurrentChoice`]).
/// A route of the four pages that names none takes the page's choice, which the page puts in it in
/// place of the route that named none, without a new step in the browser's history, so a reload and a
/// link copied from the address bar keep it; while the page has none yet, it picks the one it opens on
/// ([`start_on`]) once the daemon has answered the standing queries (their first answer, from the
/// browser's own storage, which starts empty, would say the project had no scopes) and for the id
/// the route names. Where the read of an id the page waits for failed, it lists by
/// [`opening_scope`], and keeps that nowhere, until the read is made again as the connection comes
/// back; and so where it would pick from a list of the project's that did not load
/// ([`FailedLists`]), until it has. Called once, by the shell.
pub fn follow(route: ArcRwSignal<Route>) -> PageScope {
    let kept = RwSignal::from(kept());
    // What the page lists by where a read its choice waits for failed ([`lists_by`]).
    let for_now = RwSignal::new(None::<ScopeChoice>);
    let current = current_choice(route.clone(), kept, store::names_now);
    Effect::new(move |_| {
        let here = route.get();
        let opening = || untrack(opening_scope);
        let start = || {
            store::standing_loaded().then(|| {
                // Read here and not within `scope_of` or `opening`, whose reads are untracked, so that
                // the page picks again once a list that failed has loaded.
                let failed = FailedLists::read();
                start_on(&here, store::names_now, failed, |named| untrack(|| scope_of(named)), opening)
            })
        };
        if let Some(choice) = settle(&here, current.get()).apply(kept, for_now, start, opening) {
            route::replace(here.with_scope(choice));
        }
    });
    PageScope::of(current, for_now)
}

/// The record a route names that has a say in the scope the page opens on. A question has none: it
/// is listed whatever the scope.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RouteRecord {
    Task(EntityId),
    Decision(EntityId),
}

impl RouteRecord {
    fn named_by(here: &Route) -> Option<RouteRecord> {
        match here {
            Route::Tasks { task, .. } | Route::Graph { task, .. } => task.map(RouteRecord::Task),
            Route::Decisions { decision, .. } => decision.map(RouteRecord::Decision),
            _ => None,
        }
    }

    fn id(self) -> EntityId {
        match self {
            RouteRecord::Task(id) | RouteRecord::Decision(id) => id,
        }
    }
}

/// Which of the project's lists that a page's opening choice is made from did not load
/// (`store::standing_loaded` counts a failure as an answer). A choice made without one of them may be
/// another than the page would have opened on, so the page lists by it only for now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct FailedLists {
    tasks: bool,
    scopes: bool,
    relations: bool,
    decisions: bool,
}

impl FailedLists {
    /// As the page's standing queries stand: read inside a closure, which then runs again when one of
    /// these fails or loads.
    fn read() -> FailedLists {
        let (tasks, scopes) = (store::tasks_answer(), store::scopes_answer());
        let (relations, decisions) = (store::relations_answer(), store::decisions_answer());
        FailedLists::of(&tasks, &scopes, &relations, &decisions)
    }

    /// Which of the lists failed, by what each one's query has answered (`store::tasks_answer` and its like).
    fn of(tasks: &Answer, scopes: &Answer, relations: &Answer, decisions: &Answer) -> FailedLists {
        let failed = |answer: &Answer| matches!(answer, Answer::Failed(_));
        FailedLists {
            tasks: failed(tasks),
            scopes: failed(scopes),
            relations: failed(relations),
            decisions: failed(decisions),
        }
    }

    /// Whether the page may open on another choice than [`opening_scope`] gives now once these have
    /// loaded, its route naming `named`: that choice is made from the tasks, the scopes and the
    /// relations, and a decision that says no scope may be one the page has yet to read.
    fn may_change_the_opening(self, named: Option<RouteRecord>) -> bool {
        self.tasks
            || self.scopes
            || self.relations
            || (self.decisions && matches!(named, Some(RouteRecord::Decision(_))))
    }
}

/// Where a page starts whose route names no choice, the page having none yet ([`start_on`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Start {
    /// The page cannot pick yet.
    Waits,
    /// The page lists by this choice and keeps it nowhere, so that it picks once it can.
    ForNow(ScopeChoice),
    /// The page opens on this choice, which is its own from then on.
    On(ScopeChoice),
}

impl Start {
    /// Has the page list by what this step says from now on ([`lists_by`]), `kept` being its own choice
    /// and `for_now` the one it lists by only for now, and answers the choice to put in its route, once
    /// it has one of its own. While it waits it lists by none, also where it listed by one for now
    /// before, as when the read that had failed is made again.
    #[must_use = "the choice is the caller's to put in the route"]
    fn apply(self, kept: RwSignal<Option<ScopeChoice>>, for_now: RwSignal<Option<ScopeChoice>>) -> Option<ScopeChoice> {
        let (own, meanwhile) = match self {
            Start::Waits => (None, None),
            Start::ForNow(choice) => (None, Some(choice)),
            Start::On(choice) => (Some(choice), None),
        };
        for_now.set(meanwhile);
        if own.is_some() {
            kept.set(own);
        }
        own
    }
}

/// The choice a page opens on when its route, `here`, names none and the page has none yet: that of
/// the task or the decision the route names (`scope_of`, [`scope_of`] on the page), and for a route
/// that names neither, or one that says nothing of a scope, `opening` ([`opening_scope`]).
///
/// The choice is made once, so it is made only from a route that names its record by the id the
/// record has now (`names_now`, `store::names_now`). It waits while the daemon has yet to answer
/// for the id, and where the id is one a record had before it was renumbered: the shell is putting
/// the route that names the record in place of this one. Where the read of the id failed, the list
/// shows by `opening` meanwhile, since that read says nothing of the list. So it does where a list
/// that `opening` is made from did not load (`failed`), unless the record the route names says its
/// scope all the same. A task says it by its relations, without which it seems to be worked in none; a
/// decision says it itself. A scope that a person chooses before then is in the route, and the page
/// takes it from there ([`settle`]).
fn start_on(
    here: &Route,
    names_now: impl FnOnce(EntityId) -> NamesNow,
    failed: FailedLists,
    scope_of: impl FnOnce(RouteRecord) -> Option<ScopeChoice>,
    opening: impl FnOnce() -> ScopeChoice,
) -> Start {
    let named = RouteRecord::named_by(here);
    let on_opening = if failed.may_change_the_opening(named) { Start::ForNow } else { Start::On };
    let Some(named) = named else { return on_opening(opening()) };
    match names_now(named.id()) {
        NamesNow::Record(now) if now == named.id() => {
            let scope = match named {
                RouteRecord::Task(_) if failed.relations => None,
                _ => scope_of(named),
            };
            scope.map_or_else(|| on_opening(opening()), Start::On)
        }
        NamesNow::Record(_) | NamesNow::Waiting => Start::Waits,
        NamesNow::Failed => Start::ForNow(opening()),
    }
}

/// The choice under which a page lists the record `named`: for a task the page holds, a scope it is
/// worked in, the first of them (`store::task_scopes`), or "no scope" when it is worked in none, so
/// that the Tasks page lists it and the Graph draws it; for a decision attached to a scope, that
/// scope, so that the Decisions page lists its line; and none for any other. None for a record of
/// another project too, which the page's panel may have read already: this page lists nothing by
/// its scopes, and one pinned to its project, as the VS Code webview is, stays on it.
fn scope_of(named: RouteRecord) -> Option<ScopeChoice> {
    match named {
        RouteRecord::Task(task) => store::task(task)
            .filter(is_this_projects)
            .map(|_| store::scopes_of_task(task).first().copied().map_or(ScopeChoice::NoScope, ScopeChoice::Scope)),
        RouteRecord::Decision(decision) => store::decision(decision)
            .filter(is_this_projects)
            .and_then(|(d, _)| ops::governs(&d).ok().flatten())
            .map(ScopeChoice::Scope),
    }
}

/// Whether `record` is one of the project the page shows.
fn is_this_projects<R: RecordViews>(record: &R) -> bool {
    store::whose(record.own()) == Some(Whose::This)
}

/// The choice a page opens on when neither its route nor what the route names says:
/// [`starting_scope`] of the scopes and tasks the page holds, for the principal it acts as: the
/// scopes their own tasks in progress are worked in, which a task on hold is not, each of a task's
/// scopes with when that task last changed.
fn opening_scope() -> ScopeChoice {
    let me = session::me();
    let working: Vec<(i64, EntityId)> = store::tasks()
        .iter()
        .map(|(t, _)| t)
        .filter(|t| me.is_some() && t.status().ok() == Some(TaskStatus::InProgress))
        .filter(|t| ops::assignee_of(t).ok().flatten() == me)
        .flat_map(|t| {
            let changed = t.updated().unwrap_or(0);
            store::scopes_of_task(t.id()).into_iter().map(move |scope| (changed, scope))
        })
        .collect();
    let scopes: Vec<ScopeFacts> = store::scopes()
        .iter()
        .map(|(s, _)| ScopeFacts {
            id: s.id(),
            active: s.status().ok() == Some(ScopeStatus::Active),
            started: s.started().ok().flatten(),
        })
        .collect();
    starting_scope(&scopes, &working)
}

/// A scope, as `starting_scope` weighs it.
struct ScopeFacts {
    id: EntityId,
    active: bool,
    /// When it first left planned; none while it is planned.
    started: Option<i64>,
}

/// The scope a page opens on, so that it opens on work under way: a scope the acting principal's
/// own tasks in progress are worked in, since they are those tasks' assignee (docs/DECISIONS.md,
/// D45), `working` holding each such task's last change with each of its scopes (the scope of the
/// one changed last, should they be in several, and of its scopes the last by id, so that every
/// page picks the same); else the active scope started most
/// recently, whoever made it; else all scopes. A scope has no owner (D108, "A scope has no owner:
/// scopes are not assigned to principals"), so nothing here asks whose a scope is: until
/// 2026-09-29 the page opened on the acting principal's own active scope, else the active scope
/// with the latest heartbeat or start, else only while no scope was active the scope with the
/// latest heartbeat or start (task TdAroscT, "Open the Graph page on an active scope, not the
/// newest one, for a viewer without a scope"). A scope made planned has no start, and only
/// active scopes count, so a scope made for later work never becomes where the page opens.
fn starting_scope(scopes: &[ScopeFacts], working: &[(i64, EntityId)]) -> ScopeChoice {
    if let Some((_, scope)) = working.iter().max() {
        return ScopeChoice::Scope(*scope);
    }
    let latest = scopes.iter().filter(|s| s.active).max_by_key(|s| (s.started, s.id));
    latest.map_or(ScopeChoice::All, |s| ScopeChoice::Scope(s.id))
}

#[cfg(test)]
mod tests {
    use super::ScopeChoice::{self, *};
    use super::{
        current_choice, links_carry, lists_by, start_on, starting_scope, CurrentChoice, FailedLists, PageScope,
        RouteRecord, ScopeFacts, Settle, Start,
    };
    use crate::followed::Answer;
    use crate::route::{Route, ScopePanel};
    use crate::store::NamesNow;
    use ankurah::EntityId;
    use leptos::prelude::*;

    fn id(n: u8) -> EntityId {
        EntityId::from_bytes([n; 32])
    }

    fn scope(n: u8, active: bool, started: Option<i64>) -> ScopeFacts {
        ScopeFacts { id: id(n), active, started }
    }

    #[test]
    fn the_page_opens_on_the_scope_the_acting_principals_tasks_in_progress_are_worked_in() {
        let scopes = [scope(1, true, Some(90)), scope(2, true, Some(10)), scope(3, false, Some(5))];
        // A scope started earlier than another, or one not active, still wins while their task is
        // in progress there: it is where their work is under way.
        assert_eq!(starting_scope(&scopes, &[(50, id(2))]), Scope(id(2)));
        assert_eq!(starting_scope(&scopes, &[(50, id(3))]), Scope(id(3)));
        // Of tasks in progress in several scopes, the scope of the one changed last.
        assert_eq!(starting_scope(&scopes, &[(50, id(2)), (70, id(3)), (60, id(1))]), Scope(id(3)));
        // One task worked in two scopes counts in both, and of those the last by id, so that every
        // page picks the same.
        assert_eq!(starting_scope(&scopes, &[(70, id(1)), (70, id(2)), (60, id(3))]), Scope(id(2)));
    }

    #[test]
    fn with_no_task_in_progress_the_page_opens_on_the_active_scope_started_most_recently() {
        // Whoever made it: nothing says whose a scope is. A scope not active does not count,
        // whenever it started, and a planned one has not started.
        let scopes =
            [scope(1, true, Some(10)), scope(2, true, Some(20)), scope(3, false, Some(50)), scope(4, false, None)];
        assert_eq!(starting_scope(&scopes, &[]), Scope(id(2)));
        // An active scope that never recorded a start still comes before one not active.
        assert_eq!(starting_scope(&[scope(1, true, None), scope(2, false, Some(30))], &[]), Scope(id(1)));
    }

    #[test]
    fn making_a_planned_scope_leaves_the_page_where_it_opened() {
        // A scope made planned has no start and is not active, so it never becomes where the page
        // opens (task TdAroscT), however recently it was made.
        let before = || vec![scope(1, true, Some(20)), scope(2, false, Some(10))];
        let mut after = before();
        after.push(scope(3, false, None));
        assert_eq!(starting_scope(&before(), &[]), Scope(id(1)));
        assert_eq!(starting_scope(&after, &[]), Scope(id(1)));
    }

    #[test]
    fn with_no_scope_active_and_no_task_in_progress_the_page_opens_on_all() {
        assert_eq!(starting_scope(&[scope(1, false, Some(10)), scope(2, false, Some(30))], &[]), All);
        assert_eq!(starting_scope(&[], &[]), All);
    }

    /// What the page, holding `kept`, does with its choice on the route `here`, whose scope, if it
    /// names one, it names by the id the scope has now.
    fn settle(here: &Route, kept: Option<ScopeChoice>) -> Settle {
        super::settle(here, CurrentChoice::of(here, kept, NamesNow::Record))
    }

    #[test]
    fn a_route_that_names_a_choice_makes_it_the_pages_and_one_that_names_none_takes_the_pages() {
        let (task, a, b) = (id(1), Scope(id(2)), Scope(id(3)));
        // Named: the route's choice is the page's from then on, whatever the page held.
        let named = Route::task(task).with_scope(b);
        assert_eq!(settle(&named, Some(a)), Settle::Take(b));
        assert_eq!(settle(&named, None), Settle::Take(b));
        // None named: the page's choice goes in; while the page has none, it picks one.
        for bare in [
            Route::task(task),
            Route::Tasks { task: None, scope: None },
            Route::NewTask { scope: None },
            Route::decision(task),
            Route::Graph { task: None, scope: None },
            Route::question(task),
            Route::Questions { question: None, whose: Some("claude".into()), scope: None },
        ] {
            assert_eq!(settle(&bare, Some(a)), Settle::FillIn(a), "{}", bare.hash());
            assert_eq!(settle(&bare, None), Settle::Pick, "{}", bare.hash());
        }
        // A page that lists nothing by scope leaves the choice as it is, for the nav's links.
        for elsewhere in
            [Route::inbox(), Route::Scopes(None), Route::Scopes(Some(ScopePanel::New)), Route::Anchor(task)]
        {
            assert_eq!(settle(&elsewhere, Some(a)), Settle::Take(a), "{}", elsewhere.hash());
            assert_eq!(settle(&elsewhere, None), Settle::Stay, "{}", elsewhere.hash());
        }
    }

    /// The records a page holds: the task 20, worked in scope 2; the decision 30, attached to scope
    /// 3; the task 21, worked in none; and the decision 31, which governs the whole project.
    fn scope_of(named: RouteRecord) -> Option<ScopeChoice> {
        match named {
            RouteRecord::Task(task) if task == id(20) => Some(Scope(id(2))),
            RouteRecord::Task(task) if task == id(21) => Some(NoScope),
            RouteRecord::Decision(decision) if decision == id(30) => Some(Scope(id(3))),
            _ => None,
        }
    }

    /// Where a page with no choice starts on the route `here`, which names none, the page being
    /// told `names_now` of the id the route names: else on scope 1.
    fn starts(here: &Route, names_now: NamesNow) -> Start {
        assert_eq!(settle(here, None), Settle::Pick, "{}", here.hash());
        start_on(here, |_| names_now, FailedLists::default(), scope_of, || Scope(id(1)))
    }

    /// A page loaded on an address written before the renumbering, which names a task or a decision
    /// by the id it had then, opens on the scope of the record that id comes to name, on each page
    /// that shows one: it picks none while the daemon has yet to answer for the id, nor from the
    /// answer itself, but from the route that names the record, which the shell then puts in place.
    #[test]
    fn a_page_loaded_on_a_former_id_opens_on_the_scope_of_the_task_or_the_decision_it_names() {
        let former = id(40);
        let graph = |task| Route::Graph { task: Some(task), scope: None };
        for (route, record, scope) in [
            (Route::task as fn(EntityId) -> Route, id(20), Scope(id(2))),
            (graph, id(20), Scope(id(2))),
            (Route::task, id(21), NoScope),
            (Route::decision, id(30), Scope(id(3))),
            (Route::decision, id(31), Scope(id(1))),
        ] {
            let loaded = route(former);
            let case = format!("{} for {record}", loaded.hash());
            assert_eq!(starts(&loaded, NamesNow::Waiting), Start::Waits, "{case}");
            assert_eq!(starts(&loaded, NamesNow::Record(record)), Start::Waits, "{case}: its route is on its way");
            let now = loaded.with_ids(|id| if id == former { record } else { id });
            assert_eq!(starts(&now, NamesNow::Record(record)), Start::On(scope), "{case}");
        }
    }

    /// An id that nothing holds, once the daemon has said so, has no scope for the page to open on;
    /// and a route that names no task and no decision has none either, and asks nothing.
    #[test]
    fn a_route_that_names_nothing_with_a_scope_starts_where_the_acting_principal_works() {
        let nothing = id(50);
        for here in [Route::task(nothing), Route::decision(nothing)] {
            assert_eq!(starts(&here, NamesNow::Record(nothing)), Start::On(Scope(id(1))), "{}", here.hash());
        }
        for here in [Route::tasks(None, None), Route::NewTask { scope: None }, Route::question(id(20))] {
            let start =
                start_on(&here, |_| panic!("asked about an id"), FailedLists::default(), scope_of, || Scope(id(1)));
            assert_eq!(start, Start::On(Scope(id(1))), "{}", here.hash());
        }
    }

    /// Where the daemon could not be asked for the id, the list shows all the same, by a choice the
    /// page does not keep: once the connection is back and the daemon has answered, the page opens
    /// where it would have.
    #[test]
    fn a_failed_read_of_the_routes_id_holds_back_no_list_and_settles_no_choice() {
        let loaded = Route::task(id(40));
        assert_eq!(starts(&loaded, NamesNow::Failed), Start::ForNow(Scope(id(1))));
        assert_eq!(starts(&loaded, NamesNow::Waiting), Start::Waits, "the read is made again");
        assert_eq!(starts(&Route::task(id(20)), NamesNow::Record(id(20))), Start::On(Scope(id(2))));
    }

    /// When the connection comes back, the page asks again about the id whose read failed. It lists by no
    /// choice until the daemon has answered, as it did before the read was first made, and not by the one
    /// it listed by while the read had failed. Then it opens on the scope of the record the id names. Until
    /// the page can be asked where it starts, nothing changes.
    #[test]
    fn a_page_that_waits_for_its_routes_id_again_lists_by_nothing_it_listed_by_for_now() {
        let owner = Owner::new();
        owner.set();
        let here = Route::task(id(20));
        let (kept, for_now) = (RwSignal::new(None), RwSignal::new(None));
        let current = current_choice(ArcRwSignal::new(here.clone()), kept, NamesNow::Record);
        let scope = PageScope::of(current, for_now);
        let shown = || (scope.listed.get_untracked(), scope.linked.get_untracked());
        let step = |start| {
            super::settle(&here, current.get_untracked()).apply(
                kept,
                for_now,
                || start,
                || panic!("the address names no scope to be read"),
            )
        };
        let starts = |names_now| Some(starts(&here, names_now));
        assert_eq!((step(None), shown()), (None, (None, None)), "the project's lists are to come");
        assert_eq!((step(starts(NamesNow::Failed)), shown()), (None, (Some(Scope(id(1))), None)));
        assert_eq!((step(starts(NamesNow::Waiting)), shown()), (None, (None, None)), "the read is made again");
        let own = Some(Scope(id(2)));
        assert_eq!((step(starts(NamesNow::Record(id(20)))), shown()), (own, (own, own)));
    }

    /// Where a list the page opens by did not load, the choice made without it may be the wrong one: with
    /// no relations every task seems to be worked in no scope, with no tasks nobody has work under way,
    /// and with no scopes none is active. The page lists by the choice all the same and does not keep it,
    /// and opens where it would have once the list has loaded. A record the page holds that says its
    /// scope has the page open on it, whatever else is missing: a decision says it itself, and a task by
    /// its relations.
    #[test]
    fn a_list_that_did_not_load_holds_back_no_list_and_settles_no_choice_made_without_it() {
        let start =
            |here: &Route, failed: FailedLists| start_on(here, NamesNow::Record, failed, scope_of, || Scope(id(1)));
        let loaded = FailedLists::default();
        let tasks = FailedLists { tasks: true, ..loaded };
        let scopes = FailedLists { scopes: true, ..loaded };
        let relations = FailedLists { relations: true, ..loaded };
        let decisions = FailedLists { decisions: true, ..loaded };
        let on_the_graph = Route::Graph { task: Some(id(20)), scope: None };
        for (here, once_loaded, waits_for) in [
            (Route::tasks(None, None), Scope(id(1)), vec![tasks, scopes, relations]),
            (Route::question(id(20)), Scope(id(1)), vec![tasks, scopes, relations]),
            // The page may lack the record itself, of which it then knows no scope.
            (Route::task(id(50)), Scope(id(1)), vec![tasks, scopes, relations]),
            (Route::decision(id(31)), Scope(id(1)), vec![tasks, scopes, relations, decisions]),
            (Route::task(id(20)), Scope(id(2)), vec![relations]),
            (Route::task(id(21)), NoScope, vec![relations]),
            (on_the_graph, Scope(id(2)), vec![relations]),
            (Route::decision(id(30)), Scope(id(3)), vec![]),
        ] {
            assert_eq!(start(&here, loaded), Start::On(once_loaded), "{}", here.hash());
            for failed in [tasks, scopes, relations, decisions] {
                let start_now =
                    if waits_for.contains(&failed) { Start::ForNow(Scope(id(1))) } else { Start::On(once_loaded) };
                assert_eq!(start(&here, failed), start_now, "{} {failed:?}", here.hash());
            }
        }
    }

    /// Each list has its own say in where a page opens, so a failure told of another list would have the
    /// page keep a choice made without this one, or hold back one it could keep.
    #[test]
    fn a_list_that_failed_to_load_is_told_as_that_list_and_no_other() {
        let (failed, loaded) = (Answer::Failed("the query failed".into()), Answer::NotHeld);
        let none = FailedLists::default();
        assert_eq!(FailedLists::of(&loaded, &loaded, &loaded, &loaded), none);
        assert_eq!(FailedLists::of(&failed, &loaded, &loaded, &loaded), FailedLists { tasks: true, ..none });
        assert_eq!(FailedLists::of(&loaded, &failed, &loaded, &loaded), FailedLists { scopes: true, ..none });
        assert_eq!(FailedLists::of(&loaded, &loaded, &failed, &loaded), FailedLists { relations: true, ..none });
        assert_eq!(FailedLists::of(&loaded, &loaded, &loaded, &failed), FailedLists { decisions: true, ..none });
    }

    /// A person chooses a scope in the header while the daemon has yet to answer for the id the
    /// route names: the choice is the page's, and is still when the route is replaced by the one
    /// that names the record, whose own scope is another. So is a scope that the address names.
    #[test]
    fn a_scope_chosen_or_named_before_the_daemon_answers_for_the_routes_id_stands() {
        let (former, chosen) = (id(40), Scope(id(7)));
        for (route, record) in [(Route::task as fn(EntityId) -> Route, id(20)), (Route::decision, id(30))] {
            let loaded = route(former);
            assert_eq!(starts(&loaded, NamesNow::Waiting), Start::Waits, "{}", loaded.hash());
            let chose = loaded.with_scope(chosen);
            assert_eq!(settle(&chose, None), Settle::Take(chosen), "{}", chose.hash());
            let now = chose.with_ids(|id| if id == former { record } else { id });
            assert_eq!(now, route(record).with_scope(chosen), "the route that names the record keeps the choice");
            assert_eq!(settle(&now, Some(chosen)), Settle::Take(chosen), "{}", now.hash());
            // A later route to the record that names no scope takes the choice too.
            assert_eq!(settle(&route(record), Some(chosen)), Settle::FillIn(chosen), "{}", now.hash());
        }
    }

    /// Addresses of the four pages written before the renumbering, which name their scope by
    /// `former`, the id it had then: with a task or a decision, and alone.
    fn naming_the_scope_by(former: EntityId) -> [Route; 6] {
        [
            Route::task(id(41)),
            Route::tasks(None, None),
            Route::NewTask { scope: None },
            Route::decision(id(41)),
            Route::Graph { task: None, scope: None },
            Route::Questions { question: None, whose: None, scope: None },
        ]
        .map(|route| route.with_scope(Scope(former)))
    }

    /// While the page cannot tell which scope the address names, it lists by none, neither by the
    /// former id, which nothing is in, nor by the choice of the page before; it keeps the scope the
    /// address names, by the id the address has; and its links carry that one.
    #[test]
    fn a_page_lists_by_no_scope_while_it_cannot_tell_which_one_a_former_id_in_its_address_names() {
        let before = Scope(id(1));
        for here in naming_the_scope_by(id(40)) {
            for kept in [None, Some(before)] {
                let current = CurrentChoice::of(&here, kept, |_| NamesNow::Waiting);
                assert_eq!(super::settle(&here, current), Settle::Take(Scope(id(40))), "{} {kept:?}", here.hash());
                assert_eq!(lists_by(current, Some(before)), None, "{} {kept:?}", here.hash());
                assert_eq!(links_carry(current), Some(Scope(id(40))), "{} {kept:?}", here.hash());
            }
        }
    }

    /// A person leaves a page while the daemon has yet to answer for the scope its address names, for one
    /// that lists nothing by scope or by a link that names no scope. The page goes on asking for that
    /// scope there: its links carry it and not the scope of the page before, so that a task made after
    /// them is in the one named last, by the id it has now once the daemon has answered. Where the read
    /// failed, that scope is asked for all the same, and the page lists by one for now.
    #[test]
    fn a_scope_the_page_cannot_tell_yet_outlasts_a_route_that_names_none() {
        let (former, now, before, opening) = (Scope(id(40)), Scope(id(2)), Scope(id(1)), Scope(id(3)));
        for elsewhere in [Route::inbox(), Route::Scopes(None), Route::Anchor(id(9)), Route::task(id(20))] {
            for (meanwhile, listed) in [(NamesNow::Waiting, None), (NamesNow::Failed, Some(opening))] {
                let owner = Owner::new();
                owner.set();
                let route = ArcRwSignal::new(Route::tasks(None, Some(former)));
                let told = RwSignal::new(meanwhile);
                let (kept, for_now) = (RwSignal::new(Some(before)), RwSignal::new(None));
                let names_now = move |scope| if Scope(scope) == former { told.get() } else { NamesNow::Record(scope) };
                let current = current_choice(route.clone(), kept, names_now);
                let scope = PageScope::of(current, for_now);
                let shown = || (scope.listed.get_untracked(), scope.linked.get_untracked());
                // The page comes to `here`, and does what the route has it do: the choice it puts in it.
                let comes_to = |here: Route| {
                    route.set(here.clone());
                    super::settle(&here, current.get_untracked()).apply(
                        kept,
                        for_now,
                        || panic!("the page has a choice"),
                        || opening,
                    )
                };
                let case = format!("{} {meanwhile:?}", elsewhere.hash());
                assert_eq!((comes_to(route.get_untracked()), shown()), (None, (listed, Some(former))), "{case}");
                let filled_in = |choice| elsewhere.filtered().then_some(choice);
                assert_eq!(comes_to(elsewhere.clone()), filled_in(former), "{case}");
                assert_eq!(shown(), (listed, Some(former)), "{case}");
                told.set(NamesNow::Record(id(2)));
                assert_eq!(comes_to(elsewhere.clone()), filled_in(now), "{case}");
                assert_eq!(shown(), (Some(now), Some(now)), "{case}");
                // The next page takes it from its link, and a scope chosen there takes its place.
                assert_eq!((comes_to(Route::tasks(None, Some(now))), shown().0), (None, Some(now)), "{case}");
                assert_eq!((comes_to(Route::tasks(None, Some(before))), shown().0), (None, Some(before)), "{case}");
                assert_eq!((comes_to(Route::inbox()), shown().1), (None, Some(before)), "{case}");
            }
        }
    }

    /// The form for a new task, opened from a page whose address names a scope that the page cannot tell
    /// yet, asks for that scope in its turn: it has no choice to make a task under until the daemon has
    /// answered, and then that scope. A form that named none would take the choice of the page before, or
    /// the one the page opens on, and the task would be made in that one.
    #[test]
    fn a_new_task_opened_before_the_page_can_tell_the_scope_in_its_address_waits_for_that_scope() {
        let (former, now) = (id(40), id(2));
        for here in naming_the_scope_by(former) {
            for kept in [None, Some(Scope(id(1)))] {
                let carried = links_carry(CurrentChoice::of(&here, kept, |_| NamesNow::Waiting));
                let form = Route::NewTask { scope: carried };
                let waiting = CurrentChoice::of(&form, kept, |_| NamesNow::Waiting);
                assert_eq!(super::settle(&form, waiting), Settle::Take(Scope(former)), "{} {kept:?}", here.hash());
                assert_eq!(lists_by(waiting, None), None, "{} {kept:?}", here.hash());
                let answered = CurrentChoice::of(&form, kept, |_| NamesNow::Record(now));
                assert_eq!(super::settle(&form, answered), Settle::Take(Scope(now)), "{} {kept:?}", here.hash());
                assert_eq!(lists_by(answered, None), Some(Scope(now)), "{} {kept:?}", here.hash());
            }
        }
    }

    /// Once the daemon has answered, the scope is the page's by the id it has now, before the shell
    /// has put that id in the address and after it.
    #[test]
    fn a_page_takes_and_lists_by_the_scope_a_former_id_in_its_address_names() {
        let (former, scope) = (id(40), id(2));
        for here in naming_the_scope_by(former) {
            let names_now = |id| NamesNow::Record(if id == former { scope } else { id });
            let current = CurrentChoice::of(&here, Some(Scope(id(1))), names_now);
            assert_eq!(super::settle(&here, current), Settle::Take(Scope(scope)), "{}", here.hash());
            assert_eq!(lists_by(current, None), Some(Scope(scope)), "{}", here.hash());
            let now = here.with_ids(|id| if id == former { scope } else { id });
            assert_eq!(settle(&now, Some(Scope(scope))), Settle::Take(Scope(scope)), "{}", now.hash());
        }
    }

    /// Where the daemon could not be asked for the scope's id, the list shows all the same, by the
    /// choice a page opens on, and the page keeps the scope the address names and not that one: once the
    /// connection is back it waits, and then lists by the scope the address names.
    #[test]
    fn a_failed_read_of_the_scopes_id_in_an_address_holds_back_no_list_and_keeps_that_scope() {
        let opening = Some(Scope(id(1)));
        for here in naming_the_scope_by(id(40)) {
            for kept in [None, Some(Scope(id(3)))] {
                let current = CurrentChoice::of(&here, kept, |_| NamesNow::Failed);
                assert_eq!(
                    super::settle(&here, current),
                    Settle::ListForNow(Scope(id(40))),
                    "{} {kept:?}",
                    here.hash()
                );
                assert_eq!(lists_by(current, opening), opening, "{} {kept:?}", here.hash());
            }
        }
        // So it does where the read fails once the person has left for a page that lists nothing by scope,
        // whose Ask box asks by the scope listed.
        let current = CurrentChoice::of(&Route::inbox(), Some(Scope(id(40))), |_| NamesNow::Failed);
        assert_eq!(super::settle(&Route::inbox(), current), Settle::ListForNow(Scope(id(40))));
        // "All scopes" and "no scope" are no record's id, and ask nothing.
        for choice in [All, NoScope] {
            let here = Route::tasks(None, Some(choice));
            assert_eq!(CurrentChoice::of(&here, None, |_| panic!("asked about an id")), CurrentChoice::Known(choice));
        }
    }

    /// A route that names no choice lists by the page's until the page has put it in the route, and
    /// by the one for now while the page has none.
    #[test]
    fn a_route_that_names_no_choice_lists_by_the_pages_else_by_the_one_for_now() {
        let (kept, for_now) = (Some(Scope(id(2))), Some(Scope(id(1))));
        let current = |kept| CurrentChoice::of(&Route::tasks(None, None), kept, NamesNow::Record);
        assert_eq!(lists_by(current(kept), for_now), kept);
        assert_eq!(lists_by(current(None), for_now), for_now);
        assert_eq!(lists_by(current(None), None), None, "the page has yet to pick");
    }

    /// A choice the page lists by only for now is in no link, or the page it leads to would keep it: a
    /// link carries the scope the address names, by the id whose read failed, which the next page asks
    /// about again, and from an address that names none it carries none, so that the next page picks.
    /// Any other choice the page lists by goes along.
    #[test]
    fn a_link_carries_the_choice_the_address_names_or_the_pages_own_and_not_the_one_for_now() {
        let (task, former, now) = (id(20), id(40), id(2));
        for here in naming_the_scope_by(former) {
            for kept in [None, Some(Scope(id(3)))] {
                let carried = links_carry(CurrentChoice::of(&here, kept, |_| NamesNow::Failed));
                assert_eq!(carried, Some(Scope(former)), "{} {kept:?}", here.hash());
                let current = CurrentChoice::of(&Route::tasks(Some(task), carried), kept, |_| NamesNow::Record(now));
                assert_eq!(current, CurrentChoice::Known(Scope(now)), "{} {kept:?}", here.hash());
            }
        }
        let carried = links_carry(CurrentChoice::None);
        assert_eq!(carried, None, "listed by the one for now alone");
        assert_eq!(settle(&Route::tasks(Some(task), carried), None), Settle::Pick);
        let (kept, named) = (Some(Scope(id(3))), Some(Scope(now)));
        let carried = |scope| links_carry(CurrentChoice::of(&Route::tasks(None, scope), kept, NamesNow::Record));
        assert_eq!(carried(None), kept);
        assert_eq!(carried(named), named);
    }

    /// What the page lists by and what its links carry differ while it lists by a choice only for now, and
    /// while it waits for the scope its address names, and are one choice again once the page has its own.
    #[test]
    fn what_the_page_lists_by_and_what_its_links_carry_differ_only_until_it_has_its_own_choice() {
        let owner = Owner::new();
        owner.set();
        let (named_scope, own, now) = (id(40), Scope(id(3)), Scope(id(1)));
        let current = RwSignal::new(CurrentChoice::None);
        let for_now = RwSignal::new(None);
        let scope = PageScope::of(Memo::new(move |_| current.get()), for_now);
        let shown = || (scope.listed.get_untracked(), scope.linked.get_untracked());
        assert_eq!(shown(), (None, None), "the page has yet to pick");
        for_now.set(Some(now));
        assert_eq!(shown(), (Some(now), None));
        current.set(CurrentChoice::Failed(named_scope));
        assert_eq!(shown(), (Some(now), Some(Scope(named_scope))));
        current.set(CurrentChoice::Waiting(named_scope));
        assert_eq!(shown(), (None, Some(Scope(named_scope))), "the read is made again");
        current.set(CurrentChoice::Known(own));
        assert_eq!(shown(), (Some(own), Some(own)));
    }
}
