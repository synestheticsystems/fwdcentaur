//! The one scope filter the Questions, Tasks, Decisions and Graph pages share, so that a person
//! follows one scope's work from page to page rather than everything in the project, choosing the
//! scope once (Daniel, 2026-09-29: "Feature request: Questions, Task, Decisions, and Graph all need
//! a unified Scope selector. (in the header? or elsewhere? ...)"; task 10ObR8Fi). It is a select in
//! the header, right after the project's ([`HeaderScope`]), offering "all scopes" first, then
//! "no scope", then each scope by its name, active scopes first, in the same words on the four
//! pages, each page saying on hover what it keeps by them ([`Keeps`]). On the Tasks and Graph pages
//! a scope keeps the tasks worked in it, among other scopes or alone (`store::task_scopes`; a task
//! may be worked in several since D136, "A task may be worked in several scopes", and is kept under
//! each), "no scope" the tasks worked in none and "all scopes" every task; on the Questions page the
//! same choices keep the questions about the scope's work (`questions.rs`); on the Decisions page
//! every choice keeps the rulings that govern the whole project, since those apply to every
//! scope's work, a scope adds its own and "all scopes" keeps every ruling (`decisions.rs`, whose
//! caption beside the list says so). Until 2026-10-03 "no scope" read "unassigned", which the
//! page now says only of a task nobody is assigned (Daniel, that day: "what does worked in mean?
//! that is weird. I feel like it should just say Scope(s)"; task PHfp4WUc).
//!
//! The choice belongs to the routes of the four pages, so it survives choosing a task, a reload and
//! the browser's back button: the select shows what the route says, and choosing takes the page to
//! its route with the new choice. The page also keeps the last choice a route named for as long as
//! it lives, so the choice follows the person from page to page ([`follow`]): the nav's links carry
//! it, and a route that names none (a link naming a task or a ruling alone) takes it. While the page
//! has none yet, a route that names none opens on the scope [`start_on`] picks, by the task or the
//! ruling the route names, once the page can tell which record that is: an address written before the
//! project's records were renumbered names it by the id it had then. The scope such an address names
//! is one of those ids too, so the page takes and lists by the scope it names now ([`RouteChoice`]).

use crate::followed::Answer;
use crate::route::{self, Route};
use crate::store::NamesNow;
use crate::{fmt, session, store};
use ankurah::EntityId;
use fwd_core::model::{ScopeStatus, TaskStatus};
use fwd_core::ops;
use fwd_core::project_graph::{RecordViews, Whose};
use leptos::prelude::*;
use std::sync::OnceLock;

pub use fwd_core::route::ScopeChoice;

/// What the page showing keeps by the filter, which the select says on hover.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Keeps {
    /// Tasks, by the scopes each is worked in (the Tasks and Graph pages).
    Tasks,
    /// Questions, by the scope each is about (the Questions page).
    Questions,
    /// Rulings, by the scope each governs (the Decisions page). Every choice keeps the rulings that
    /// govern the whole project, since those apply to every scope's work (docs/DECISIONS.md, D93).
    Rulings,
}

impl Keeps {
    /// What the page whose route's section is `section` (`Route::section`) keeps.
    fn of(section: &str) -> Keeps {
        match section {
            "questions" => Keeps::Questions,
            "decisions" => Keeps::Rulings,
            _ => Keeps::Tasks,
        }
    }

    /// What the select says it keeps, on hover.
    fn hint(self) -> &'static str {
        match self {
            Keeps::Tasks => "The scope whose tasks this page shows: those in it",
            Keeps::Questions => {
                "The scope whose questions this page shows: those about the scope itself, a task in it or a decision attached to it"
            }
            Keeps::Rulings => {
                "The scope whose rulings this page shows beside those that govern the whole project, which every choice keeps"
            }
        }
    }
}

/// How the select names `choice` on every page, `label` being a scope's name.
fn name(choice: ScopeChoice, label: &str) -> String {
    match choice {
        ScopeChoice::All => "all scopes".into(),
        ScopeChoice::NoScope => "no scope".into(),
        ScopeChoice::Scope(_) => label.into(),
    }
}

