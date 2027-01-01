//! The wallboard: a dedicated display of one configured project's graph, with no routes, actions or
//! editors (docs/design/wallboard.md). Where the page comes from decides how it learns its project
//! and joins that project's host: the module `host` names does that, in its `start`, and everything
//! drawn after it is here.
// main.rs lets what only the app uses go unused in the wallboard's build; the wallboard's own code may not.
#![warn(dead_code)]

use crate::{graph, session, store};
use ankurah::signals::Get as AnkurahGet;
use ankurah::EntityId;
use fwd_core::model::TaskStatus;
use fwd_core::rules::{self, NotReadyReason, Readiness, TaskSnapshot};
use leptos::prelude::*;

#[cfg(feature = "cloud")]
mod hosted;
#[cfg(not(feature = "cloud"))]
mod launched;
mod settings;
#[cfg(feature = "cloud")]
use hosted as host;
#[cfg(not(feature = "cloud"))]
use launched as host;
pub use settings::{Presentation, Settings, TaskSelection};

/// What the wallboard reads beside its tasks and their relations: the scopes, the assignees' handles
/// and the counts of messages its cards show. It shows no anchors or decisions, so it opens none.
const READS: [store::Collection; 3] =
    [store::Collection::Scopes, store::Collection::Principals, store::Collection::Messages];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Availability {
    pub held: bool,
    pub blocked: bool,
    pub dependency_issue: bool,
    pub unknown: bool,
}

impl Availability {
    /// What holds back the task `id`, given its `status`, none for one that does not read, and its
    /// prerequisites as readiness weighs them (`store::dependencies`), wherever each leads: one of
    /// another project blocks until it is done there, and one that cannot be followed here is a
    /// prerequisite to check.
    pub fn of(id: EntityId, status: Option<TaskStatus>, dependencies: &[rules::Dependency]) -> Self {
        let mut availability = Self { held: status == Some(TaskStatus::OnHold), ..Self::default() };
        // Of a status only on hold holds a task back here, since the card says the status itself; and a
        // task's own date decides whether it is drawn at all. Only prerequisites are left to weigh, so no
        // date is given to judge, and the present that would judge one goes unread.
        let card = TaskSnapshot { id, status: TaskStatus::Open, not_before: None };
        match rules::readiness(&card, dependencies, 0) {
            Readiness::Ready => {}
            Readiness::Unknown(_) => availability.unknown = true,
            Readiness::NotReady(reasons) => {
                for reason in reasons {
                    match reason {
                        NotReadyReason::BlockedBy(_) | NotReadyReason::BlockedByTaskIn { .. } => {
                            availability.blocked = true
                        }
                        NotReadyReason::DependencyClosed(_, _)
                        | NotReadyReason::DependencyClosedIn { .. }
                        | NotReadyReason::DependencyNotHeld(_) => availability.dependency_issue = true,
                        NotReadyReason::Status(_) | NotReadyReason::NotYetDue(_) => {}
                    }
                }
            }
        }
        availability
    }
    pub fn quiet(&self) -> bool {
        self.held || self.blocked
    }
    /// The chips that say what holds the task back: all but its hold, which its card says as its status.
    pub fn labels(&self) -> Vec<&'static str> {
        [(self.blocked, "Blocked"), (self.dependency_issue, "Check dependency"), (self.unknown, "Dependency unknown")]
            .into_iter()
            .filter_map(|(show, label)| show.then_some(label))
            .collect()
    }
}

#[wasm_bindgen::prelude::wasm_bindgen(module = "/src/wallboard/wallboard-theme.mjs")]
extern "C" {
    #[wasm_bindgen(js_name = configureTheme)]
    fn configure_theme(settings: &str);
}

#[wasm_bindgen::prelude::wasm_bindgen(module = "/src/wallboard/wallboard-diagnostics.mjs")]
extern "C" {
    #[wasm_bindgen(js_name = markBoot)]
    fn mark_boot(stage: &str);
}

/// Whether `state`, of the page's connection, is that of one that is up.
fn is_up(state: &impl ToString) -> bool {
    state.to_string() == "Connected"
}

/// How long the wallboard shows why it has no configuration before it asks for it again.
const CONFIGURATION_RETRY_MS: i32 = 3_000;

/// How far the wallboard's start has come: the host's `start` moves it on, and the page draws it.
#[derive(Clone, Copy)]
struct Opening {
    presentation: RwSignal<Presentation>,
    /// Whether the page's node has started, so that it has a connection to ask after.
    node_started: RwSignal<bool>,
    /// Set once, when the store opens: the task selection its query binds for the page's lifetime.
    opened: RwSignal<Option<TaskSelection>>,
    /// Why the wallboard shows no graph yet, once something kept it from one.
    trouble: RwSignal<Option<String>>,
    /// Since when the connection has been down, on a host whose wallboard says so, in milliseconds
    /// since the epoch.
    offline_since: RwSignal<Option<i64>>,
}

impl Opening {
    fn new() -> Self {
        Self {
            presentation: RwSignal::new(Presentation::default()),
            node_started: RwSignal::new(false),
            opened: RwSignal::new(None),
            trouble: RwSignal::new(None),
            offline_since: RwSignal::new(None),
        }
    }

