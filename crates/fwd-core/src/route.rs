//! The page's addresses, which the page reads and writes and the CLI hands out, kept in one place
//! so that a link the CLI prints opens where the page would go: the project in the query string
//! (`?p=<project id>`, [`PROJECT_PARAM`]), then a hash route (`#/inbox`, `#/questions` and
//! `#/questions/<id>`, which show the acting principal's own, and with `?for=<handle>` after them
//! another principal's, `#/tasks/<id>`, `#/decisions/<id>`, `#/graph/<id>`, `#/scopes` with its
//! panel for a new scope, `#/scopes/new`, or for editing one, `#/scopes/<id>/edit`, a highlight's
//! page `#/anchors/<id>`, the form for a new task, `#/tasks/new`, and a session's companion view,
//! `#/sessions/<key>` or `#/sessions/<issuer>:<key>`, with what is open over it after that, oldest
//! first, `?open=<id>,<id>` ([`SessionPage`]); the routes of the Questions, Tasks, Decisions and
//! Graph pages, the form's among them, carry the header's scope choice last, `?scope=<id>`,
//! `?scope=none` or `?scope=all`, and `&scope=` after a `?for=`). The page follows its route as it
//! changes (crates/fwd-web/src/route.rs).

use crate::subject::SessionName;
use ankurah::EntityId;
use uuid::Uuid;

/// The query parameter that names the project the page opens on, by its id.
pub const PROJECT_PARAM: &str = "p";

/// Where on the page `route` is in the project `project`, after the page's address: what a link
/// from outside the page follows, to one of the project's records or to the companion view of a
/// session that works in it.
pub fn page_path(project: Uuid, route: &Route) -> String {
    format!("?{PROJECT_PARAM}={project}{}", route.hash())
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Route {
    /// The Inbox: the notifications of the principal the page acts as (the header's `as`), or,
    /// when `whose` names another principal (by its handle, or by its id where two or more
    /// principals share the handle), that principal's, to read without acting as them
    /// (crates/fwd-web/src/whose.rs). The nav's link names no one, so it leads to one's own.
    Inbox { whose: Option<String> },
    /// The Questions page: the questions asked of the principal the page acts as, or of the one
    /// `whose` names (as the Inbox's does), about the scope `scope` chooses, with the question
    /// whose card is selected: where a lozenge naming a question, or an answer to one, leads.
    Questions { question: Option<EntityId>, whose: Option<String>, scope: Option<ScopeChoice> },
    /// The Tasks page, with the task its panel shows and the scope its list keeps the tasks of:
    /// with a scope's id, where a scope's name on the Scopes page and a scope's lozenge lead.
    Tasks { task: Option<EntityId>, scope: Option<ScopeChoice> },
    /// The Tasks page with the form for a new task in its panel, its list keeping `scope` as the
    /// page's did.
    NewTask { scope: Option<ScopeChoice> },
    /// The Decisions page, with the decision its panel shows and the rulings the scope keeps:
    /// every choice keeps the project's, and a scope adds its own.
    Decisions { decision: Option<EntityId>, scope: Option<ScopeChoice> },
    /// The Graph page, with the task its panel shows and the scope whose tasks it draws.
    Graph { task: Option<EntityId>, scope: Option<ScopeChoice> },
    /// The Scopes page, with the panel its route opens, if any.
    Scopes(Option<ScopePanel>),
    /// A highlight's own page, where its lozenge and a step naming it lead in a browser.
    Anchor(EntityId),
    /// The companion view of the session it names, by the session's key or its full id
    /// (`subject::SessionName`): what the session holds, beside its chat, with none of the app's
    /// navigation (crates/fwd-web/src/companion.rs), and what is open over it.
    Session(SessionPage),
}

/// What the Scopes page's panel shows (`DECISIONS.md`, "A scope is created and edited in a side
/// panel opened from an Edit control; its name still leads to the filtered Tasks page").
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ScopePanel {
    /// A new scope's empty fields, where the "New scope" button leads.
    New,
    /// This scope's fields, to edit, where a row's Edit control leads.
    Edit(EntityId),
}

/// How many things a session's page keeps open, one over the other; past that the oldest goes.
const MOST_OPEN: usize = 8;

/// The address of a session's companion view: the session it shows, and the things open over it,
/// each once and [`MOST_OPEN`] at the most, so that a reload shows the same things and the
/// browser's Back undoes the last step. Each step ([`opening`](Self::opening), [`back`](Self::back),
/// [`closed`](Self::closed)) gives the page to go to, always the same session's.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct SessionPage {
    session: String,
    /// Oldest first: the last is the one that shows.
    open: Vec<EntityId>,
}

impl SessionPage {
    /// The page of `session` with nothing open over it.
    pub fn new(session: impl Into<String>) -> SessionPage {
        SessionPage { session: session.into(), open: Vec::new() }
    }

