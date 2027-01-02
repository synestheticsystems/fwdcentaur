//! The page: a Claude Code session's companion view, which has none of the app's navigation
//! (`companion.rs`), or the shell: the top bar (brand, the project and its selector, the scope the
//! Questions, Tasks, Decisions and Graph pages list by, nav with the live count of what waits on
//! the acting principal, the acting principal, the voice messages are read aloud in, the
//! connection state), above it the bar that offers a newer page once the page's host has restarted on a
//! newer build, the page the route selects, and the one preview every lozenge on the page shows
//! (`lozenges.rs`).

// What the page shows differently by who serves it: what it calls its host, its start, who acts, the way
// to a new project and the way out of a page that did not start. Each of the two modules has the same pieces.
#[cfg(feature = "cloud")]
pub mod cloud;
#[cfg(feature = "cloud")]
pub use cloud as host;
#[cfg(not(feature = "cloud"))]
pub mod daemon;
#[cfg(not(feature = "cloud"))]
pub use daemon as host;

use crate::cards::Notifications;
use crate::kept_query::{given_up, GivenUp};
use crate::route::{self, Route};
use crate::scope_filter::{self, HeaderScope, PageScope};
use crate::session::{self, graph};
use crate::{anchors, back, companion, decisions, graph, inbox, lozenges, questions, scopes, tasks};
use crate::{clock, speech, store, waiting};
use ankurah::signals::Get as AnkurahGet;
use ankurah::EntityId;
use fwd_core::model::NotificationView;
use fwd_core::query::with_id;
use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

#[component]
pub fn App() -> impl IntoView {
    let route = route::route();
    // Whoever embeds the page hears each change of its connection (`session::announce`), and a
    // page left open across a restart onto a newer build, or that may show a change that was not
    // saved, says so (`ReloadBar`), on either page.
    Effect::new(move |_| session::announce(&session::client().connection_state().get().to_string()));
    session::follow_restarts();
    // The companion view of the session its route names, or the shell; a move within the shell
    // leaves it as it is.
    let session = Memo::new({
        let route = route.clone();
        move |_| match route.get() {
            Route::Session(page) => Some(page.session().to_string()),
            _ => None,
        }
    });
    move || match session.get() {
        Some(session) => view! { <companion::Companion session=session/> }.into_any(),
        None => view! { <Shell/> }.into_any(),
    }
}

/// The app's pages under its header, with the standing queries every one of them reads.
#[component]
fn Shell() -> impl IntoView {
    if let Err(reason) = store::open() {
        return view! { <BootError reason=reason/> }.into_any();
    }
    let route = route::route();
    // The page component changes only when the section does; a selection change inside a
    // section reaches it as a signal, so filters, zoom and drafts survive a click.
    let section = Memo::new({
        let route = route.clone();
        move |_| route.get().section()
    });
    let selected = Memo::new({
        let route = route.clone();
        move |_| match route.get() {
            Route::Tasks { task: s, .. } | Route::Graph { task: s, .. } | Route::Decisions { decision: s, .. } => s,
            _ => None,
        }
    });
    // The scope the Questions, Tasks, Decisions and Graph pages list by, one choice for the four,
    // which each of their routes carries, and the one the links to them carry.
    let scope = scope_filter::follow(route.clone());
    // A route naming an id a record had before it was renumbered, from a bookmark or a note, is
    // put in place of by the route naming the record now, as the daemon answers for each id of the
    // route that the page lists no record by (`store::current`): one naming two may be replaced
    // twice.
    Effect::new({
        let route = route.clone();
        move |_| {
            let here = route.get();
            if store::standing_loaded() {
                let now = here.with_ids(store::current);
                if now != here {
                    back::remember_renumbered(&here, &now);
                    route::replace(now);
                }
            }
        }
    });
    // Whether the Tasks page's panel holds the form for a new task.
    let new_task = Memo::new({
        let route = route.clone();
        move |_| matches!(route.get(), Route::NewTask { .. })
    });
    // The question the Questions page selects, where a lozenge naming it leads.
    let question = Memo::new({
        let route = route.clone();
        move |_| match route.get() {
            Route::Questions { question, .. } => question,
            _ => None,
        }
    });
    // Whose Inbox or Questions page shows: the handle of the principal the route names, or none
    // for the principal the page acts as.
    let whose = Memo::new({
        let route = route.clone();
        move |_| match route.get() {
            Route::Inbox { whose } | Route::Questions { whose, .. } => whose,
            _ => None,
        }
    });
    // What the Scopes page's panel shows: a new scope, or one to edit.
    let scope_panel = Memo::new({
        let route = route.clone();
        move |_| match route.get() {
            Route::Scopes(panel) => panel,
            _ => None,
        }
    });
    // The highlight whose page shows.
    let anchor = Memo::new(move |_| match route.get() {
        Route::Anchor(anchor) => Some(anchor),
        _ => None,
    });
    clock::keep_time();
    view! {
        <div class="shell">
            <ReloadBar/>
            <Header scope=scope/>
            <main class="main">
                {move || match section.get() {
                    "tasks" => view! { <tasks::TasksPage selected=selected scope=scope new_task=new_task/> }.into_any(),
                    "decisions" => view! { <decisions::DecisionsPage selected=selected scope=scope/> }.into_any(),
                    "graph" => view! { <graph::GraphPage selected=selected scope=scope/> }.into_any(),
                    "scopes" => view! { <scopes::Scopes panel=scope_panel/> }.into_any(),
                    "questions" => view! { <questions::Questions routed=question whose=whose scope=scope/> }.into_any(),
                    "anchors" => view! { <anchors::AnchorPage id=anchor/> }.into_any(),
                    _ => view! { <inbox::Inbox whose=whose scope=scope/> }.into_any(),
                }}
            </main>
            <lozenges::LozengePreview/>
        </div>
    }
    .into_any()
}

