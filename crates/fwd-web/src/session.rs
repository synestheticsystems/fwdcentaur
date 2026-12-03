//! The browser's ephemeral node, the connection to the node that hosts the page's project, and who
//! is acting through it.
//!
//! Two hosts boot it. The local daemon (`daemon.rs`) admits whoever reaches it, so the page names
//! its project and the principal it acts as in its own address. The cloud server (`cloud.rs`,
//! feature `cloud`) admits a signed-in person to their own projects only, so the page's node
//! presents that person's session token with every request and acts as their principal. Either
//! way the boot opens a fresh IndexedDB database for the project, connects to that project's
//! socket, waits for the node to join the host's system and finish initializing, opens the
//! project's graph, through which every read and write goes (`fwd_core::project_graph`),
//! remembers the project for this tab and installs the reactive_graph bridge (`open`).

#[cfg(feature = "cloud")]
mod cloud;
#[cfg(not(feature = "cloud"))]
mod daemon;
mod restarts;
mod writing;

#[cfg(feature = "cloud")]
pub use cloud::{boot, page_address, refresh_projects, BootFailure};
#[cfg(all(feature = "cloud", feature = "wallboard"))]
pub use cloud::{wallboard_node_cloud, WallboardNodeError};
#[cfg(not(any(feature = "cloud", feature = "wallboard")))]
pub use daemon::boot;
#[cfg(all(not(feature = "cloud"), feature = "wallboard"))]
pub use daemon::wallboard_node;
#[cfg(not(feature = "cloud"))]
pub use daemon::{page_address, refresh_projects};
pub use restarts::{booted_on, follow_restarts, newer_build, reload};
pub use writing::while_writing;

use crate::route::Route;
use ankurah::{EntityId, Node};
use ankurah_signals::{CurrentObserver, ReactiveGraphObserver};
use ankurah_storage_indexeddb_wasm::IndexedDBStorageEngine;
use ankurah_websocket_client_wasm::WebsocketClient;
use fwd_core::model::PrincipalView;
use fwd_core::project_graph::ProjectGraph;
use leptos::prelude::*;
use send_wrapper::SendWrapper;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, OnceLock};
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::{spawn_local, JsFuture};
use web_sys::window;

/// The policy agent of the page's node: the local daemon admits every request, and the cloud
/// server's JwtAgent checks each against its policy, so the page's node takes that policy from the
/// server and attaches the session's token to what it sends.
#[cfg(not(feature = "cloud"))]
type Agent = ankurah::PermissiveAgent;
#[cfg(feature = "cloud")]
type Agent = ankurah_jwt_auth::JwtAgent;
/// What the page's node presents with each request, as its agent takes it.
type Credential = <Agent as ankurah::policy::PolicyAgent>::ContextData;

static NODE: OnceLock<Node<IndexedDBStorageEngine, Agent>> = OnceLock::new();
static GRAPH: OnceLock<ProjectGraph> = OnceLock::new();
static CLIENT: OnceLock<SendWrapper<WebsocketClient>> = OnceLock::new();
static PROJECT: OnceLock<HostedProject> = OnceLock::new();
static PROJECTS: OnceLock<ArcRwSignal<Vec<HostedProject>>> = OnceLock::new();
static LOCKED: OnceLock<bool> = OnceLock::new();
static ACTING: OnceLock<ArcRwSignal<Option<PrincipalView>>> = OnceLock::new();
/// What the wallboard's node presents for the page's whole life: set with the node, and read when
/// the wallboard opens the graph once the host answers.
#[cfg(feature = "wallboard")]
static CREDENTIAL: OnceLock<SendWrapper<Credential>> = OnceLock::new();

/// The project this tab last opened, so a page opened without `?p=` returns to it. Written only
/// once the project has opened: a project the host cannot open is never remembered, so a reload
/// does not keep returning to it.
const CHOSEN: &str = "fwd.web.project";

const NO_PROJECTS: &str = "No projects yet: run `fwd init` in a repository.";

/// A project the page's host offers, as its project list reports it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostedProject {
    pub id: String,
    pub name: String,
    /// Why the host could not open it, when it could not.
    pub error: Option<String>,
}