/// Every scope's id and label (its name), active scopes first, then by name: the order a scope
/// filter and a picker of scopes list them in.
pub fn ordered_scopes() -> Vec<(EntityId, String)> {
    let mut scopes: Vec<(bool, String, EntityId)> = store::scopes()
        .iter()
        .map(|(s, title)| {
            let not_active = s.status().ok() != Some(ScopeStatus::Active);
            (not_active, title.title().unwrap_or_default().to_lowercase(), s.id())
        })
        .collect();
    scopes.sort();
    scopes.into_iter().map(|(_, _, id)| (id, store::scope_label(id))).collect()
}

/// The header's scope filter, right after the project's selector so that the header reads project,
/// then scope. `chosen` is the page's choice ([`follow`]); while it is none (the page has yet to
/// pick the scope it opens on, or to tell which one its address names) no option shows as chosen.
/// It shows while the Questions, Tasks, Decisions or Graph page shows, saying on hover what that
/// page keeps by it ([`Keeps::of`]), and choosing takes that page to its route with the new choice.
/// On the Inbox, the Scopes page and a highlight's page, which list nothing by scope, it is hidden
/// but keeps its place, so that the nav's links beside it stay where they are from page to page:
/// its choices read alike on every page, so it is as wide on each.
#[component]
pub fn HeaderScope(chosen: Memo<Option<ScopeChoice>>) -> impl IntoView {
    let route = route::route();
    // The section of the page showing, while it lists by scope.
    let listing = Memo::new({
        let route = route.clone();
        move |_| route.with(|here| here.filtered().then(|| here.section()))
    });
    let on_change = move |ev: leptos::ev::Event| {
        if let Some(choice) = ScopeChoice::parse(&event_target_value(&ev)) {
            route::go(route.get_untracked().with_scope(choice));
        }
    };
    // Each scope's id and label, in the select's order; a change to anything else about a scope
    // changes neither, so it does not draw the options again.
    let choices = Memo::new(move |_| ordered_scopes());
    let options = move || {
        let current = chosen.get().and_then(ScopeChoice::scope);
        let choices = choices.get();
        // A scope the page has not received (yet) still shows as the one chosen.
        let unknown = current.filter(|id| !choices.iter().any(|(c, _)| c == id)).map(|id| (id, fmt::short(id)));
        choices
            .into_iter()
            .chain(unknown)
            .map(|(id, label)| {
                let label = name(ScopeChoice::Scope(id), &label);
                view! { <option value=id.to_base64() selected=current == Some(id)>{label}</option> }
            })
            .collect::<Vec<_>>()
    };
    // The select shows the page's choice, whatever it showed before: set once the options are
    // drawn, since an option's `selected` attribute stops moving a select once a person (or a
    // script) has chosen in it, and the route also changes by links. A value no option has shows
    // none chosen.
    let select = NodeRef::<leptos::html::Select>::new();
    Effect::new(move |_| {
        let value = chosen.get().map(ScopeChoice::token).unwrap_or_default();
        choices.track();
        if let Some(select) = select.get() {
            select.set_value(&value);
        }
    });
    let is = move |choice: ScopeChoice| move || chosen.get() == Some(choice);
    let hint = move || listing.get().map(|section| Keeps::of(section).hint());
    view! {
        <span class="topbar-scope" class:elsewhere=move || listing.with(Option::is_none)>
            <label class="field scope-filter" title=hint>
                "scope "
                <select node_ref=select on:change=on_change>
                    <option value=ScopeChoice::All.token() selected=is(ScopeChoice::All)>{name(ScopeChoice::All, "")}</option>
                    <option value=ScopeChoice::NoScope.token() selected=is(ScopeChoice::NoScope)>
                        {name(ScopeChoice::NoScope, "")}
                    </option>
                    {options}
                </select>
            </label>
        </span>
    }
}

/// The choice the four pages share, for as long as the page lives: the one the last of their
/// routes named, or the one the page picked to open on. None until one of them has shown.
fn kept() -> ArcRwSignal<Option<ScopeChoice>> {
    static KEPT: OnceLock<ArcRwSignal<Option<ScopeChoice>>> = OnceLock::new();
    KEPT.get_or_init(|| ArcRwSignal::new(None)).clone()
}