/// The top bar. `scope` is the scope choice of the Questions, Tasks, Decisions and Graph pages, which
/// the select after the project's shows and the nav's links to those pages carry, so that it
/// follows the person from one to another, through the Inbox and the Scopes page too.
#[component]
fn Header(scope: PageScope) -> impl IntoView {
    view! {
        <header class="topbar">
            <div class="brand">
                <span class="mark">"fwd"</span>
                <ProjectPicker/>
                <host::NewProjectLink/>
                <HeaderScope chosen=scope.listed/>
            </div>
            <nav class="nav">
                <NavLink to=Route::inbox() label="Inbox" scope=scope/>
                <WaitingBadge/>
                <NavLink to=Route::Questions { question: None, whose: None, scope: None } label="Questions" scope=scope/>
                <NavLink to=Route::tasks(None, None) label="Tasks" scope=scope/>
                <NavLink to=Route::Decisions { decision: None, scope: None } label="Decisions" scope=scope/>
                <NavLink to=Route::Graph { task: None, scope: None } label="Graph" scope=scope/>
                <NavLink to=Route::Scopes(None) label="Scopes" scope=scope/>
            </nav>
            <div class="topbar-right">
                <host::Acting/>
                <VoicePicker/>
                <Connection/>
            </div>
        </header>
    }
}

/// The bar above the header that says why the page should be loaded again ([`asks_to_reload`]), with
/// the button that does it. It never loads the page by itself, since a reload loses whatever is typed
/// and not sent yet.
#[component]
pub fn ReloadBar() -> impl IntoView {
    reload_bar(session::may_hold_unsaved(), given_up(), session::newer_build())
}

/// The bar, drawn by whether the page may hold an `unsaved` change, by the live queries `given_up` and by
/// the `newer` build there is.
pub fn reload_bar(
    unsaved: ArcRwSignal<bool>,
    given_up: ArcRwSignal<GivenUp>,
    newer: ArcRwSignal<Option<String>>,
) -> impl IntoView {
    move || {
        let asked = asks_to_reload(unsaved.get(), given_up.get(), newer.get(), session::locked());
        asked.map(|ReloadAsked { says, builds }| {
            view! {
                <div class="reload-bar" role="status" title=builds>
                    <span class="reload-bar-text">{says}</span>
                    <ReloadPage/>
                </div>
            }
        })
    }
}

/// The button that loads the page again, or in the VS Code webview, whose page comes with the extension,
/// the window (`session::reload`).
#[component]
pub fn ReloadPage() -> impl IntoView {
    view! {
        <button
            class="btn primary tiny"
            title="Anything typed and not sent yet is lost"
            on:click=move |_| session::reload()
        >
            {reload_label(session::locked())}
        </button>
    }
}

/// What the button that loads the page again says, the page being `locked` to its project in the VS Code
/// webview or not.
fn reload_label(locked: bool) -> &'static str {
    if locked {
        "Reload window"
    } else {
        "Reload page"
    }
}

/// What the bar that asks for a reload says.
#[derive(Debug, PartialEq, Eq)]
struct ReloadAsked {
    says: String,
    /// The bar's tooltip, which names the page's build and its host's, where they differ.
    builds: Option<String>,
}

