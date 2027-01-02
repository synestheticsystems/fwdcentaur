//! What the tools that an MCP endpoint marks read-only are called with, what they are to find, and the one
//! record they may write: what the test of what a marked tool of the daemon's endpoint writes (tests/mcp.rs)
//! shares with the one of a hosted endpoint (src/mcp/assistant/tests/marked_read_only.rs).

use super::records::{differing, Records};
use ankurah::EntityId;
use anyhow::{Context as _, Result};
use fwd_core::intentions;
use fwd_core::memories::{self, Actor, NewMemory};
use fwd_core::model::{ActiveHourView, AgentRole, MessagePriority, ScopeStatus};
use fwd_core::ops::{self, CreateDecision, CreateScope, CreateTask, MessageContext};
use fwd_core::project_graph::ProjectGraph;
use fwd_core::working_set::Holder;
use rmcp::model::Tool;
use serde_json::{json, Map, Value};
use std::collections::BTreeSet;

const TITLE: &str = "Retry on disconnect";
/// The comment on the task, by whose words the daemon's search finds it.
pub const COMMENT: &str = "By Friday.";
const LABEL: &str = "reads";
const AREA: &str = "process";
const DECISION: &str = "Only reads are retried";
const QUESTION: &str = "Which line?";

/// What the marked tools are called with: the project, by its name, and a record of each kind they name one of,
/// by its id.
pub struct MarkedToolArguments {
    project: &'static str,
    task: String,
    /// A comment on the task, which is a step of it too.
    message: String,
    scope: String,
    /// Attached to the scope.
    decision: String,
    intention: String,
    /// Attached to an agent that is none of the callers.
    memory: String,
    /// The principal that made the others.
    by: String,
}

/// What stands in the project about one caller, by ids, for a marked tool to find.
pub struct CallersOwn {
    pub principal: EntityId,
    /// Assigned to the caller by another, which owes the caller a notification.
    pub task: EntityId,
    /// Asked of the caller by another, which owes the caller a second one.
    pub asked_of_it: EntityId,
    /// Asked by the caller of that other.
    asked_by_it: EntityId,
    intention: EntityId,
    /// Attached to the caller.
    memory: EntityId,
}

/// What an answer that holds one of the things that are a caller's own has in it: the id of the thing, for most.
type Own = fn(&CallersOwn) -> String;

/// A memory that the agent `writer` wrote down, which is attached to it. Its sentence names the writer, since a
/// project takes each sentence once.
async fn learned(graph: &ProjectGraph, writer: EntityId) -> Result<EntityId> {
    let title = format!("A reader waited for {}", writer.to_base64());
    let actor = Actor::read(graph, writer, Holder::Principal(writer)).await?;
    let new = NewMemory { title: &title, why: "the next one waits too", description: "" };
    Ok(memories::create(graph, &actor, new).await?.memory.0.id())
}

/// One call of a marked tool.
#[derive(Clone)]
pub struct MarkedToolCall {
    pub tool: String,
    arguments: Map<String, Value>,
    /// The thing of the caller's own that `id` names in place of what it names for a caller that has none.
    names_own: Option<Own>,
    shows: Vec<String>,
    shows_own: Vec<Own>,
}

/// Holds what the call `what` of the marked `tool` wrote between `before` and `after`, in `graph`'s project: the
/// present hour as an active one of the caller's `session`, where the call is the `first` of that session in the
/// hour and the tool is a command's, and nothing otherwise. What the endpoint answers of itself opens none.
pub async fn assert_wrote_its_hour_alone(
    graph: &ProjectGraph,
    (tool, what, first): (&str, &str, bool),
    session: &str,
    before: &Records,
    after: &Records,
) -> Result<()> {
    let wrote = differing(before, after);
    let what = format!("{what}, marked read-only, wrote {wrote:?}");
    if !first || ["project_list", "whoami", "help"].contains(&tool) {
        assert_eq!(wrote, [""; 0], "{what}");
        return Ok(());
    }
    let [hour] = wrote[..] else { panic!("{what}, and not its session's active hour alone") };
    assert!(!before.contains_key(hour), "{what}, which stood before");
    let hour: ActiveHourView = graph.get(hour.parse()?).await.with_context(|| what.clone())?;
    let now = fwd_core::now_ms();
    assert_eq!(hour.session()?, session, "{what}");
    assert_eq!(hour.hour()?, now - now.rem_euclid(3_600_000), "{what}");
    assert_eq!(hour.project()?.id(), graph.project().id(), "{what}");
    Ok(())
}