/// The choice a route names, as far as the page can tell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RouteChoice {
    /// The route names none.
    Unnamed,
    /// This one, a scope by the id it has now.
    Named(ScopeChoice),
    /// A scope, by an id of which the page cannot tell yet which record it names.
    Waiting,
    /// A scope, by this id, whose read failed. It is made again when the connection comes back.
    Failed(EntityId),
}

impl RouteChoice {
    /// The choice `here` names, `names_now` (`store::names_now`) saying which record the id of a
    /// scope names now. Nothing is in a scope by an id it had before it was renumbered, so a list
    /// kept by that id would say that no task matches.
    fn of(here: &Route, names_now: impl FnOnce(EntityId) -> NamesNow) -> RouteChoice {
        match here.scope() {
            None => RouteChoice::Unnamed,
            Some(ScopeChoice::Scope(id)) => match names_now(id) {
                NamesNow::Record(scope) => RouteChoice::Named(ScopeChoice::Scope(scope)),
                NamesNow::Waiting => RouteChoice::Waiting,
                NamesNow::Failed => RouteChoice::Failed(id),
            },
            Some(choice) => RouteChoice::Named(choice),
        }
    }
}

/// What the page does with its choice when the route has changed to `here`, which names `named`,
/// the page holding `kept` ([`follow`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Settle {
    /// The choice stays as it is: the route's page lists nothing by scope, and the nav's links carry
    /// the choice; or the page cannot tell yet which scope the route names.
    Stay,
    /// The route names this choice, which is the page's from now on.
    Take(ScopeChoice),
    /// The route names none: put the page's choice, this one, in it.
    FillIn(ScopeChoice),
    /// The route names none and the page has no choice yet: pick the one it opens on
    /// ([`start_on`]), once the daemon has answered, and put that in it.
    Pick,
    /// The id of the scope the route names could not be read: the page lists by [`opening_scope`]
    /// meanwhile, since that read says nothing of the list, and keeps no choice from it.
    ListForNow,
}

fn settle(here: &Route, named: RouteChoice, kept: Option<ScopeChoice>) -> Settle {
    if !here.filtered() {
        return Settle::Stay;
    }
    match (named, kept) {
        (RouteChoice::Named(named), _) => Settle::Take(named),
        (RouteChoice::Waiting, _) => Settle::Stay,
        (RouteChoice::Failed(_), _) => Settle::ListForNow,
        (RouteChoice::Unnamed, Some(kept)) => Settle::FillIn(kept),
        (RouteChoice::Unnamed, None) => Settle::Pick,
    }
}

/// The choice the page lists by on a route that names `named`, none while it cannot tell: the
/// route's; for a route that names none the page's own, `kept`, until the page has put it in the
/// route, so that a page reached by such a route lists by it at once; and `for_now` where the read
/// of an id the route names failed, of its scope, or of its task or decision while the page has no
/// choice yet, and where the page has none because a list it would pick from did not load.
fn lists_by(named: RouteChoice, kept: Option<ScopeChoice>, for_now: Option<ScopeChoice>) -> Option<ScopeChoice> {
    match named {
        RouteChoice::Named(named) => Some(named),
        RouteChoice::Waiting => None,
        RouteChoice::Failed(_) => for_now,
        RouteChoice::Unnamed => kept.or(for_now),
    }
}

/// The choice a link to one of the four pages carries from a route that names `named`: the one the
/// page lists by ([`lists_by`]) where that is the route's or the page's own, `kept`. One the page
/// lists by only for now is in no link, since the page a link leads to takes the choice its route
/// names for its own. Where the read of the scope the route names failed, a link carries that scope
/// by the id the route has, so that the next page asks for it again; where the route names none, a
/// link carries none, and the next page picks.
fn links_carry(named: RouteChoice, kept: Option<ScopeChoice>) -> Option<ScopeChoice> {
    match named {
        RouteChoice::Named(named) => Some(named),
        RouteChoice::Waiting => None,
        RouteChoice::Failed(scope) => Some(ScopeChoice::Scope(scope)),
        RouteChoice::Unnamed => kept,
    }
}