/// Why the page should be loaded again, if it should. First, that it may show a change the server
/// does not have, `unsaved` (`session::may_hold_unsaved`): the page then saves nothing more, and a
/// newer build, which the same reload loads, can go unsaid. Else, that a live query `given_up`
/// has failed again (`kept_query.rs`), at the server or on the page: what it shows may be untrue now,
/// where a page of an older build is only older. Else, that the page's host runs a build other than
/// the one the page booted against, `newer` (`session::follow_restarts`), so that a page
/// left open across the restart does not go on showing the old build's page unnoticed. In the VS Code
/// webview, whose page is `locked` to its project, the page comes with the extension, so the bar
/// offers to reload the window instead (`session::reload`).
fn asks_to_reload(unsaved: bool, given_up: GivenUp, newer: Option<String>, locked: bool) -> Option<ReloadAsked> {
    if unsaved {
        return Some(ReloadAsked {
            says: "The connection was lost while a change was being saved, so this page may show a change that was \
                   not saved. It saves nothing more until you reload it. Then look whether your last change is there."
                .to_string(),
            builds: None,
        });
    }
    if given_up.any_failed_again() {
        return Some(ReloadAsked {
            says: "This page may be out of date: some of it could not be loaded. It keeps trying. If this message \
                   stays, reload the page."
                .to_string(),
            builds: None,
        });
    }
    let build = newer?;
    let host = host::HOST_NOUN;
    let says = if locked {
        format!(
            "The {host} restarted on a newer build of fwd since this view opened. This view's page comes \
             with the extension: reload the window to load the extension's newer page."
        )
    } else {
        format!("The {host} restarted on a newer build of fwd since this page loaded, and serves a newer page.")
    };
    let builds = Some(format!("This page came from {}; the {host} now runs {build}.", session::booted_on()));
    Some(ReloadAsked { says, builds })
}

/// A link in the nav to the page `to` leads to, naming no task and no one else's page: with the
/// scope choice links carry, when that page lists by scope and there is one.
#[component]
fn NavLink(to: Route, label: &'static str, scope: PageScope) -> impl IntoView {
    let route = route::route();
    let section = to.section();
    let href = move || scope.linked.get().map_or_else(|| to.hash(), |choice| to.with_scope(choice).hash());
    view! {
        <a href=href class="navlink" class:active=move || route.get().section() == section>{label}</a>
    }
}

/// How many things wait on the acting principal: the rows of Waiting on you on their inbox, not
/// their unread notifications (D137; on 2026-10-03 the badge counted 212 unread notifications while
/// eleven things waited on Daniel). Its query is opened per principal, so switching the picker
/// mounts a fresh badge with a fresh query.
#[component]
fn WaitingBadge() -> impl IntoView {
    move || session::acting().get().map(|p| view! { <WaitingFor me=p.id()/> })
}

/// [`WaitingBadge`] for `me`: one query of their requests, read or not (`waiting::requests_selection`),
/// sorted once at each change as the Inbox sorts them (`waiting.rs`), so the badge counts the rows
/// the page shows, and what they answered from the messages they wrote (`waiting::answers`). It
/// shows once the daemon has answered the standing queries, which say what each request is about,
/// and the query of their messages: before, a request about something not arrived yet, or a
/// question already answered, would count as waiting.
#[component]
fn WaitingFor(me: EntityId) -> impl IntoView {
    let query = with_id(&waiting::requests_selection(), me)
        .ok()
        .and_then(|selection| graph().query::<NotificationView>(selection).ok());
    let notifications = query.map_or_else(Notifications::none, Notifications::of);
    let (answered, answers_loaded) = waiting::answers(me);
    let waiting = Memo::new(move |_| {
        if !(store::standing_loaded() && answers_loaded.get()) {
            return 0;
        }
        answered.with(|answered| waiting::sorted_now(&notifications.all(), me, answered, None).waiting())
    });
    move || {
        let n = waiting.get();
        (n > 0).then(|| view! { <span class="badge" title=format!("{n} waiting on you: the rows of Waiting on you in your inbox")>{n}</span> })
    }
}

/// The card a page shows instead of its project: why, and (unless the page is pinned to one
/// project) a link to every other project the daemon has open, since the header and its
/// selector never appear.
#[component]
pub fn BootError(reason: String) -> impl IntoView {
    let current = session::project().id;
    let others: Vec<session::HostedProject> = if session::locked() {
        Vec::new()
    } else {
        session::projects().into_iter().filter(|p| p.error.is_none() && p.id != current).collect()
    };
    view! {
        <div class="boot-error">
            <h1>"fwd"</h1>
            <p>{reason}</p>
            {(!others.is_empty())
                .then(|| {
                    view! {
                        <p>
                            "Other projects: "
                            {others
                                .into_iter()
                                .map(|p| view! { <a href=format!("?{}={}", fwd_core::route::PROJECT_PARAM, p.id)>{p.name}</a> " " })
                                .collect::<Vec<_>>()}
                        </p>
                    }
                })}
            <host::WayOut/>
        </div>
    }
}