/// The project's graph, which every read and transaction goes through: the one `boot` opened once
/// the node had joined the host and finished initializing. Valid once `boot` has returned `Ok`.
pub fn graph() -> ProjectGraph {
    GRAPH.get().expect("the page has not booted").clone()
}

pub fn client() -> WebsocketClient {
    (**CLIENT.get().expect("client not booted")).clone()
}

/// The project this page shows.
pub fn project() -> HostedProject {
    PROJECT.get().cloned().unwrap_or(HostedProject { id: String::new(), name: String::new(), error: None })
}

/// Every project the host offers, as last read.
pub fn projects() -> Vec<HostedProject> {
    project_list().get_untracked()
}

/// Every project the host offers, as a signal the header's selector redraws from: read at boot,
/// and again by `refresh_projects`, so a project registered while the page is open appears.
pub fn project_list() -> ArcRwSignal<Vec<HostedProject>> {
    PROJECTS.get_or_init(|| ArcRwSignal::new(Vec::new())).clone()
}

/// Replaces the project list with `list` when it changed.
fn keep_projects(list: Vec<HostedProject>) {
    let projects = project_list();
    if projects.with_untracked(|current| *current != list) {
        projects.set(list);
    }
}

/// True when the page was opened pinned to one project (`?lock=1`: the VS Code webview shows its
/// window's project only), so the header offers no other. The VS Code webview is the only page
/// opened so, which makes this how the page knows it runs there: a task then opens filling the
/// page, with a Back control on its panel, since VS Code gives the page no back button of its own
/// (`back.rs`).
pub fn locked() -> bool {
    LOCKED.get().copied().unwrap_or(false)
}

/// Who is acting: everything the page writes (a comment, a reply, a move, a start, a mark read) is
/// attributed to this principal; the Inbox and the Questions page open on theirs, and "mine" on the
/// Tasks page keeps the tasks assigned to them. Another principal's inbox or questions show without
/// switching it, from those pages' own selector, only to look (`whose.rs`; docs/DECISIONS.md, D104,
/// "The Questions and Inbox pages open on the viewer's own, and show one other principal's at a
/// time only to look"). A signal, so the header's picker can switch it (the CLI's `--as`) on a page
/// the local daemon serves; on a cloud page it is the signed-in person's principal throughout.
pub fn acting() -> ArcRwSignal<Option<PrincipalView>> {
    ACTING.get_or_init(|| ArcRwSignal::new(None)).clone()
}

/// The acting principal's id, untracked (for event handlers).
pub fn me() -> Option<EntityId> {
    acting().get_untracked().map(|p| p.id())
}

/// Records that the page wrote as `me` just now (`fwd_core::dormancy::wrote`), as the CLI records
/// it after each command that writes work or changes a principal, so that an agent the page acts as
/// is never listed as dormant while it writes from here (docs/DECISIONS.md, D123): each write the
/// page makes but marking notifications read or dismissed calls it once the write has succeeded.
/// The write was made whatever becomes of the stamp, so a stamp that fails is logged rather than
/// shown: it moves the principal in no picker until its next write stamps it.
pub fn wrote(me: EntityId) {
    spawn_local(async move {
        if let Err(e) = fwd_core::dormancy::wrote(&graph(), me).await {
            tracing::warn!("could not record that {} wrote from this page: {e}", me.to_base64());
        }
    });
}

/// Shows another project: the page loads again with the new `?p=`, which boots a fresh node on
/// that project's socket, at its inbox (and the tab remembers the project once it has opened).
/// `?as=` is left behind: a principal is someone's part in one project, so the new page acts as
/// that project's person until the header's picker says otherwise.
pub fn switch_project(id: &str) {
    if let Some(url) = address(id, &Route::inbox().hash()) {
        load(&url);
    }
}

/// The address of the page showing the project `id` names, at `hash`: this page's own, with the new
/// `?p=` and without `?as=`.
fn address(id: &str, hash: &str) -> Option<String> {
    let w = window()?;
    let params = web_sys::UrlSearchParams::new_with_str(&w.location().search().unwrap_or_default()).ok()?;
    params.set(fwd_core::route::PROJECT_PARAM, id);
    params.delete("as");
    let path = w.location().pathname().unwrap_or_else(|_| "/".into());
    let query: String = params.to_string().into();
    Some(format!("{path}?{query}{hash}"))
}