    /// The same session's page with `open` over it, oldest first: a thing named again is left out,
    /// and past [`MOST_OPEN`] the oldest are.
    fn holding(&self, open: impl IntoIterator<Item = EntityId>) -> SessionPage {
        let mut held: Vec<EntityId> = Vec::new();
        for thing in open {
            if !held.contains(&thing) {
                held.push(thing);
            }
        }
        held.drain(..held.len().saturating_sub(MOST_OPEN));
        SessionPage { session: self.session.clone(), open: held }
    }

    /// The name the page's address gives the session: its key, or its full id (`subject::SessionName`).
    pub fn session(&self) -> &str {
        &self.session
    }

    /// The things open over the page, oldest first: the last is the one that shows.
    pub fn open(&self) -> &[EntityId] {
        &self.open
    }

    /// The page once `thing` is opened over what is open; where `thing` is open already, the page
    /// gone back to it.
    pub fn opening(&self, thing: EntityId) -> SessionPage {
        let beneath = self.open.iter().take_while(|open| **open != thing).copied();
        self.holding(beneath.chain([thing]))
    }

    /// The page gone back one: to what is beneath the thing that shows, or to the page alone.
    pub fn back(&self) -> SessionPage {
        let beneath = self.open.split_last().map_or(&[][..], |(_, beneath)| beneath);
        SessionPage { session: self.session.clone(), open: beneath.to_vec() }
    }

    /// The page with nothing open over it.
    pub fn closed(&self) -> SessionPage {
        SessionPage::new(self.session.clone())
    }

    /// The page with each thing open by the id `current` gives it, opened again in the same order: one
    /// that is open by two ids is one, and what shows is still what was opened last.
    fn with_ids(&self, current: impl Fn(EntityId) -> EntityId) -> SessionPage {
        self.open.iter().fold(self.closed(), |page, thing| page.opening(current(*thing)))
    }
}

impl Route {
    /// The Inbox of the principal the page acts as.
    pub fn inbox() -> Route {
        Route::Inbox { whose: None }
    }

    /// The Questions page of the principal the page acts as, with `question`'s card selected, which
    /// shows there whomever it asks and whatever it is about: where a lozenge naming a question, or
    /// an answer to one, leads.
    pub fn question(question: EntityId) -> Route {
        Route::Questions { question: Some(question), whose: None, scope: None }
    }

    /// The Decisions page with `decision` in its panel: where a lozenge naming a ruling leads.
    pub fn decision(decision: EntityId) -> Route {
        Route::Decisions { decision: Some(decision), scope: None }
    }

    /// The Tasks page with `task` in its panel: where a link naming a task leads.
    pub fn task(task: EntityId) -> Route {
        Route::Tasks { task: Some(task), scope: None }
    }

    /// The Tasks page listing the tasks worked in `scope`: where a scope's name on the Scopes page
    /// and a scope's lozenge lead.
    pub fn scope_tasks(scope: EntityId) -> Route {
        Route::Tasks { task: None, scope: Some(ScopeChoice::Scope(scope)) }
    }

    /// The companion view of `session` with nothing open over it: where a link from outside the page
    /// to a session leads.
    pub fn session(session: impl Into<String>) -> Route {
        Route::Session(SessionPage::new(session))
    }

    /// The Tasks page with `task` in its panel, if any, its list keeping `scope`.
    pub fn tasks(task: Option<EntityId>, scope: Option<ScopeChoice>) -> Route {
        Route::Tasks { task, scope }
    }

    /// The one thing the route names: what its page shows of it, or the scope whose tasks the Tasks page
    /// lists, as a link to a scope leads there. None for a list, for a form, whatever it edits, and for a
    /// session's page.
    pub fn thing(&self) -> Option<EntityId> {
        match self {
            Route::Questions { question, .. } => *question,
            Route::Tasks { task: None, scope } => scope.and_then(ScopeChoice::scope),
            Route::Tasks { task, .. } | Route::Graph { task, .. } => *task,
            Route::Decisions { decision, .. } => *decision,
            Route::Anchor(id) => Some(*id),
            Route::Inbox { .. } | Route::NewTask { .. } | Route::Scopes(_) | Route::Session(_) => None,
        }
    }

    /// Whether the route's page lists by the header's scope choice: the Questions, Tasks (with
    /// the form for a new task too), Decisions and Graph pages.
    pub fn filtered(&self) -> bool {
        matches!(
            self,
            Route::Questions { .. }
                | Route::Tasks { .. }
                | Route::NewTask { .. }
                | Route::Decisions { .. }
                | Route::Graph { .. }
        )
    }

    /// The scope choice the route names. None on a page that does not list by scope, and on one
    /// that does when its route names none: a link that names a task or a ruling alone, or a page
    /// loaded on such a route, which the page fills in (crates/fwd-web/src/scope_filter/page_choice.rs,
    /// `follow`).
    pub fn scope(&self) -> Option<ScopeChoice> {
        match self {
            Route::Questions { scope, .. }
            | Route::Tasks { scope, .. }
            | Route::NewTask { scope }
            | Route::Decisions { scope, .. }
            | Route::Graph { scope, .. } => *scope,
            Route::Inbox { .. } | Route::Scopes(_) | Route::Anchor(_) | Route::Session(_) => None,
        }
    }