impl CallersOwn {
    /// Makes what is to be the own of `principal`, which `by`, another, has to do with.
    pub async fn made(graph: &ProjectGraph, principal: EntityId, by: EntityId) -> Result<CallersOwn> {
        let task = CreateTask { title: "Say where the reader was".into(), ..Default::default() };
        let task = ops::create_task(graph, by, task).await?;
        ops::assign(graph, by, task, Some(principal)).await?;
        let to = |id: EntityId| MessageContext { to: Some(id.to_base64()), ..Default::default() };
        let asked_of_it = ops::post_message(graph, by, QUESTION, MessagePriority::Next, to(principal)).await?;
        let asked_by_it = ops::post_message(graph, principal, "Which reader?", MessagePriority::Next, to(by)).await?;
        let intention = intentions::create(graph, principal, "No reader waits", String::new(), None).await?;
        intentions::assign(graph, principal, &intention, principal).await?;
        let memory = learned(graph, principal).await?;
        Ok(CallersOwn { principal, task, asked_of_it, asked_by_it, intention: intention.0.id(), memory })
    }
}

impl MarkedToolCall {
    /// Its answer holds these for any caller.
    fn shows(self, shows: &[&str]) -> MarkedToolCall {
        MarkedToolCall { shows: shows.iter().map(|shown| shown.to_string()).collect(), ..self }
    }

    /// Its answer to a caller that has something of its own holds these of it besides.
    fn shows_own(self, shows_own: &[Own]) -> MarkedToolCall {
        MarkedToolCall { shows_own: shows_own.to_vec(), ..self }
    }

    fn naming_own(self, own: Own) -> MarkedToolCall {
        MarkedToolCall { names_own: Some(own), ..self }.shows_own(&[own])
    }

    /// The arguments for a caller with `own` of its own, or for one that has nothing.
    pub fn arguments(&self, own: Option<&CallersOwn>) -> Map<String, Value> {
        let mut arguments = self.arguments.clone();
        if let Some(id) = self.names_own.zip(own).map(|(names, own)| names(own)) {
            arguments.insert("id".into(), json!(id));
        }
        arguments
    }

    /// Holds that `answer` has what the call was to find, for a caller with `own` of its own or for one that has
    /// nothing: a call that returned early on nothing did not come to what it might have written.
    pub fn assert_found(&self, answer: &Value, own: Option<&CallersOwn>) {
        let answer = answer.to_string();
        let shows_own = own.into_iter().flat_map(|own| self.shows_own.iter().map(|one| one(own)));
        for shown in self.shows.iter().cloned().chain(shows_own) {
            assert!(answer.contains(&shown), "{} did not come to {shown}: {answer}", self.tool);
        }
    }
}

impl MarkedToolArguments {
    pub async fn made(graph: &ProjectGraph, project: &'static str, by: EntityId) -> Result<MarkedToolArguments> {
        let task = CreateTask { title: TITLE.into(), labels: vec![LABEL.into()], ..Default::default() };
        let task = ops::create_task(graph, by, task).await?;
        let on_task = MessageContext { task_id: Some(task), ..Default::default() };
        let message = ops::post_message(graph, by, COMMENT, MessagePriority::Next, on_task).await?;
        ops::add_step(graph, by, task, message).await?;
        let scope = CreateScope {
            title: "Reconnects".into(),
            intention: String::new(),
            repo: None,
            branches: Vec::new(),
            status: ScopeStatus::Active,
        };
        let scope = ops::create_scope(graph, by, scope).await?;
        let decision = CreateDecision {
            title: DECISION.into(),
            area: Some(AREA.into()),
            scope: Some(scope),
            ..Default::default()
        };
        let decision = ops::create_decision(graph, by, decision).await?;
        let (intention, _) = intentions::create(graph, by, "Readers keep their place", String::new(), None).await?;
        let (role, subject) = (Some(AgentRole::Implementer), Some("zed9:s1/main"));
        let another = ops::add_principal(graph, "impl-zed", role, None, None, None, subject).await?;
        let memory = learned(graph, another).await?;
        let [task, message, scope, decision, intention, memory, by] =
            [task, message, scope, decision, intention.id(), memory, by].map(|id| id.to_base64());
        Ok(MarkedToolArguments { project, task, message, scope, decision, intention, memory, by })
    }