/// The scope choice as the page showing uses it ([`follow`]). The two differ only while the page
/// lists by a choice for now, where a read failed.
#[derive(Clone, Copy)]
pub struct PageScope {
    /// The choice the page lists by, which the header's select shows: none while the page has yet to
    /// pick the one it opens on, or cannot tell which one its address names.
    pub listed: Memo<Option<ScopeChoice>>,
    /// The choice a link to one of the four pages carries ([`links_carry`]).
    pub linked: Memo<Option<ScopeChoice>>,
}

impl PageScope {
    /// On a route that names `named`, the page's own choice being `kept` and the one it lists by only
    /// for now `for_now`: each changes as these do.
    fn of(
        named: Memo<RouteChoice>,
        kept: RwSignal<Option<ScopeChoice>>,
        for_now: RwSignal<Option<ScopeChoice>>,
    ) -> PageScope {
        PageScope {
            listed: Memo::new(move |_| lists_by(named.get(), kept.get(), for_now.get())),
            linked: Memo::new(move |_| links_carry(named.get(), kept.get())),
        }
    }
}

/// Keeps the page's scope choice as the route changes, and answers the choice the page showing lists
/// by and the one its links carry ([`PageScope`]), on every page. A choice the route names is the
/// page's from then on, once the page can tell which scope it is ([`RouteChoice`]). A route of the
/// four pages that names none takes the page's choice, which the page puts in it in place of the
/// route that named none, without a new step in the browser's history, so a reload and a link copied
/// from the address bar keep it; while the page has none yet, it picks the one it opens on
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
    let named = Memo::new({
        let route = route.clone();
        move |_| route.with(|here| RouteChoice::of(here, store::names_now))
    });
    Effect::new(move |_| {
        let here = route.get();
        let opening = || untrack(opening_scope);
        match settle(&here, named.get(), kept.get_untracked()) {
            Settle::Stay => {}
            Settle::Take(named) => {
                if kept.get_untracked() != Some(named) {
                    kept.set(Some(named));
                }
            }
            Settle::FillIn(choice) => route::replace(here.with_scope(choice)),
            Settle::Pick => {
                if store::standing_loaded() {
                    // Read here and not within `scope_of` or `opening`, whose reads are untracked, so that
                    // the page picks again once a list that failed has loaded.
                    let failed = FailedLists::read();
                    let scope_of = |named| untrack(|| scope_of(named));
                    match start_on(&here, store::names_now, failed, scope_of, opening) {
                        Start::Waits => {}
                        Start::ForNow(choice) => for_now.set(Some(choice)),
                        Start::On(choice) => {
                            kept.set(Some(choice));
                            route::replace(here.with_scope(choice));
                        }
                    }
                }
            }
            Settle::ListForNow => for_now.set(Some(opening())),
        }
    });
    PageScope::of(named, kept, for_now)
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
        let failed = |answer| matches!(answer, Answer::Failed(_));
        FailedLists {
            tasks: failed(store::tasks_answer()),
            scopes: failed(store::scopes_answer()),
            relations: failed(store::relations_answer()),
            decisions: failed(store::decisions_answer()),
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
        links_carry, lists_by, name, start_on, starting_scope, FailedLists, Keeps, PageScope, RouteChoice, RouteRecord,
        ScopeFacts, Settle, Start,
    };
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

    #[test]
    fn the_choices_read_alike_on_every_page_which_says_on_hover_what_it_keeps() {
        assert_eq!(name(All, ""), "all scopes");
        assert_eq!(name(NoScope, ""), "no scope");
        assert_eq!(name(Scope(id(1)), "Cloud Hosting"), "Cloud Hosting");
        assert_eq!(Keeps::of("tasks"), Keeps::Tasks);
        assert_eq!(Keeps::of("graph"), Keeps::Tasks);
        assert_eq!(Keeps::of("questions"), Keeps::Questions);
        assert_eq!(Keeps::of("decisions"), Keeps::Rulings);
        assert!(Keeps::Tasks.hint().contains("tasks"));
        assert!(Keeps::Questions.hint().contains("questions"));
        // The Decisions page keeps the rulings for the whole project whatever the choice, and says so.
        assert!(Keeps::Rulings.hint().contains("govern the whole project"));
    }

    /// What the page, holding `kept`, does with its choice on the route `here`, whose scope, if it
    /// names one, it names by the id the scope has now.
    fn settle(here: &Route, kept: Option<ScopeChoice>) -> Settle {
        super::settle(here, RouteChoice::of(here, NamesNow::Record), kept)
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
            assert_eq!(settle(&elsewhere, Some(a)), Settle::Stay, "{}", elsewhere.hash());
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
    /// former id, which nothing is in, nor by the choice of the page before; and it keeps the
    /// choice it had, so that no link of the nav carries the former id.
    #[test]
    fn a_page_lists_by_no_scope_while_it_cannot_tell_which_one_a_former_id_in_its_address_names() {
        let before = Scope(id(1));
        for here in naming_the_scope_by(id(40)) {
            let named = RouteChoice::of(&here, |_| NamesNow::Waiting);
            for kept in [None, Some(before)] {
                assert_eq!(super::settle(&here, named, kept), Settle::Stay, "{} {kept:?}", here.hash());
                assert_eq!(lists_by(named, kept, Some(before)), None, "{} {kept:?}", here.hash());
                assert_eq!(links_carry(named, kept), None, "{} {kept:?}", here.hash());
            }
        }
    }

    /// Once the daemon has answered, the scope is the page's by the id it has now, before the shell
    /// has put that id in the address and after it.
    #[test]
    fn a_page_takes_and_lists_by_the_scope_a_former_id_in_its_address_names() {
        let (former, scope) = (id(40), id(2));
        for here in naming_the_scope_by(former) {
            let named = RouteChoice::of(&here, |id| NamesNow::Record(if id == former { scope } else { id }));
            assert_eq!(super::settle(&here, named, Some(Scope(id(1)))), Settle::Take(Scope(scope)), "{}", here.hash());
            assert_eq!(lists_by(named, Some(Scope(id(1))), None), Some(Scope(scope)), "{}", here.hash());
            let now = here.with_ids(|id| if id == former { scope } else { id });
            assert_eq!(settle(&now, Some(Scope(scope))), Settle::Take(Scope(scope)), "{}", now.hash());
        }
    }

    /// Where the daemon could not be asked for the scope's id, the list shows all the same, by the
    /// choice a page opens on, and the page keeps no choice from it: once the connection is back it
    /// waits, and then takes the scope the address names.
    #[test]
    fn a_failed_read_of_the_scopes_id_in_an_address_holds_back_no_list_and_settles_no_choice() {
        let opening = Some(Scope(id(1)));
        for here in naming_the_scope_by(id(40)) {
            let named = RouteChoice::of(&here, |_| NamesNow::Failed);
            for kept in [None, Some(Scope(id(3)))] {
                assert_eq!(super::settle(&here, named, kept), Settle::ListForNow, "{} {kept:?}", here.hash());
                assert_eq!(lists_by(named, kept, opening), opening, "{} {kept:?}", here.hash());
            }
        }
        // "All scopes" and "no scope" are no record's id, and ask nothing.
        for choice in [All, NoScope] {
            let here = Route::tasks(None, Some(choice));
            assert_eq!(RouteChoice::of(&here, |_| panic!("asked about an id")), RouteChoice::Named(choice));
        }
    }

    /// A route that names no choice lists by the page's until the page has put it in the route, and
    /// by the one for now while the page has none.
    #[test]
    fn a_route_that_names_no_choice_lists_by_the_pages_else_by_the_one_for_now() {
        let (kept, for_now) = (Some(Scope(id(2))), Some(Scope(id(1))));
        assert_eq!(lists_by(RouteChoice::Unnamed, kept, for_now), kept);
        assert_eq!(lists_by(RouteChoice::Unnamed, None, for_now), for_now);
        assert_eq!(lists_by(RouteChoice::Unnamed, None, None), None, "the page has yet to pick");
    }

    /// A choice the page lists by only for now is in no link, or the page it leads to would keep it: a
    /// link carries the scope the address names, by the id whose read failed, which the next page asks
    /// about again, and from an address that names none it carries none, so that the next page picks.
    /// Any other choice the page lists by goes along.
    #[test]
    fn a_link_carries_the_choice_the_address_names_or_the_pages_own_and_not_the_one_for_now() {
        let (task, former, now) = (id(20), id(40), id(2));
        for here in naming_the_scope_by(former) {
            let failed = RouteChoice::of(&here, |_| NamesNow::Failed);
            for kept in [None, Some(Scope(id(3)))] {
                let carried = links_carry(failed, kept);
                assert_eq!(carried, Some(Scope(former)), "{} {kept:?}", here.hash());
                let named = RouteChoice::of(&Route::tasks(Some(task), carried), |_| NamesNow::Record(now));
                assert_eq!(named, RouteChoice::Named(Scope(now)), "{} {kept:?}", here.hash());
            }
        }
        let carried = links_carry(RouteChoice::Unnamed, None);
        assert_eq!(carried, None, "listed by the one for now alone");
        assert_eq!(settle(&Route::tasks(Some(task), carried), None), Settle::Pick);
        let (kept, named) = (Some(Scope(id(3))), Scope(now));
        assert_eq!(links_carry(RouteChoice::Unnamed, kept), kept);
        assert_eq!(links_carry(RouteChoice::Named(named), kept), Some(named));
    }

    /// What the page lists by and what its links carry differ while it lists by a choice only for now,
    /// and are one choice again once the page has its own.
    #[test]
    fn the_page_lists_by_the_choice_for_now_while_its_links_leave_it_out() {
        let owner = Owner::new();
        owner.set();
        let (named_scope, kept_scope, now) = (id(40), Scope(id(3)), Scope(id(1)));
        let route = RwSignal::new(RouteChoice::Unnamed);
        let (kept, for_now) = (RwSignal::new(None), RwSignal::new(None));
        let scope = PageScope::of(Memo::new(move |_| route.get()), kept, for_now);
        let shown = || (scope.listed.get_untracked(), scope.linked.get_untracked());
        assert_eq!(shown(), (None, None), "the page has yet to pick");
        for_now.set(Some(now));
        assert_eq!(shown(), (Some(now), None));
        route.set(RouteChoice::Failed(named_scope));
        assert_eq!(shown(), (Some(now), Some(Scope(named_scope))));
        route.set(RouteChoice::Unnamed);
        kept.set(Some(kept_scope));
        assert_eq!(shown(), (Some(kept_scope), Some(kept_scope)));
    }

    #[test]
    fn each_choice_keeps_its_own_tasks() {
        let (a, b, c) = (id(1), id(2), id(3));
        assert!(All.keeps(&[a]) && All.keeps(&[]) && All.keeps(&[a, b]));
        assert!(NoScope.keeps(&[]) && !NoScope.keeps(&[a]) && !NoScope.keeps(&[a, b]));
        assert!(Scope(a).keeps(&[a]) && !Scope(a).keeps(&[b]) && !Scope(a).keeps(&[]));
        // A task worked in several scopes is kept under each of them, and under no other
        // (docs/DECISIONS.md, D136, "A task may be worked in several scopes").
        assert!(Scope(a).keeps(&[a, b]) && Scope(b).keeps(&[a, b]) && !Scope(c).keeps(&[a, b]));
    }

    #[test]
    fn a_choice_reads_back_as_it_was_written_and_nothing_else_reads_as_one() {
        let a = EntityId::from_bytes([1; 32]);
        for choice in [All, NoScope, Scope(a)] {
            assert_eq!(ScopeChoice::parse(&choice.token()), Some(choice), "{}", choice.token());
        }
        assert_eq!(All.token(), "all");
        assert_eq!(NoScope.token(), "none");
        assert_eq!(ScopeChoice::parse("unassigned"), Some(NoScope), "as a route wrote it until 2026-10-03");
        assert_eq!(ScopeChoice::parse(""), None);
        assert_eq!(ScopeChoice::parse("nonsense"), None);
    }
}