    /// The same route naming `choice` as its scope; the route of a page that does not list by
    /// scope as it is.
    pub fn with_scope(&self, choice: ScopeChoice) -> Route {
        let mut route = self.clone();
        match &mut route {
            Route::Questions { scope, .. }
            | Route::Tasks { scope, .. }
            | Route::NewTask { scope }
            | Route::Decisions { scope, .. }
            | Route::Graph { scope, .. } => *scope = Some(choice),
            Route::Inbox { .. } | Route::Scopes(_) | Route::Anchor(_) | Route::Session(_) => {}
        }
        route
    }

    /// The same route with each id it names put through `current`: what a route written before
    /// the project's records were renumbered, a bookmark or a link in a note, names now
    /// (crates/fwd-web/src/store.rs, `current`, which the shell redirects such a route by).
    pub fn with_ids(&self, current: impl Fn(EntityId) -> EntityId) -> Route {
        let one = |id: &Option<EntityId>| id.map(&current);
        let scope = |choice: &Option<ScopeChoice>| match choice {
            Some(ScopeChoice::Scope(id)) => Some(ScopeChoice::Scope(current(*id))),
            other => *other,
        };
        match self {
            Route::Inbox { whose } => Route::Inbox { whose: whose.clone() },
            Route::Questions { question, whose, scope: s } => {
                Route::Questions { question: one(question), whose: whose.clone(), scope: scope(s) }
            }
            Route::Tasks { task, scope: s } => Route::Tasks { task: one(task), scope: scope(s) },
            Route::NewTask { scope: s } => Route::NewTask { scope: scope(s) },
            Route::Decisions { decision, scope: s } => Route::Decisions { decision: one(decision), scope: scope(s) },
            Route::Graph { task, scope: s } => Route::Graph { task: one(task), scope: scope(s) },
            Route::Scopes(Some(ScopePanel::Edit(id))) => Route::Scopes(Some(ScopePanel::Edit(current(*id)))),
            Route::Scopes(panel) => Route::Scopes(*panel),
            Route::Anchor(id) => Route::Anchor(current(*id)),
            Route::Session(page) => Route::Session(page.with_ids(current)),
        }
    }

    /// Whether this route is `before` with a scope choice put in where `before` named none: the
    /// page filling in its choice, which leaves the page where it was.
    pub fn fills_in(&self, before: &Route) -> bool {
        before.scope().is_none() && self.scope().is_some_and(|choice| before.with_scope(choice) == *self)
    }

    pub fn hash(&self) -> String {
        let id = |id: &Option<EntityId>| id.map(|id| format!("/{}", id.to_base64())).unwrap_or_default();
        // What follows the path: whose page shows, then the scope, after one `?` and joined by `&`.
        let query = |whose: &Option<String>, scope: &Option<ScopeChoice>| {
            let pairs: Vec<String> = whose
                .iter()
                .map(|handle| format!("for={handle}"))
                .chain(scope.iter().map(|s| format!("scope={}", s.token())))
                .collect();
            if pairs.is_empty() {
                String::new()
            } else {
                format!("?{}", pairs.join("&"))
            }
        };
        match self {
            Route::Inbox { whose } => format!("#/inbox{}", query(whose, &None)),
            Route::Questions { question, whose, scope } => {
                format!("#/questions{}{}", id(question), query(whose, scope))
            }
            Route::Tasks { task, scope } => format!("#/tasks{}{}", id(task), query(&None, scope)),
            Route::NewTask { scope } => format!("#/tasks/new{}", query(&None, scope)),
            Route::Decisions { decision, scope } => format!("#/decisions{}{}", id(decision), query(&None, scope)),
            Route::Graph { task, scope } => format!("#/graph{}{}", id(task), query(&None, scope)),
            Route::Scopes(None) => "#/scopes".into(),
            Route::Scopes(Some(ScopePanel::New)) => "#/scopes/new".into(),
            Route::Scopes(Some(ScopePanel::Edit(scope))) => format!("#/scopes/{}/edit", scope.to_base64()),
            Route::Anchor(anchor) => format!("#/anchors/{}", anchor.to_base64()),
            Route::Session(SessionPage { session, open }) if open.is_empty() => format!("#/sessions/{session}"),
            Route::Session(SessionPage { session, open }) => {
                let open: Vec<String> = open.iter().map(|id| id.to_base64()).collect();
                format!("#/sessions/{session}?open={}", open.join(","))
            }
        }
    }