    /// Asks `load` for the host's configuration until it gives one, puts its presentation on the
    /// screen, and gives what says where the project is and which of its tasks to show.
    async fn configure<Source>(
        self,
        load: impl AsyncFn() -> Result<(Source, Settings), String>,
    ) -> (Source, TaskSelection) {
        mark_boot("mounted");
        let (source, settings) = loop {
            match load().await {
                Ok(configuration) => break configuration,
                Err(why) => {
                    self.trouble.set(Some(why));
                    session::sleep_ms(CONFIGURATION_RETRY_MS).await;
                }
            }
        };
        mark_boot("configuration");
        configure_theme(&settings.json().to_string());
        self.presentation.set(settings.presentation);
        self.trouble.set(None);
        (source, settings.selection)
    }

    /// Opens the project's graph on the tasks `selection` chooses, once the page's node has started,
    /// however long the node takes to join its host.
    async fn open_graph(self, selection: TaskSelection) -> Result<(), String> {
        mark_boot("node");
        self.node_started.set(true);
        session::wallboard_graph().await?;
        store::open_with(store::Tasks::Selected(selection.predicate()), &READS)?;
        mark_boot("context");
        self.opened.set(Some(selection));
        Ok(())
    }

    /// Whether the graph is open (tracked).
    fn is_open(self) -> bool {
        self.opened.with(Option::is_some)
    }

    /// Whether the page's node is connected to its host (tracked).
    fn is_connected(self) -> bool {
        self.node_started.get() && is_up(&session::client().connection_state().get())
    }
}

#[component]
pub fn Wallboard() -> impl IntoView {
    let opening = Opening::new();
    // What the host shows of its own while the wallboard starts, and whether that stands in place of
    // the wallboard's own words.
    let (host_view, host_speaks) = host::start(opening);
    let Opening { presentation, opened, trouble, offline_since, .. } = opening;
    let ready = move || opening.is_open();
    let connected = move || opening.is_connected();
    view! {
        <main class="wallboard" data-theme="dark-aubergine" data-ready=move || ready().to_string()>
            {move || opened.get().map(|selection| view! {
                <graph::WallboardGraph presentation=presentation selection=selection offline_since=offline_since/>
            })}
            {host_view}
            {move || (!ready() && !host_speaks()).then(|| view! {
                <p class="wallboard-wait">{move || trouble.get().unwrap_or_else(|| "Waiting for graph…".into())}</p>
            })}
            <span class="wallboard-connection" hidden=host_speaks class:offline=move || !connected()
                role="status" aria-live="polite" data-connected=move || connected().to_string()>
                {move || host::connection_words(ready(), connected(), offline_since.get())}
            </span>
        </main>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn availability_distinguishes_holds_blockers_closed_and_missing_prerequisites_wherever_they_are() {
        use rules::Dependency::{Elsewhere, Here, NotHeld};
        let id = EntityId::from_bytes([1; 32]);
        let prerequisite = EntityId::from_bytes([2; 32]);
        let elsewhere = |status| Elsewhere { task: prerequisite, project: "beta".into(), status };
        for status in TaskStatus::all() {
            let held = status == TaskStatus::OnHold;
            let availability = Availability::of(id, Some(status), &[]);
            assert_eq!(availability, Availability { held, ..Availability::default() }, "{status:?}");
        }
        assert_eq!(Availability::of(id, None, &[]), Availability::default(), "a status that does not read");
        let open = |dependencies: &[rules::Dependency]| Availability::of(id, Some(TaskStatus::Open), dependencies);
        let held = |dependencies: &[rules::Dependency]| Availability::of(id, Some(TaskStatus::OnHold), dependencies);
        assert_eq!(open(&[Here(prerequisite, Some(TaskStatus::Done))]), Availability::default());
        assert_eq!(open(&[elsewhere(TaskStatus::Done)]), Availability::default(), "done there");
        for status in [TaskStatus::Proposed, TaskStatus::Open, TaskStatus::InProgress, TaskStatus::InReview] {
            assert_eq!(open(&[Here(prerequisite, Some(status))]).labels(), ["Blocked"]);
            assert_eq!(open(&[elsewhere(status)]).labels(), ["Blocked"], "{status:?} there");
        }
        let on_hold = held(&[]);
        assert!(on_hold.held && on_hold.quiet() && on_hold.labels().is_empty(), "its card's status says on hold");
        let both = held(&[Here(prerequisite, Some(TaskStatus::Open))]);
        assert_eq!(both.labels(), ["Blocked"]);
        assert!(both.held && both.quiet());
        for status in [TaskStatus::Cancelled, TaskStatus::Rejected] {
            for issue in [open(&[Here(prerequisite, Some(status))]), open(&[elsewhere(status)])] {
                assert_eq!(issue.labels(), ["Check dependency"]);
                assert!(!issue.quiet());
            }
        }
        let unfollowed = open(&[NotHeld(prerequisite)]);
        assert_eq!(unfollowed.labels(), ["Check dependency"], "one the node does not hold blocks as one to check");
        let unknown = open(&[Here(prerequisite, None)]);
        assert_eq!(unknown.labels(), ["Dependency unknown"]);
        assert!(!unknown.quiet());
    }
}
