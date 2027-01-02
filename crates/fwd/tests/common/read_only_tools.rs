//! A call of each tool that an MCP endpoint marks read-only: what the test that no such tool of the daemon's
//! endpoint writes (tests/mcp.rs) shares with the one of a hosted endpoint (src/mcp/person.rs).

use rmcp::model::Tool;
use serde_json::{json, Map, Value};

/// The project the calls are made in, by its name, and a record of each kind they name one of, by its id.
pub struct Sample {
    pub project: &'static str,
    pub task: String,
    pub scope: String,
    pub message: String,
    pub decision: String,
    pub intention: String,
}

impl Sample {
    /// Each of `tools` that is marked read-only, with arguments by which a call of it reaches what it reads.
    /// A marked tool that [`Sample::arguments`] does not know fails the test by its name, so that no tool is
    /// marked without being called.
    pub fn calls(&self, tools: &[Tool]) -> Vec<(String, Map<String, Value>)> {
        let marked = tools.iter().filter(|t| t.annotations.as_ref().and_then(|a| a.read_only_hint) == Some(true));
        let (mut calls, mut unknown) = (Vec::new(), Vec::new());
        for tool in marked {
            match self.arguments(&tool.name) {
                Some(Value::Object(arguments)) => calls.push((tool.name.to_string(), arguments)),
                _ => unknown.push(&tool.name),
            }
        }
        assert!(unknown.is_empty(), "marked read-only, with no arguments here to call them with: {unknown:?}");
        assert!(!calls.is_empty(), "no tool is marked read-only");
        calls
    }

    fn arguments(&self, tool: &str) -> Option<Value> {
        let Sample { project, task, scope, message, decision, intention } = self;
        Some(match tool {
            "project_list" => json!({}),
            "help" => json!({"command": "task_create"}),
            "whoami" | "principal_list" | "task_list" | "task_next" | "scope_list" | "decision_list"
            | "decision_export" | "intention_list" | "inbox" | "context" | "graph" | "capabilities" => {
                json!({"project": project})
            }
            "task_show" | "task_explain" | "relations" => json!({"project": project, "id": task}),
            "step_list" => json!({"project": project, "task": task}),
            "message_list" => json!({"project": project, "on": task}),
            "scope_show" => json!({"project": project, "id": scope}),
            "message_show" => json!({"project": project, "id": message}),
            "decision_show" => json!({"project": project, "id": decision}),
            "intention_show" => json!({"project": project, "id": intention}),
            _ => return None,
        })
    }
}