    /// Calls of each of `tools` that is marked read-only, which between them give every argument it offers. A
    /// marked tool with no calls here fails the test by its name, and so does one that offers an argument no
    /// call gives: no tool is marked, and none comes to take an argument, without being called so.
    pub fn calls(&self, tools: &[Tool]) -> Vec<MarkedToolCall> {
        let marked = tools.iter().filter(|t| t.annotations.as_ref().and_then(|a| a.read_only_hint) == Some(true));
        let (mut calls, mut unknown, mut not_given) = (Vec::new(), Vec::new(), Vec::new());
        for tool in marked {
            let Some(mut of_tool) = self.calls_of(&tool.name) else {
                unknown.push(&tool.name);
                continue;
            };
            let offered = tool.input_schema.get("properties").and_then(Value::as_object);
            // Every tool of a command takes the scope the call works in, as it takes the project.
            if offered.is_some_and(|offered| offered.contains_key("scope")) {
                let mut in_scope = of_tool[0].clone();
                in_scope.arguments.insert("scope".into(), json!(self.scope));
                of_tool.push(in_scope);
            }
            let given = BTreeSet::from_iter(of_tool.iter().flat_map(|call| call.arguments.keys()));
            for argument in offered.into_iter().flat_map(Map::keys).filter(|name| !given.contains(name)) {
                not_given.push(format!("{} {argument}", tool.name));
            }
            calls.extend(of_tool);
        }
        assert!(unknown.is_empty(), "marked read-only, with no arguments here to call them with: {unknown:?}");
        assert!(not_given.is_empty(), "marked read-only, with arguments that no call here gives: {not_given:?}");
        assert!(!calls.is_empty(), "no tool is marked read-only");
        calls
    }

