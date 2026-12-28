//! The catalog of the MCP endpoint: every tool as `tools/list` gives it, the endpoint's own beside
//! the offered commands (`super::tools`), each annotated read-only where a call of it writes nothing.

use super::tools;
use rmcp::model::{Tool, ToolAnnotations};
use serde_json::{json, Value};
use std::sync::Arc;

/// The discovery tool: which projects the daemon hosts, to choose one before anything is made.
pub(super) const PROJECT_LIST: &str = "project_list";
/// Who the caller is, and in a project the principal it acts as.
pub(super) const WHOAMI: &str = "whoami";
/// The CLI's full help for a tool's command, which the catalog's descriptions abridge.
pub(super) const HELP: &str = "help";

/// The commands that read the caller's own inbox or tasks (`crate::reads_about_caller`), and so
/// make the caller's principal on a thread's first call: `task list` with `mine`, the rest always.
const CALLER_READS: &[&str] = &["inbox", "inbox pop", "context", "task next", "task list"];

/// Whether the command `words` writes, as the CLI counts writes.
fn writes(words: &str) -> bool {
    crate::JOINING.iter().any(|(line, w)| *line == words && *w != crate::Writes::No)
        || crate::WRITES_TOO.contains(&words)
}

/// Every tool, as `tools/list` gives it: the two of the endpoint's own, and one per offered
/// command (`tools::specs`).
pub fn catalog(specs: &[tools::Spec]) -> Vec<Tool> {
    let object = |v: Value| Arc::new(v.as_object().cloned().unwrap_or_default());
    let mut out = vec![
        Tool::new(
            PROJECT_LIST,
            "The projects the daemon hosts, by name and id (`fwd project list`). Every other tool but whoami and help takes one as `project`, and an optional `scope` (a scope's id or its first six characters or more: the CLI's --scope; none without it). Makes no principal.",
            object(json!({"type": "object", "properties": {}, "additionalProperties": false})),
        )
        .with_annotations(ToolAnnotations::new().read_only(true)),
        Tool::new(
            WHOAMI,
            "Who this thread is to fwd (`fwd whoami`): its subject and ids, and given a project the principal it acts as there, or the one its first call that writes or reads its own inbox or tasks would make, an implementer named after its thread unless principal_add names it first. Every call acts as the calling thread, from the ids the host attaches; no tool takes an actor. Makes no principal.",
            object(json!({
                "type": "object",
                "properties": {tools::PROJECT: {"type": "string", "description": "A project's name or id, as project_list gives them."}},
                "additionalProperties": false,
            })),
        )
        .with_annotations(ToolAnnotations::new().read_only(true)),
        Tool::new(
            HELP,
            "The CLI's full help for a tool's command (`fwd <command> --help`): what each tool's short description leaves out. Each argument there is the tool's property of the same name; --as, --format and file arguments are not taken.",
            object(json!({
                "type": "object",
                "properties": {"command": {"type": "string", "description": "A tool's name (task_create) or its CLI words (task create)"}},
                "required": ["command"],
            })),
        )
        .with_annotations(ToolAnnotations::new().read_only(true)),
    ];
    for spec in specs {
        // A read of the caller's own inbox or tasks makes the caller's principal on its first
        // call, so it is not read-only either. Only a read-only tool is annotated, which is all
        // the annotation says: a write keeps MCP's defaults (not read-only, possibly destructive),
        // claiming nothing it cannot keep.
        let writes = writes(spec.words) || CALLER_READS.contains(&spec.words);
        let tool = Tool::new(spec.name.clone(), spec.description.clone(), object(Value::Object(spec.schema.clone())));
        out.push(if writes { tool } else { tool.with_annotations(ToolAnnotations::new().read_only(true)) });
    }
    out
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// The most bytes the catalog (`tools/list`, each tool's compact JSON summed) may take. Codex
    /// 0.159.2 shows the model plugin tools only within one budget of about 60,000 bytes shared by
    /// every installed plugin (catalog-limit-report.md; `Server::get_info`), so a compact catalog
    /// leaves room for the person's other plugins: at 73 KB fwd's alone overflowed it. Each
    /// description is the CLI's short help, abridged (`tools::short`), and the full help is one
    /// `help` call away. The installed-plugin harness's visible count is the acceptance check.
    pub(crate) const CATALOG_BUDGET: usize = 36_000;

    /// The catalog's size as a client receives it: each tool's compact JSON, summed.
    pub(crate) fn served_bytes(tools: &[Tool]) -> usize {
        tools.iter().map(|t| serde_json::to_string(t).expect("a tool serializes").len()).sum()
    }

    #[test]
    fn the_catalog_fits_the_hosts_budget_with_every_tool_in_it() {
        let tools = catalog(&tools::specs());
        let bytes = served_bytes(&tools);
        let mut sizes: Vec<(usize, String)> =
            tools.iter().map(|t| (serde_json::to_string(t).unwrap().len(), t.name.to_string())).collect();
        sizes.sort();
        assert!(
            bytes <= CATALOG_BUDGET,
            "the catalog is {bytes} bytes, over {CATALOG_BUDGET}; the largest: {:?}",
            &sizes[sizes.len() - 8..]
        );
        assert_eq!(tools.len(), tools::OFFERED.len() + 3, "every offered command, project_list, whoami and help");
        for name in ["task_create", "task_start", "task_submit", "reply", "whoami", "scope_list", "step_add", "unlink"]
        {
            assert!(tools.iter().any(|t| t.name == name), "{name} is in the catalog");
        }
    }
}