/// The address of `route` on the page of the project `id` names: where a link to a record of
/// another project leads, so that the record shows in its own project, as choosing that project in
/// the header and then the record would show it. None on a page pinned to its project (`?lock=1`,
/// the VS Code webview), which shows no other.
pub fn url_in(id: &str, route: &Route) -> Option<String> {
    if locked() {
        return None;
    }
    address(id, &route.hash())
}

/// Loads `url` in place of the page.
pub fn load(url: &str) {
    if let Some(w) = window() {
        let _ = w.location().set_href(url);
    }
}

/// Why the page's node did not start, for the host to put in its own words.
enum Unstarted {
    /// The browser refused the IndexedDB database the node keeps its copy in.
    NoStorage(String),
    /// The browser would not open the socket, in its words, which a cloud page never shows or logs:
    /// they may name the socket's address, which carries the server's ticket.
    NoSocket(#[cfg_attr(feature = "cloud", allow(dead_code))] String),
    /// The page had already started its node.
    Twice,
}

/// Why the page's node did not open its project, for the host to put in its own words.
enum Unopened {
    Unstarted(Unstarted),
    /// The node's join, its initialization or the graph's opening failed, in Ankurah's words.
    NotJoined(String),
    /// None of that finished within the deadline the host set.
    Late,
}

impl From<Unstarted> for Unopened {
    fn from(unstarted: Unstarted) -> Unopened {
        Unopened::Unstarted(unstarted)
    }
}

/// Opens the page's node on `project`, under `agent`: a fresh IndexedDB database, the socket at
/// `socket`, and the graph opened with `credential` once the node has joined the host and finished
/// initializing, within `within_ms`. Then keeps them, and the project, for the page's life,
/// remembers the project for this tab, and lets every Ankurah signal read inside a Leptos closure
/// register a dependency.
async fn open(
    project: HostedProject,
    agent: Agent,
    socket: &str,
    credential: Credential,
    within_ms: i32,
) -> Result<(), Unopened> {
    let storage = IndexedDBStorageEngine::open(&fresh_database(&project.id).await)
        .await
        .map_err(|e| Unstarted::NoStorage(e.to_string()))?;
    let node = Node::new(Arc::new(storage), agent);
    let client = WebsocketClient::new(node.clone(), socket).map_err(|e| Unstarted::NoSocket(e.to_string()))?;
    let graph = join(&node, credential, &project.id, within_ms).await?;
    #[cfg(feature = "cloud")]
    let graph = graph.with_write_gate(connected(&client));
    if let Some(session) = window().and_then(|w| w.session_storage().ok().flatten()) {
        let _ = session.set_item(CHOSEN, &project.id);
    }
    NODE.set(node).map_err(|_| Unstarted::Twice)?;
    GRAPH.set(graph).map_err(|_| Unstarted::Twice)?;
    CLIENT.set(SendWrapper::new(client)).map_err(|_| Unstarted::Twice)?;
    PROJECT.set(project).map_err(|_| Unstarted::Twice)?;
    CurrentObserver::set(ReactiveGraphObserver::new());
    Ok(())
}

/// Whether the page's socket is up now, which a cloud page's graph holds its writes to
/// (`ProjectGraph::with_write_gate`). The page's node keeps nothing durable, and the server, not a
/// daemon on this machine, keeps the records: a change committed while the socket is down would live
/// in the page's memory alone, and go with it.
#[cfg(feature = "cloud")]
fn connected(client: &WebsocketClient) -> Arc<dyn Fn() -> bool + Send + Sync> {
    use ankurah::signals::Peek;
    let state = client.connection_state();
    Arc::new(move || state.peek().to_string() == "Connected")
}

/// The wallboard's node: one ephemeral browser node for the page's whole life, on the project
/// `project_id` names, under `agent`, presenting `credential`. Its connector starts even while the
/// host does not answer, since the connector retries. Unlike `boot`, it lists no projects, acts as
/// no principal, sets no deadline for joining and never reloads for a new build. Its IndexedDB
/// database is a cache for this page load, not a durable node's store.
#[cfg(feature = "wallboard")]
async fn start_wallboard(
    project_id: &str,
    agent: Agent,
    socket: &str,
    credential: Credential,
) -> Result<(), Unstarted> {
    let storage = IndexedDBStorageEngine::open(&fresh_database(project_id).await)
        .await
        .map_err(|e| Unstarted::NoStorage(e.to_string()))?;
    let node = Node::new(Arc::new(storage), agent);
    let client = WebsocketClient::new(node.clone(), socket).map_err(|e| Unstarted::NoSocket(e.to_string()))?;
    NODE.set(node).map_err(|_| Unstarted::Twice)?;
    CLIENT.set(SendWrapper::new(client)).map_err(|_| Unstarted::Twice)?;
    CREDENTIAL.set(SendWrapper::new(credential)).map_err(|_| Unstarted::Twice)?;
    // The wallboard lists no projects, so it knows the project by no name, and shows none.
    let project = HostedProject { id: project_id.into(), name: String::new(), error: None };
    PROJECT.set(project).map_err(|_| Unstarted::Twice)?;
    CurrentObserver::set(ReactiveGraphObserver::new());
    Ok(())
}

/// Waits, with no deadline, for the wallboard's node to join the host's system, then opens the
/// project's graph with what the node presents. A host that answers later admits this same node and
/// connector, and once they are set up an ordinary disconnect replaces neither.
#[cfg(feature = "wallboard")]
pub async fn wallboard_graph() -> Result<(), String> {
    let node = NODE.get().ok_or("The wallboard node has not started")?;
    let kept = CREDENTIAL.get().ok_or("The wallboard node has not started")?;
    let credential = Credential::clone(&**kept);
    node.system.wait_system_ready().await.map_err(|e| e.to_string())?;
    let context = node.context_async(credential).await.map_err(|e| e.to_string())?;
    let graph = ProjectGraph::open(context, project_uuid(&project().id)?).await.map_err(|e| e.to_string())?;
    GRAPH.set(graph).map_err(|_| "The wallboard graph already opened".to_string())
}

/// The UUID a project's id names, as the host's project list and the wallboard's configuration
/// give it.
fn project_uuid(id: &str) -> Result<uuid::Uuid, String> {
    id.parse().map_err(|_| format!("`{id}` is not a project's id"))
}

/// The project the URL names (with its error, when the host could not open it), else the one this
/// tab last opened when the host has it open, else the first one that opened. A page pinned to a
/// project the daemon does not host says so rather than showing another.
fn choose(
    projects: &[HostedProject],
    named: Option<&str>,
    remembered: Option<&str>,
    locked: bool,
) -> Result<HostedProject, String> {
    let hosted = |id: &str| projects.iter().find(|p| p.id == id).cloned();
    if let Some(id) = named {
        if let Some(project) = hosted(id) {
            return Ok(project);
        }
        if locked {
            return Err(format!(
                "The daemon does not host the project {id}. Run `fwd ui` in one of its repositories to open it."
            ));
        }
    }
    if let Some(project) = remembered.and_then(hosted).filter(|p| p.error.is_none()) {
        return Ok(project);
    }
    projects.iter().find(|p| p.error.is_none()).or(projects.first()).cloned().ok_or_else(|| NO_PROJECTS.to_string())
}

/// The project this tab last opened, as `open` remembered it.
fn remembered() -> Option<String> {
    let session = window()?.session_storage().ok().flatten()?;
    session.get_item(CHOSEN).ok().flatten().filter(|v| !v.is_empty())
}

/// A new, empty IndexedDB database for this load, and the ones nobody uses any more deleted.
///
/// The page is an ephemeral node of its host, so there is nothing worth persisting, and a cache
/// that outlives the host has shown stale live-query members after a restart. Every load therefore
/// names its own database (the project's id and a random suffix; two tabs never share one) and
/// holds a Web Lock named after it for as long as the page lives. At boot the page lists the
/// project's databases and deletes those whose lock it can take, which is exactly the set no open
/// tab is using. This tab's previous name (a reload) is remembered in `sessionStorage`, never
/// shared.
async fn fresh_database(project: &str) -> String {
    let prefix = format!("fwd-{project}-");
    let name = format!("{prefix}{}", random_suffix());
    if let Some(w) = window() {
        if let Some(session) = w.session_storage().ok().flatten() {
            let _ = session.set_item("fwd.web.db", &name);
        }
        hold_lock(&w, &name);
        sweep_unused(&w, &prefix, &name).await;
    }
    name
}

fn random_suffix() -> String {
    let uuid = window()
        .and_then(|w| js_sys::Reflect::get(&w, &"crypto".into()).ok())
        .and_then(|crypto| call(&crypto, "randomUUID", &[]))
        .and_then(|v| v.as_string());
    uuid.map(|u| u.replace('-', ""))
        .unwrap_or_else(|| format!("{:x}{:x}", js_sys::Date::now() as u64, (js_sys::Math::random() * 1e12) as u64))
}

/// `object.method(args...)`, or `None` when the browser has no such method. The Web Locks and
/// `indexedDB.databases()` APIs are reached this way rather than through web-sys bindings whose
/// names have moved between versions.
fn call(object: &JsValue, method: &str, args: &[&JsValue]) -> Option<JsValue> {
    let f: js_sys::Function = js_sys::Reflect::get(object, &method.into()).ok()?.dyn_into().ok()?;
    let result = match args {
        [] => f.call0(object),
        [a] => f.call1(object, a),
        [a, b] => f.call2(object, a, b),
        [a, b, c] => f.call3(object, a, b, c),
        _ => return None,
    };
    result.ok()
}

fn lock_manager(w: &web_sys::Window) -> Option<JsValue> {
    let navigator = js_sys::Reflect::get(w, &"navigator".into()).ok()?;
    js_sys::Reflect::get(&navigator, &"locks".into()).ok().filter(|v| !v.is_undefined() && !v.is_null())
}

/// `navigator.locks.request(name, () => new Promise(() => {}))`: held until the page unloads.
fn hold_lock(w: &web_sys::Window, name: &str) {
    let Some(locks) = lock_manager(w) else { return };
    let never =
        Closure::<dyn FnMut(JsValue) -> js_sys::Promise>::new(|_lock: JsValue| js_sys::Promise::new(&mut |_, _| {}));
    let _ = call(&locks, "request", &[&name.into(), never.as_ref()]);
    never.forget();
}

/// Deletes every database of this project's prefix whose lock is free: the databases of tabs
/// that are gone. `ifAvailable` makes the request answer at once with `null` when another tab
/// holds the lock, so a live tab is never touched.
async fn sweep_unused(w: &web_sys::Window, prefix: &str, keep: &str) {
    let Some(locks) = lock_manager(w) else { return };
    let Ok(idb) = js_sys::Reflect::get(w, &"indexedDB".into()) else { return };
    let Some(listing) = call(&idb, "databases", &[]) else { return };
    let Ok(listing) = JsFuture::from(js_sys::Promise::from(listing)).await else { return };
    let names: Vec<String> = js_sys::Array::from(&listing)
        .iter()
        .filter_map(|info| js_sys::Reflect::get(&info, &"name".into()).ok().and_then(|n| n.as_string()))
        .filter(|n| n.starts_with(prefix) && n != keep)
        .collect();
    for name in names {
        let options = js_sys::Object::new();
        let _ = js_sys::Reflect::set(&options, &"ifAvailable".into(), &JsValue::TRUE);
        let victim = name.clone();
        let on_lock = Closure::once_into_js(move |lock: JsValue| -> js_sys::Promise {
            if lock.is_null() || lock.is_undefined() {
                return js_sys::Promise::resolve(&JsValue::NULL);
            }
            wasm_bindgen_futures::future_to_promise(async move {
                if let Err(e) = IndexedDBStorageEngine::cleanup(&victim).await {
                    tracing::warn!("could not delete the unused page database {victim}: {e}");
                }
                Ok(JsValue::NULL)
            })
        });
        if let Some(request) = call(&locks, "request", &[&name.into(), &options.into(), &on_lock]) {
            let _ = JsFuture::from(js_sys::Promise::from(request)).await;
        }
    }
}

const POLL_STEP_MS: i32 = 50;

/// Waits, at most `within_ms`, for the node to join the host's system over the socket, then to
/// finish its own initialization and open the graph of project `id` with `credential`, which it
/// returns. A joined node is not initialized yet (its synchronous `context` refuses until it is),
/// and `wait_system_ready` has no timeout of its own and only resolves over the socket, so the
/// waits run as one task while this polls, since the wasm executor offers no select.
async fn join(
    node: &Node<IndexedDBStorageEngine, Agent>,
    credential: Credential,
    id: &str,
    within_ms: i32,
) -> Result<ProjectGraph, Unopened> {
    let uuid = project_uuid(id).map_err(Unopened::NotJoined)?;
    // None while waiting, then the graph or the reason there is none.
    let outcome: Rc<RefCell<Option<Result<ProjectGraph, String>>>> = Rc::new(RefCell::new(None));
    spawn_local({
        let outcome = outcome.clone();
        let node = node.clone();
        async move {
            let result = async {
                node.system.wait_system_ready().await.map_err(|e| e.to_string())?;
                let context = node.context_async(credential).await.map_err(|e| e.to_string())?;
                ProjectGraph::open(context, uuid).await.map_err(|e| e.to_string())
            };
            *outcome.borrow_mut() = Some(result.await);
        }
    });
    for _ in 0..(within_ms / POLL_STEP_MS) {
        let done = outcome.borrow_mut().take();
        if let Some(result) = done {
            return result.map_err(Unopened::NotJoined);
        }
        sleep_ms(POLL_STEP_MS).await;
    }
    Err(Unopened::Late)
}

pub async fn sleep_ms(ms: i32) {
    let promise = js_sys::Promise::new(&mut |resolve, _reject| {
        if let Some(w) = window() {
            let _ = w.set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, ms);
        }
    });
    let _ = JsFuture::from(promise).await;
}