/// Which project the page shows, among every project the daemon hosts. Choosing another reloads
/// the page on that project's graph. The selector is always there (Daniel, 2026-09-26: "I want a
/// project selector in the web UI"), even with one project; only a page pinned to one project
/// (the VS Code webview, `?lock=1`) shows the name alone. The daemon's list is read again when
/// the selector takes the focus or is opened, and every 30 seconds while the page is in view, so
/// a project registered after the page opened appears without a reload; the options change in
/// place and the page's own project stays the one selected. One the daemon could not open shows
/// disabled, with its reason on hover.
#[component]
fn ProjectPicker() -> impl IntoView {
    let current = session::project();
    if session::locked() {
        return view! { <span class="ws" title="project">{current.name}</span> }.into_any();
    }
    let refresh = move || spawn_local(session::refresh_projects());
    let in_view = || web_sys::window().and_then(|w| w.document()).is_some_and(|d| !d.hidden());
    if let Ok(every) = set_interval_with_handle(
        move || {
            if in_view() {
                refresh();
            }
        },
        std::time::Duration::from_secs(30),
    ) {
        on_cleanup(move || every.clear());
    }
    let projects = session::project_list();
    let options = move || {
        projects
            .get()
            .into_iter()
            .map(|p| {
                let selected = p.id == current.id;
                let label = if p.error.is_some() { format!("{} (could not open)", p.name) } else { p.name.clone() };
                view! {
                    <option value=p.id.clone() selected=selected disabled=p.error.is_some() title=p.error.clone()>
                        {label}
                    </option>
                }
            })
            .collect::<Vec<_>>()
    };
    let on_change = move |ev: leptos::ev::Event| session::switch_project(&event_target_value(&ev));
    view! {
        <select class="project" title="project" on:change=on_change on:focus=move |_| refresh() on:mousedown=move |_| refresh()>
            {options}
        </select>
    }
    .into_any()
}

/// The voice the inbox reads a message aloud in (Shift twice), a setting of this browser. Hidden
/// while the browser offers no English voice.
#[component]
fn VoicePicker() -> impl IntoView {
    let voices = speech::voices();
    let chosen = speech::chosen();
    move || {
        let voices = voices.get();
        if voices.is_empty() {
            return None;
        }
        let speaking = speech::effective(&voices, chosen.get().as_deref());
        let options = voices
            .into_iter()
            .map(|name| {
                let selected = speaking.as_deref() == Some(name.as_str());
                view! { <option value=name.clone() selected=selected>{name.clone()}</option> }
            })
            .collect::<Vec<_>>();
        Some(view! {
            <label class="acting" title="The voice the inbox reads a message aloud in: press Shift twice">
                <span class="acting-label">"voice"</span>
                <select on:change=move |ev| speech::choose(event_target_value(&ev))>
                    <option value="" selected=speaking.is_none()>"browser default"</option>
                    {options}
                </select>
            </label>
        })
    }
}

#[component]
fn Connection() -> impl IntoView {
    connection_mark(|| session::client().connection_state().get().to_string())
}

/// What the header shows of a connection whose own state is `state`.
pub fn connection_mark(state: impl Fn() -> String + Send + 'static) -> impl IntoView {
    move || {
        let state = shown_connection(state(), given_up().get());
        let class = format!("conn conn-{}", state.to_lowercase());
        view! { <span class=class title=state.clone()>{state.clone()}</span> }
    }
}