    fn calls_of(&self, tool: &str) -> Option<Vec<MarkedToolCall>> {
        let MarkedToolArguments { project, task, message, scope, decision, intention, memory, by } = self;
        const PRINCIPAL: Own = |own| own.principal.to_base64();
        const TASK: Own = |own| own.task.to_base64();
        const ASKED_OF_IT: Own = |own| own.asked_of_it.to_base64();
        const ASKED_BY_IT: Own = |own| own.asked_by_it.to_base64();
        const INTENTION: Own = |own| own.intention.to_base64();
        const MEMORY: Own = |own| own.memory.to_base64();
        const ATTACHED: Own = |_| r#""attached_to_you":true"#.into();
        // A notification, which the context lists by its words.
        const TOLD: Own = |_| format!("asked you “{QUESTION}”");
        // What a search says it goes by of the caller's own: the questions it has and the intention it holds.
        const ACTIVE: Own = |_| "with 2 questions and 1 intention active in your session".into();
        // Every tool but these two takes the project the call works in.
        let in_project = !["project_list", "help"].contains(&tool);
        let with = |arguments: Value| {
            let mut arguments = arguments.as_object().cloned().unwrap_or_default();
            if in_project {
                arguments.insert("project".into(), json!(project));
            }
            MarkedToolCall { tool: tool.into(), arguments, names_own: None, shows: Vec::new(), shows_own: Vec::new() }
        };
        Some(match tool {
            "project_list" => vec![with(json!({})).shows(&[project])],
            "help" => vec![with(json!({"command": "task_create"})).shows(&["task create"])],
            "whoami" => vec![with(json!({})).shows(&[project]).shows_own(&[PRINCIPAL])],
            "principal_list" => {
                vec![
                    with(json!({})).shows(&[by]).shows_own(&[PRINCIPAL]),
                    with(json!({"all": true})).shows(&[by]).shows_own(&[PRINCIPAL]),
                ]
            }
            "task_list" => vec![
                with(json!({})).shows(&[task]).shows_own(&[TASK]),
                with(json!({"mine": true})).shows_own(&[TASK]),
                with(json!({"ready": true})).shows(&[task]).shows_own(&[TASK]),
                with(json!({"status": "open", "label": LABEL, "limit": 1})).shows(&[task]),
            ],
            "task_next" => vec![with(json!({})).shows(&["claimed"]).shows_own(&[TASK])],
            "task_show" => vec![
                with(json!({"id": task})).naming_own(TASK),
                with(json!({"id": task, "include": ["relations", "messages"]})).shows(&[task, message]),
            ],
            "task_explain" => vec![with(json!({"id": task})).shows(&[task])],
            "step_list" => vec![with(json!({"task": task})).shows(&[message])],
            "relations" => vec![
                with(json!({"id": task})).shows(&[message]),
                with(json!({"id": task, "kind": "step_of"})).shows(&[message]),
            ],
            "scope_list" => vec![with(json!({})).shows(&[scope])],
            "scope_show" => vec![with(json!({"id": scope})).shows(&[scope])],
            "message_list" => vec![
                with(json!({})).shows(&[message]).shows_own(&[ASKED_OF_IT, ASKED_BY_IT]),
                with(json!({"on": task, "open": true})).shows(&[message]),
            ],
            "message_show" => vec![
                with(json!({"id": message})).shows(&[message]),
                with(json!({"id": message})).naming_own(ASKED_OF_IT),
            ],
            "decision_list" => vec![
                with(json!({})).shows(&[decision]),
                with(json!({"status": "accepted", "area": AREA, "attached": scope, "project_wide": true}))
                    .shows(&[decision]),
            ],
            "decision_show" => vec![with(json!({"id": decision})).shows(&[decision])],
            "decision_export" => vec![with(json!({})).shows(&[DECISION])],
            "intention_list" => vec![
                with(json!({})).shows(&[intention]).shows_own(&[INTENTION]),
                with(json!({"active": true})).shows_own(&[INTENTION]),
            ],
            "intention_show" => vec![
                with(json!({"id": intention})).shows(&[intention]),
                with(json!({"id": intention})).naming_own(INTENTION),
            ],
            "memory_list" => vec![
                with(json!({})).shows_own(&[MEMORY, ATTACHED]),
                with(json!({"session": true})).shows_own(&[MEMORY, ATTACHED]),
                with(json!({"all": true})).shows(&[memory]).shows_own(&[MEMORY, ATTACHED]),
            ],
            "memory_show" => vec![
                with(json!({"id": memory})).shows(&[memory, r#""attached_to_you":false"#]),
                with(json!({"id": memory})).naming_own(MEMORY).shows_own(&[MEMORY, ATTACHED]),
            ],
            "session_fading" => {
                vec![with(json!({})).shows_own(&[TASK, ASKED_OF_IT, ASKED_BY_IT, INTENTION, MEMORY])]
            }
            "inbox" => vec![
                with(json!({})).shows_own(&[TASK, ASKED_OF_IT]),
                with(json!({"for": "me", "unread": true})).shows_own(&[TASK, ASKED_OF_IT]),
            ],
            "context" => vec![
                with(json!({})).shows_own(&[ASKED_OF_IT, ASKED_BY_IT, INTENTION]),
                with(json!({"max_chars": 9000, "include": ["questions", "unread"]})).shows_own(&[TOLD]),
            ],
            "graph" => vec![
                with(json!({})).shows(&[task, scope]).shows_own(&[PRINCIPAL, TASK]),
                with(json!({"all": true})).shows(&[task, scope]).shows_own(&[PRINCIPAL, TASK]),
            ],
            "search" => vec![
                with(json!({"query": "disconnect"})).shows(&[TITLE]).shows_own(&[ACTIVE]),
                with(json!({"query": COMMENT, "kind": ["comment"], "limit": 1, "all_projects": true, "explain": true}))
                    .shows(&[COMMENT, "ranks: words 1"])
                    .shows_own(&[ACTIVE]),
            ],
            "capabilities" => vec![with(json!({})).shows(&["relation_kinds"])],
            _ => return None,
        })
    }

    /// The ids of the records it is of.
    pub fn ids(&self) -> [&str; 6] {
        [&self.task, &self.message, &self.scope, &self.decision, &self.intention, &self.memory]
    }
}