    /// The nav entry this route lights up.
    pub fn section(&self) -> &'static str {
        match self {
            Route::Inbox { .. } => "inbox",
            Route::Questions { .. } => "questions",
            Route::Tasks { .. } | Route::NewTask { .. } => "tasks",
            Route::Decisions { .. } => "decisions",
            Route::Graph { .. } => "graph",
            Route::Scopes(_) => "scopes",
            // No nav entry: a highlight is reached from what names it.
            Route::Anchor(_) => "anchors",
            // No nav entry: the companion view shows none of the app's navigation.
            Route::Session(_) => "sessions",
        }
    }

    /// The route a hash names (`#/tasks/<id>`), as [`Route::hash`] writes it; the Inbox for one that
    /// names no page.
    pub fn parse(hash: &str) -> Route {
        let path = hash.trim_start_matches('#').trim_start_matches('/');
        let (path, query) = path.split_once('?').unwrap_or((path, ""));
        let mut parts = path.split('/');
        let id = |s: Option<&str>| s.and_then(|s| s.parse::<EntityId>().ok());
        // The scope choice the route names, on a page that lists by scope; a word that is no
        // choice names none.
        let scope = query.split('&').find_map(|pair| pair.strip_prefix("scope=")).and_then(ScopeChoice::parse);
        // The handle of the principal whose Inbox or Questions page the route shows, when it names
        // one.
        let whose =
            query.split('&').find_map(|pair| pair.strip_prefix("for=")).filter(|h| !h.is_empty()).map(str::to_string);
        match parts.next() {
            Some("inbox") => Route::Inbox { whose },
            Some("questions") => Route::Questions { question: id(parts.next()), whose, scope },
            Some("tasks") => match parts.next() {
                Some("new") => Route::NewTask { scope },
                task => Route::Tasks { task: id(task), scope },
            },
            Some("decisions") => Route::Decisions { decision: id(parts.next()), scope },
            Some("graph") => Route::Graph { task: id(parts.next()), scope },
            Some("scopes") => match (parts.next(), parts.next()) {
                (Some("new"), _) => Route::Scopes(Some(ScopePanel::New)),
                (named, Some("edit")) => Route::Scopes(id(named).map(ScopePanel::Edit)),
                // A scope's own route, from when the Scopes page showed each scope's tasks beneath
                // it: those tasks, on the Tasks page.
                (named, _) => id(named).map_or(Route::Scopes(None), Route::scope_tasks),
            },
            // A highlight has a page; there is no list of them.
            Some("anchors") => id(parts.next()).map_or_else(Route::inbox, Route::Anchor),
            // A session's companion view. An id among those open that does not parse opens nothing.
            Some("sessions") => {
                let open = query.split('&').find_map(|pair| pair.strip_prefix("open=")).unwrap_or("");
                let open = open.split(',').filter_map(|thing| id(Some(thing)));
                parts
                    .next()
                    .filter(|session| SessionName::parse(session).is_ok())
                    .map_or_else(Route::inbox, |session| Route::Session(SessionPage::new(session).holding(open)))
            }
            _ => Route::inbox(),
        }
    }
}

/// What the scope filter keeps, by the scopes of the work each thing is part of: a task's scopes
/// are those it is worked in, a question's those it is about, a ruling's the one it governs.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ScopeChoice {
    /// Everything, whatever scopes it is part of, if any.
    All,
    /// What is part of no scope: the tasks worked in none, for one.
    NoScope,
    /// What is part of this scope, among others or alone: the tasks worked in it, for one.
    Scope(EntityId),
}

/// How "all scopes" and "no scope" are written in a route and in the select: words no scope's id
/// can be.
const ALL: &str = "all";
const NONE: &str = "none";
/// How a route wrote "no scope" until 2026-10-03, which still reads as it, so that a link made
/// before then opens on what it named.
const UNASSIGNED: &str = "unassigned";

impl ScopeChoice {
    /// Whether the filter keeps what is part of `scopes`, none for what is part of no scope: a
    /// scope keeps it when it is one of them, so that a task worked in several scopes is listed
    /// under each. (The Decisions page keeps the rulings that govern the whole project whatever the
    /// choice.)
    pub fn keeps(self, scopes: &[EntityId]) -> bool {
        match self {
            ScopeChoice::All => true,
            ScopeChoice::NoScope => scopes.is_empty(),
            ScopeChoice::Scope(chosen) => scopes.contains(&chosen),
        }
    }

    /// The scope chosen, when the choice is one scope.
    pub fn scope(self) -> Option<EntityId> {
        match self {
            ScopeChoice::Scope(id) => Some(id),
            ScopeChoice::All | ScopeChoice::NoScope => None,
        }
    }

    /// The choice as a route's `?scope=` and the select's options write it: the scope's id, or
    /// "all" or "none".
    pub fn token(self) -> String {
        match self {
            ScopeChoice::All => ALL.into(),
            ScopeChoice::NoScope => NONE.into(),
            ScopeChoice::Scope(id) => id.to_base64(),
        }
    }