/// What the header calls a connection in `state`: a page that is connected and not told of every change
/// has yet to be connected again as it was, so the header says that it is still connecting.
fn shown_connection(state: String, given_up: GivenUp) -> String {
    if state == "Connected" && given_up.any() {
        "Connecting".to_string()
    } else {
        state
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The bar shows nothing until the page may hold a change that was not saved, and then says so,
    /// that nothing more is saved, and how to go on, with the button that loads the page again.
    #[test]
    fn the_bar_asks_for_a_reload_once_the_page_may_show_a_change_that_was_not_saved() {
        let bar = |unsaved| {
            let (unsaved, newer) = (ArcRwSignal::new(unsaved), ArcRwSignal::new(None));
            Owner::new().with(|| reload_bar(unsaved, given_up(), newer).to_html())
        };
        assert!(!bar(false).contains("reload-bar"), "{}", bar(false));
        let drawn = bar(true);
        for said in [
            "class=\"reload-bar\"",
            "this page may show a change that was not saved",
            "saves nothing more",
            "Reload page</button>",
        ] {
            assert!(drawn.contains(said), "no `{said}`: {drawn}");
        }
    }

    /// What the bar says, and its tooltip, on a page that holds nothing unsaved and whose host now runs
    /// the build `0.0.1-12.g2222222`.
    fn offer_of_newer_build(locked: bool) -> (String, String) {
        let newer = Some("0.0.1-12.g2222222".to_string());
        let asked = asks_to_reload(false, GivenUp::default(), newer, locked).expect("the newer build is offered");
        (asked.says, asked.builds.expect("the tooltip names both builds"))
    }

    /// The page the daemon serves says that the daemon restarted, and in the VS Code webview, whose page
    /// the extension brings, that the window is what to reload.
    #[cfg(not(feature = "cloud"))]
    #[test]
    fn the_daemons_page_says_that_the_daemon_runs_a_newer_build() {
        let builds = "This page came from an unnamed build; the daemon now runs 0.0.1-12.g2222222.";
        let in_a_tab = "The daemon restarted on a newer build of fwd since this page loaded, and serves a newer page.";
        assert_eq!(offer_of_newer_build(false), (in_a_tab.to_string(), builds.to_string()));
        assert_eq!(reload_label(false), "Reload page");
        let in_vs_code = "The daemon restarted on a newer build of fwd since this view opened. This view's page comes \
                          with the extension: reload the window to load the extension's newer page.";
        assert_eq!(offer_of_newer_build(true), (in_vs_code.to_string(), builds.to_string()));
        assert_eq!(reload_label(true), "Reload window");
    }

    /// The page of a server that people sign in to has no daemon to speak of, and is never in VS Code.
    #[cfg(feature = "cloud")]
    #[test]
    fn a_hosted_page_says_that_the_server_runs_a_newer_build() {
        let says = "The server restarted on a newer build of fwd since this page loaded, and serves a newer page.";
        let builds = "This page came from an unnamed build; the server now runs 0.0.1-12.g2222222.";
        assert_eq!(offer_of_newer_build(false), (says.to_string(), builds.to_string()));
        assert_eq!(reload_label(false), "Reload page");
    }

    /// A page that may hold an unsaved change says that before a newer build, which comes with the same
    /// reload; with neither, the bar asks for nothing.
    #[test]
    fn the_bar_offers_a_newer_build_unless_an_unsaved_change_comes_first() {
        let (fine, newer) = (GivenUp::default(), Some("0.0.1-12.g2222222".to_string()));
        assert_eq!(asks_to_reload(false, fine, None, false), None);
        assert_eq!(asks_to_reload(true, fine, newer, false), asks_to_reload(true, fine, None, false));
    }

    /// A page of which some could not be loaded again says so before it offers a newer build, and after
    /// it has said that it may hold an unsaved change. One whose lists are being asked for again for the
    /// first time does not ask for a reload, which it will most likely not need.
    #[test]
    fn the_bar_says_that_the_page_may_be_out_of_date_once_a_list_has_failed_again() {
        let newer = || Some("0.0.1-12.g2222222".to_string());
        let (once, again) = (GivenUp::of(1, 0), GivenUp::of(2, 1));
        assert_eq!(asks_to_reload(false, once, None, false), None);
        let asked = asks_to_reload(false, again, newer(), false).expect("the page says so");
        assert!(asked.says.starts_with("This page may be out of date: some of it could not be loaded."), "{asked:?}");
        assert_eq!(asked.builds, None);
        let unsaved = asks_to_reload(true, GivenUp::default(), None, false);
        assert_eq!(asks_to_reload(true, again, newer(), false), unsaved);
    }

    /// The header says that the page is connected only while it is told of every change, and passes on
    /// every other state of the connection as it is.
    #[test]
    fn the_header_says_connected_only_while_every_list_follows() {
        let shown = |state: &str, given_up| shown_connection(state.to_string(), given_up);
        assert_eq!(shown("Connected", GivenUp::default()), "Connected");
        assert_eq!(shown("Connected", GivenUp::of(1, 0)), "Connecting");
        assert_eq!(shown("Connected", GivenUp::of(1, 1)), "Connecting");
        assert_eq!(shown("Error", GivenUp::of(1, 1)), "Error");
    }
}