/// Tells whoever embeds the page how it is doing, so a host can put things right: a `fwd:state`
/// event on the window whose `detail` is `failed` when the page could not boot or stopped on an
/// error, and otherwise its connection's state (`Connected`, `Connecting`, `Error`, `Closed`) each
/// time that changes. The VS Code webview's bridge listens: when the connection drops it has the
/// extension register the page's origin with the daemon again (a restarted daemon has forgotten
/// it), and a command that opens a page that failed, or lost the daemon, loads it afresh. In a
/// browser tab nothing listens.
pub fn announce(state: &str) {
    let Some(w) = window() else { return };
    let init = web_sys::CustomEventInit::new();
    init.set_detail(&JsValue::from_str(state));
    if let Ok(event) = web_sys::CustomEvent::new_with_event_init_dict("fwd:state", &init) {
        let _ = w.dispatch_event(&event);
    }
}

/// Asks whoever embeds the page to show the highlight `anchor` in an editor, and answers whether
/// it took the request. In the VS Code webview a click on a highlight reveals its lines in the
/// editor (docs/DECISIONS.md, "A highlight's page in the browser shows only the highlighted
/// text", 2026-09-28), but the page does not call the VS Code API itself: it sends a `fwd:reveal`
/// event on its window, whose `detail` is the anchor's id, and the webview's bridge takes it by
/// cancelling the event and handing the extension a `reveal` message. A file a message names at a
/// version (`fwd_core::file_mention`) is asked for at that `version`, written after the id and an
/// at-sign as the message's text stores it, so that the editor opens the file at that commit, the
/// index's copy, or the file on disk. In a browser tab nothing listens, and the page shows the
/// highlight's own page instead.
pub fn reveal(anchor: EntityId, version: Option<&fwd_core::file_mention::Version>) -> bool {
    let Some(w) = window() else { return false };
    let init = web_sys::CustomEventInit::new();
    let detail = match version {
        Some(version) => format!("{}@{version}", anchor.to_base64()),
        None => anchor.to_base64(),
    };
    init.set_detail(&JsValue::from_str(&detail));
    init.set_cancelable(true);
    let Ok(event) = web_sys::CustomEvent::new_with_event_init_dict("fwd:reveal", &init) else { return false };
    // `dispatch_event` answers false once a listener cancelled the event.
    w.dispatch_event(&event).is_ok_and(|went_on| !went_on)
}

/// True when the URL has `?debug=1`: the pages then show how many live queries their rows hold.
pub fn debug() -> bool {
    query_param("debug").is_some_and(|v| v == "1")
}

fn query_param(name: &str) -> Option<String> {
    let search = window()?.location().search().ok()?;
    let params = web_sys::UrlSearchParams::new_with_str(&search).ok()?;
    params.get(name).filter(|s| !s.is_empty())
}