    /// The choice `token` wrote, or wrote before 2026-10-03, or none for anything else.
    pub fn parse(token: &str) -> Option<ScopeChoice> {
        match token {
            ALL => Some(ScopeChoice::All),
            NONE | UNASSIGNED => Some(ScopeChoice::NoScope),
            id => id.parse().ok().map(ScopeChoice::Scope),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Route::{self, *};
    use super::ScopeChoice;
    use super::ScopePanel;
    use super::SessionPage;
    use ankurah::EntityId;

    /// An invented session's key.
    const SESSION: &str = "0e1f2a3b-4c5d-4e6f-8a9b-0c1d2e3f4a5b";

    /// The page of [`SESSION`] with the things `numbers` open over it, opened in that order.
    fn session_page(numbers: &[u8]) -> SessionPage {
        numbers.iter().fold(SessionPage::new(SESSION), |page, n| page.opening(thing(*n)))
    }

    fn thing(n: u8) -> EntityId {
        EntityId::from_bytes([n; 32])
    }

    /// The numbers of the things open over `page`, oldest first.
    fn open(page: &SessionPage) -> Vec<u8> {
        page.open().iter().map(|id| id.to_bytes()[0]).collect()
    }

    /// A route names the one thing its page shows; the Tasks page listing a scope's tasks names the scope,
    /// but the task where it shows one. A list, a form and a session's page, whatever is open over it,
    /// name nothing.
    #[test]
    fn a_route_names_the_thing_its_page_shows_and_a_scope_by_its_tasks() {
        let scope = Some(ScopeChoice::Scope(thing(2)));
        for (route, names) in [
            (Route::question(thing(1)), Some(1)),
            (Route::task(thing(1)), Some(1)),
            (Route::tasks(Some(thing(1)), scope), Some(1)),
            (Route::scope_tasks(thing(2)), Some(2)),
            (Route::decision(thing(1)), Some(1)),
            (Graph { task: Some(thing(1)), scope }, Some(1)),
            (Anchor(thing(1)), Some(1)),
            (Route::inbox(), None),
            (Questions { question: None, whose: None, scope }, None),
            (Tasks { task: None, scope: Some(ScopeChoice::All) }, None),
            (NewTask { scope }, None),
            (Decisions { decision: None, scope }, None),
            (Graph { task: None, scope }, None),
            (Scopes(None), None),
            (Scopes(Some(ScopePanel::Edit(thing(2)))), None),
            (Session(session_page(&[1])), None),
        ] {
            assert_eq!(route.thing(), names.map(thing), "{}", route.hash());
        }
    }

    #[test]
    fn a_route_naming_a_former_id_names_the_record_it_was_renumbered_to() {
        let (former, record, other) =
            (EntityId::from_bytes([1; 32]), EntityId::from_bytes([2; 32]), EntityId::from_bytes([3; 32]));
        let current = |id: EntityId| if id == former { record } else { id };
        let scope = |id| Some(ScopeChoice::Scope(id));
        assert_eq!(
            Tasks { task: Some(former), scope: scope(former) }.with_ids(current),
            Tasks { task: Some(record), scope: scope(record) }
        );
        assert_eq!(Anchor(former).with_ids(current), Anchor(record));
        assert_eq!(Scopes(Some(ScopePanel::Edit(former))).with_ids(current), Scopes(Some(ScopePanel::Edit(record))));
        let untouched = Questions { question: Some(other), whose: Some("claude".into()), scope: scope(other) };
        assert_eq!(untouched.with_ids(current), untouched, "a route naming current ids is left as it is");
    }

    /// Thing 2 had the id 1 before it was renumbered. It is open by that id alone; over another; over
    /// itself with another between, which is then gone back to; and beneath itself, where what was opened
    /// last still shows.
    #[test]
    fn a_thing_open_by_a_former_id_is_open_once_by_the_one_it_has_now_and_what_shows_still_shows() {
        let current = |id: EntityId| if id == thing(1) { thing(2) } else { id };
        for (opened, names) in [
            (&[1][..], &[2][..]),
            (&[3, 1], &[3, 2]),
            (&[2, 3, 1], &[2]),
            (&[1, 3, 2], &[2]),
            (&[1, 2, 3], &[2, 3]),
            (&[2, 3], &[2, 3]),
        ] {
            let now = Session(session_page(opened)).with_ids(current);
            assert_eq!(now, Session(session_page(names)), "{opened:?}");
        }
    }

    #[test]
    fn every_route_reads_back_as_it_was_written() {
        let (task, scope) = (EntityId::from_bytes([1; 32]), EntityId::from_bytes([2; 32]));
        for route in [
            Route::inbox(),
            Inbox { whose: Some("claude".into()) },
            Questions { question: None, whose: None, scope: None },
            Route::question(task),
            Questions { question: None, whose: Some("claude".into()), scope: None },
            Questions { question: Some(task), whose: Some("impl-alice".into()), scope: None },
            Questions { question: None, whose: None, scope: Some(ScopeChoice::Scope(scope)) },
            Questions { question: Some(task), whose: Some("claude".into()), scope: Some(ScopeChoice::NoScope) },
            Questions { question: None, whose: Some("claude".into()), scope: Some(ScopeChoice::All) },
            Tasks { task: None, scope: None },
            Route::task(task),
            Route::scope_tasks(scope),
            Tasks { task: Some(task), scope: Some(ScopeChoice::Scope(scope)) },
            Tasks { task: None, scope: Some(ScopeChoice::NoScope) },
            Tasks { task: Some(task), scope: Some(ScopeChoice::All) },
            NewTask { scope: None },
            NewTask { scope: Some(ScopeChoice::Scope(scope)) },
            NewTask { scope: Some(ScopeChoice::NoScope) },
            Decisions { decision: None, scope: None },
            Decisions { decision: Some(task), scope: None },
            Decisions { decision: None, scope: Some(ScopeChoice::Scope(scope)) },
            Decisions { decision: Some(task), scope: Some(ScopeChoice::NoScope) },
            Decisions { decision: None, scope: Some(ScopeChoice::All) },
            Graph { task: None, scope: None },
            Graph { task: Some(task), scope: None },
            Graph { task: None, scope: Some(ScopeChoice::Scope(scope)) },
            Graph { task: Some(task), scope: Some(ScopeChoice::Scope(scope)) },
            Graph { task: None, scope: Some(ScopeChoice::NoScope) },
            Graph { task: Some(task), scope: Some(ScopeChoice::All) },
            Scopes(None),
            Scopes(Some(ScopePanel::New)),
            Scopes(Some(ScopePanel::Edit(scope))),
            Anchor(task),
            Session(session_page(&[])),
            Session(session_page(&[1])),
            Session(session_page(&[1, 2, 3, 4, 5, 6, 7, 8])),
        ] {
            assert_eq!(Route::parse(&route.hash()), route, "{}", route.hash());
        }
    }

    #[test]
    fn the_four_pages_carry_one_scope_choice_after_the_rest_of_the_route() {
        let (item, scope) = (EntityId::from_bytes([1; 32]), EntityId::from_bytes([2; 32]));
        let (i, s) = (item.to_base64(), scope.to_base64());
        let chosen = ScopeChoice::Scope(scope);
        // The same words on every page: a scope's id, `none` or `all`.
        for (route, hash) in [
            (Tasks { task: None, scope: None }, "#/tasks".to_string()),
            (Route::task(item), format!("#/tasks/{i}")),
            (NewTask { scope: None }, "#/tasks/new".to_string()),
            (Route::decision(item), format!("#/decisions/{i}")),
            (Graph { task: Some(item), scope: None }, format!("#/graph/{i}")),
            (Route::question(item), format!("#/questions/{i}")),
        ] {
            assert!(route.filtered() && route.scope().is_none(), "{hash} names no scope");
            assert_eq!(route.hash(), hash);
            assert_eq!(route.with_scope(chosen).hash(), format!("{hash}?scope={s}"));
            assert_eq!(route.with_scope(ScopeChoice::NoScope).hash(), format!("{hash}?scope=none"));
            // As a link wrote it until 2026-10-03.
            assert_eq!(Route::parse(&format!("{hash}?scope=unassigned")), route.with_scope(ScopeChoice::NoScope));
            assert_eq!(route.with_scope(ScopeChoice::All).hash(), format!("{hash}?scope=all"));
            assert_eq!(Route::parse(&format!("{hash}?scope={s}")), route.with_scope(chosen));
            assert_eq!(route.with_scope(chosen).scope(), Some(chosen));
            // A word that is no choice names none, and the page fills in its own.
            assert_eq!(Route::parse(&format!("{hash}?scope=nonsense")), route);
        }
        // The Questions page carries it after whose questions show.
        let theirs = Questions { question: None, whose: Some("claude".into()), scope: Some(chosen) };
        assert_eq!(theirs.hash(), format!("#/questions?for=claude&scope={s}"));
        assert_eq!(Route::parse(&format!("#/questions?for=claude&scope={s}")), theirs);
        assert_eq!(Route::parse(&format!("#/questions?scope={s}&for=claude")), theirs, "in either order");
        // A scope's tasks, where its name and its lozenge lead, and a scope's route from before.
        assert_eq!(Route::scope_tasks(scope).hash(), format!("#/tasks?scope={s}"));
        assert_eq!(Route::parse(&format!("#/scopes/{s}")), Route::scope_tasks(scope));
        assert_eq!(Route::parse("#/nowhere"), Route::inbox());
        assert_eq!(NewTask { scope: Some(chosen) }.section(), "tasks");
        assert_eq!(Graph { task: Some(item), scope: Some(chosen) }.section(), "graph");
        assert_eq!(Route::decision(item).section(), "decisions");
    }

    #[test]
    fn the_inbox_the_scopes_page_a_highlights_page_and_a_sessions_companion_list_nothing_by_scope() {
        let (anchor, scope) = (EntityId::from_bytes([4; 32]), EntityId::from_bytes([2; 32]));
        for route in [
            Route::inbox(),
            Inbox { whose: Some("claude".into()) },
            Scopes(None),
            Scopes(Some(ScopePanel::Edit(scope))),
            Anchor(anchor),
            Session(session_page(&[1])),
        ] {
            assert!(!route.filtered(), "{}", route.hash());
            assert_eq!(route.with_scope(ScopeChoice::All), route, "{}", route.hash());
            assert_eq!(route.scope(), None);
        }
        assert_eq!(Route::parse("#/inbox?scope=all"), Route::inbox());
    }

    #[test]
    fn a_route_given_its_scope_is_the_same_place_but_a_route_with_another_is_not() {
        let (task, a, b) =
            (EntityId::from_bytes([1; 32]), EntityId::from_bytes([2; 32]), EntityId::from_bytes([3; 32]));
        let bare = Route::task(task);
        let filled = bare.with_scope(ScopeChoice::Scope(a));
        assert!(filled.fills_in(&bare));
        assert!(!bare.fills_in(&filled), "leaving a scope out is no filling in");
        assert!(!filled.fills_in(&filled));
        assert!(!bare.with_scope(ScopeChoice::Scope(b)).fills_in(&filled), "another scope moves the page");
        assert!(!Route::task(a).with_scope(ScopeChoice::All).fills_in(&bare), "and so does another task");
        assert!(!Graph { task: Some(task), scope: Some(ScopeChoice::All) }.fills_in(&bare), "and another page");
        assert!(!Route::inbox().fills_in(&Route::inbox()));
    }

    #[test]
    fn the_scopes_page_opens_its_panel_for_a_new_scope_or_one_to_edit() {
        let scope = EntityId::from_bytes([2; 32]);
        let s = scope.to_base64();
        assert_eq!(Scopes(Some(ScopePanel::New)).hash(), "#/scopes/new");
        assert_eq!(Scopes(Some(ScopePanel::Edit(scope))).hash(), format!("#/scopes/{s}/edit"));
        assert_eq!(Route::parse("#/scopes"), Scopes(None));
        assert_eq!(Route::parse("#/scopes/nonsense/edit"), Scopes(None), "an id that does not parse opens none");
        // Without `/edit`, a scope's id still leads to the tasks worked in it, as a click on its
        // name does (Daniel's ruling of 2026-09-26).
        assert_eq!(Route::parse(&format!("#/scopes/{s}")), Route::scope_tasks(scope));
        assert_eq!(Scopes(Some(ScopePanel::Edit(scope))).section(), "scopes");
    }

    #[test]
    fn a_question_has_a_route_of_its_own_under_the_questions_page() {
        let question = EntityId::from_bytes([3; 32]);
        let q = question.to_base64();
        assert_eq!(Route::question(question).hash(), format!("#/questions/{q}"));
        assert_eq!(Route::parse(&format!("#/questions/{q}")), Route::question(question));
        let own = Questions { question: None, whose: None, scope: None };
        assert_eq!(Route::parse("#/questions"), own);
        assert_eq!(Route::parse("#/questions/nonsense"), own, "an id that does not parse selects none");
        assert_eq!(Route::question(question).section(), "questions");
    }

    #[test]
    fn another_principals_inbox_or_questions_are_named_by_handle_after_the_rest_of_the_route() {
        let question = EntityId::from_bytes([3; 32]);
        let q = question.to_base64();
        let claude = || Some("claude".to_string());
        assert_eq!(Inbox { whose: claude() }.hash(), "#/inbox?for=claude");
        assert_eq!(Route::parse("#/inbox?for=claude"), Inbox { whose: claude() });
        assert_eq!(Questions { question: None, whose: claude(), scope: None }.hash(), "#/questions?for=claude");
        assert_eq!(
            Questions { question: Some(question), whose: claude(), scope: None }.hash(),
            format!("#/questions/{q}?for=claude")
        );
        assert_eq!(
            Route::parse(&format!("#/questions/{q}?for=claude")),
            Questions { question: Some(question), whose: claude(), scope: None }
        );
        // The nav's links name no one, and neither does an empty `for`: the page shows the acting
        // principal's own, and follows the header's `as` when it changes.
        assert_eq!(Route::parse("#/inbox"), Route::inbox());
        assert_eq!(Route::inbox().hash(), "#/inbox");
        assert_eq!(Route::parse("#/inbox?for="), Route::inbox());
        assert_eq!(Route::parse("#/questions?for="), Questions { question: None, whose: None, scope: None });
        // `for` names whose Inbox or Questions page shows, and nothing on any other page.
        assert_eq!(Route::parse("#/tasks?for=claude"), Tasks { task: None, scope: None });
        assert_eq!(Route::parse("#/nowhere?for=claude"), Route::inbox());
        assert_eq!(Inbox { whose: claude() }.section(), "inbox");
        assert_eq!(Questions { question: None, whose: claude(), scope: None }.section(), "questions");
    }

    #[test]
    fn a_session_is_named_by_its_key_or_its_issuer_and_key_and_otherwise_the_route_names_no_page() {
        assert_eq!(Route::session(SESSION).hash(), format!("#/sessions/{SESSION}"));
        assert_eq!(Route::session("a:b").hash(), "#/sessions/a:b");
        assert_eq!(Route::parse("#/sessions/a:b"), Route::session("a:b"));
        for nothing in ["", "/", "/one%20session", "/one session", "/a:b:c", "/a:", "/:b"] {
            let nothing = &format!("#/sessions{nothing}");
            assert_eq!(Route::parse(nothing), Route::inbox(), "{nothing}");
        }
    }

    /// The page of a session with things open over it, as a hash writes it: ids with commas
    /// between them, oldest first.
    #[test]
    fn what_is_open_over_a_session_reads_from_its_route_each_thing_once_and_the_eight_newest_at_the_most() {
        let read = |written: &str| match Route::parse(&format!("#/sessions/{SESSION}{written}")) {
            Session(page) => {
                assert_eq!(page.session(), SESSION, "{written}");
                open(&page)
            }
            other => panic!("{written} names {other:?}"),
        };
        let ids = |numbers: &[u8]| numbers.iter().map(|n| thing(*n).to_base64()).collect::<Vec<_>>().join(",");
        assert_eq!(Session(session_page(&[2, 1])).hash(), format!("#/sessions/{SESSION}?open={}", ids(&[2, 1])));
        assert_eq!(read(&format!("?open={}", ids(&[2, 1]))), [2, 1]);
        assert_eq!(read(&format!("?open={}", ids(&[1, 2, 1, 3]))), [1, 2, 3], "a repeat is dropped");
        assert_eq!(read(&format!("?open={},nonsense,,{}", ids(&[1]), ids(&[2]))), [1, 2], "and so is no id");
        assert_eq!(read(&format!("?open={}", ids(&[1, 2, 3, 4, 5, 6, 7, 8, 9]))), [2, 3, 4, 5, 6, 7, 8, 9]);
        for nothing in ["", "?", "?open=", "?open=nonsense"] {
            assert!(read(nothing).is_empty(), "{nothing}");
        }
    }

    /// The steps a person makes on a session's page, each from what was open before it.
    #[test]
    fn a_step_over_a_sessions_page_opens_one_more_goes_back_to_one_beneath_or_closes_all_and_stays_on_the_session() {
        let page = session_page(&[1, 2, 3]);
        let steps = [
            ("from the page alone", session_page(&[]).opening(thing(1)), vec![1]),
            ("from the list, alone, whatever was open", page.closed().opening(thing(4)), vec![4]),
            ("from the panel, over what is there", page.opening(thing(4)), vec![1, 2, 3, 4]),
            ("the thing that shows already", page.opening(thing(3)), vec![1, 2, 3]),
            ("a thing beneath: back to it", page.opening(thing(1)), vec![1]),
            (
                "a ninth: the oldest goes",
                session_page(&[1, 2, 3, 4, 5, 6, 7, 8]).opening(thing(9)),
                vec![2, 3, 4, 5, 6, 7, 8, 9],
            ),
            ("back one", page.back(), vec![1, 2]),
            ("back from the only one", session_page(&[1]).back(), vec![]),
            ("back with nothing open", session_page(&[]).back(), vec![]),
            ("closed", page.closed(), vec![]),
        ];
        for (step, after, left) in steps {
            assert_eq!(open(&after), left, "{step}");
            assert_eq!(after.session(), SESSION, "{step}");
        }
    }

    /// A session of any issuer, named in full: its page keeps that name whatever is opened over it, gone
    /// back to or closed, reads back with what is open, takes a thing's present id for a former one, and is
    /// no thing of its own.
    #[test]
    fn a_session_named_in_full_keeps_its_name_whatever_is_open_over_its_page() {
        let named = format!("zed9:{SESSION}");
        let page = SessionPage::new(&named).opening(thing(1)).opening(thing(2));
        for (page, left) in [(page.clone(), vec![1, 2]), (page.back(), vec![1]), (page.closed(), vec![])] {
            assert_eq!((page.session(), open(&page)), (named.as_str(), left.clone()));
            assert_eq!(Route::parse(&Session(page.clone()).hash()), Session(page.clone()), "{left:?}");
            assert_eq!(Session(page).thing(), None, "{left:?}");
        }
        let current = |id: EntityId| if id == thing(1) { thing(3) } else { id };
        let now = SessionPage::new(&named).opening(thing(3)).opening(thing(2));
        assert_eq!(Session(page).with_ids(current), Session(now));
    }

    #[test]
    fn a_highlight_has_a_page_of_its_own_and_no_list() {
        let anchor = EntityId::from_bytes([4; 32]);
        let a = anchor.to_base64();
        assert_eq!(Anchor(anchor).hash(), format!("#/anchors/{a}"));
        assert_eq!(Route::parse(&format!("#/anchors/{a}")), Anchor(anchor));
        assert_eq!(Route::parse("#/anchors"), Route::inbox(), "no list of highlights");
        assert_eq!(Route::parse("#/anchors/nonsense"), Route::inbox());
        assert_eq!(Anchor(anchor).section(), "anchors");
    }
}
