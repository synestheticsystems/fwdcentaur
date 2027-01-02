//! What Codex charges for the MCP tools of a plugin of the portable form (a root `plugin.json` with
//! the Agent Plugins schema, which fwd's is), and its limits on them. Codex adds up, over the tools
//! of every such plugin in the order of their servers' names and then their own, the bytes of its own
//! form of each, and hides from the model, and from its search for tools, each one that would take
//! the sum past [`ALL_PLUGINS`]. A server a person configures themself, or a plugin of another form
//! brings, is not counted. The tests that bound fwd's catalog ask here.
//!
//! Read in Codex's source at the tag `rust-v0.169.0`, whose paths are under `codex-rs/`; the charge
//! is the same at `rust-v0.159.2`.

use rmcp::model::Tool;
use serde::de::IgnoredAny;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// The most bytes the tools of all portable plugins may take together
/// (`MAX_AGENT_PLUGIN_MCP_TOTAL_BYTES`, `core/src/mcp_tool_exposure.rs`).
pub(crate) const ALL_PLUGINS: usize = 64_000;

/// The most bytes one tool may take, past which it loses its schema or is hidden
/// (`MAX_AGENT_PLUGIN_MCP_SPEC_BYTES`, `core/src/mcp_tool_exposure.rs`, and
/// `MAX_SERIALIZED_MCP_TOOL_BYTES`, `tools/src/responses_api.rs`).
pub(crate) const ONE_TOOL: usize = 8_000;

/// The bytes at which a tool's description is cut, Codex's note of its plugin included
/// (`MAX_MCP_TOOL_DESCRIPTION_BYTES`, `tools/src/mcp_tool.rs`).
pub(crate) const DESCRIPTION: usize = 1_000;

/// The bytes past which a tool's schema is compacted, its arguments' descriptions going first
/// (`DEFAULT_COMPACT_TOOL_SCHEMA_BYTES`, `tools/src/json_schema/compaction.rs`).
pub(crate) const SCHEMA: usize = 5_000;

/// The namespace Codex gives the tools of the plugin's server, `fwd` in its `mcp.json`.
const NAMESPACE: &str = "mcp__fwd";

/// The name Codex shows the plugin by, the `displayName` of its `plugin.json`.
const PLUGIN: &str = "fwd";

/// One tool as Codex counts it: `ToolSpec::Namespace` around one `ResponsesApiTool`
/// (`McpHandler::model_spec_bytes`, `core/src/tools/handlers/mcp.rs`), written as compact JSON. The
/// tool's annotations have no place in it.
#[derive(Serialize)]
#[serde(tag = "type", rename = "namespace")]
struct Namespace<'a> {
    name: &'a str,
    description: &'a str,
    tools: [Function<'a>; 1],
}

#[derive(Serialize)]
#[serde(tag = "type", rename = "function")]
struct Function<'a> {
    name: &'a str,
    description: String,
    strict: bool,
    parameters: Schema,
}

/// A tool's schema as Codex keeps it (`JsonSchema`, `tools/src/json_schema/types.rs`): a `default` is
/// dropped. What Codex keeps, drops or fills in of any other schema is not written here, so a schema
/// that uses a keyword or leaves out a part this does not name is refused, never counted short.
#[derive(Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase", deny_unknown_fields)]
enum Schema {
    Boolean {
        #[serde(skip_serializing_if = "Option::is_none")]
        description: Option<String>,
    },
    Integer {
        #[serde(skip_serializing_if = "Option::is_none")]
        description: Option<String>,
        #[serde(rename = "default", default, skip_serializing)]
        _default: IgnoredAny,
    },
    String {
        #[serde(skip_serializing_if = "Option::is_none")]
        description: Option<String>,
        #[serde(rename = "enum", skip_serializing_if = "Option::is_none")]
        one_of: Option<Vec<String>>,
        #[serde(rename = "default", default, skip_serializing)]
        _default: IgnoredAny,
    },
    Array {
        #[serde(skip_serializing_if = "Option::is_none")]
        description: Option<String>,
        items: Box<Schema>,
    },
    Object {
        #[serde(skip_serializing_if = "Option::is_none")]
        description: Option<String>,
        properties: BTreeMap<String, Schema>,
        #[serde(skip_serializing_if = "Option::is_none")]
        required: Option<Vec<String>>,
        #[serde(rename = "additionalProperties", skip_serializing_if = "Option::is_none")]
        additional_properties: Option<bool>,
    },
}

/// `tool` in Codex's form, of a server that sends `instructions` at `initialize`, which every tool
/// of it carries. It is exact for a tool within [`DESCRIPTION`], [`SCHEMA`] and [`ONE_TOOL`], of a
/// server whose instructions are no longer than the 1,000 bytes Codex cuts them at; past any of
/// them Codex shortens the tool, and what is counted here is more than it charges.
fn in_codex_form<'a>(tool: &'a Tool, instructions: &'a str) -> Namespace<'a> {
    let schema = Value::Object(tool.input_schema.as_ref().clone());
    let parameters = serde_json::from_value(schema)
        .unwrap_or_else(|e| panic!("the schema of {} is not counted here: {e}", tool.name));
    let description = with_plugin_note(tool.description.as_deref().unwrap_or_default());
    let function = Function { name: &tool.name, description, strict: false, parameters };
    Namespace { name: NAMESPACE, description: instructions.trim(), tools: [function] }
}

/// A tool's description with the plugin's name after it (`add_plugin_provenance_to_tool`,
/// `codex-mcp/src/rmcp_client.rs`).
fn with_plugin_note(description: &str) -> String {
    let note = format!("This tool is part of plugin `{PLUGIN}`.");
    match description.trim() {
        "" => note,
        said if said.ends_with(['.', '!', '?']) => format!("{said} {note}"),
        said => format!("{said}. {note}"),
    }
}

fn bytes(value: &impl Serialize) -> usize {
    serde_json::to_string(value).expect("Codex's form serializes").len()
}

/// What Codex charges one tool of a server that sends `instructions`, and the two parts of it that
/// have a limit of their own.
pub(crate) struct Charge {
    pub(crate) whole: usize,
    pub(crate) description: usize,
    pub(crate) schema: usize,
}

/// What Codex charges `tool`, of a server that sends `instructions`.
pub(crate) fn charge(tool: &Tool, instructions: &str) -> Charge {
    let form = in_codex_form(tool, instructions);
    let [function] = &form.tools;
    Charge { whole: bytes(&form), description: function.description.len(), schema: bytes(&function.parameters) }
}

/// What Codex charges all `tools` of a server that sends `instructions`, against [`ALL_PLUGINS`].
pub(crate) fn charge_for_all(tools: &[Tool], instructions: &str) -> usize {
    tools.iter().map(|tool| charge(tool, instructions).whole).sum()
}

/// A tool with every kind of property fwd's tools have.
fn sample() -> Tool {
    let schema = json!({
        "type": "object",
        "properties": {
            "project": {"type": "string"},
            "priority": {"type": "string", "description": "How soon.", "enum": ["now", "next"], "default": "next"},
            "tag": {"type": "array", "description": "Its tags.", "items": {"type": "string"}},
            "limit": {"type": "integer", "default": 20},
            "mine": {"type": "boolean"},
        },
        "required": ["project"],
        "additionalProperties": false,
    });
    Tool::new("task_list", "Lists the tasks", schema.as_object().cloned().expect("an object"))
}

#[test]
fn a_tool_is_counted_in_the_exact_text_codex_counts() {
    let text = concat!(
        r#"{"type":"namespace","name":"mcp__fwd","description":"Work in a project.","tools":["#,
        r#"{"type":"function","name":"task_list","#,
        r#""description":"Lists the tasks. This tool is part of plugin `fwd`.","strict":false,"#,
        r#""parameters":{"type":"object","properties":{"limit":{"type":"integer"},"mine":{"type":"boolean"},"#,
        r#""priority":{"type":"string","description":"How soon.","enum":["now","next"]},"#,
        r#""project":{"type":"string"},"#,
        r#""tag":{"type":"array","description":"Its tags.","items":{"type":"string"}}},"#,
        r#""required":["project"],"additionalProperties":false}}]}"#,
    );
    let tool = sample().with_annotations(rmcp::model::ToolAnnotations::new().read_only(true));
    let said = " Work in a project.\n";
    assert_eq!(serde_json::to_string(&in_codex_form(&tool, said)).expect("serializes"), text);
    assert_eq!(charge(&tool, said).whole, text.len());
}

#[test]
fn the_plugins_name_follows_what_the_description_says() {
    assert_eq!(with_plugin_note(""), "This tool is part of plugin `fwd`.");
    assert_eq!(with_plugin_note("Ready? "), "Ready? This tool is part of plugin `fwd`.");
    assert_eq!(with_plugin_note("Ready"), "Ready. This tool is part of plugin `fwd`.");
}

#[test]
fn a_servers_instructions_are_charged_to_each_of_its_tools() {
    let said = "Work in a project.";
    let tools = [sample(), sample(), sample()];
    assert_eq!(charge_for_all(&tools, said), charge_for_all(&tools, "") + 3 * said.len());
}

#[test]
#[should_panic(expected = "the schema of task_list is not counted here")]
fn a_schema_this_form_does_not_cover_is_refused() {
    let schema = json!({"type": "object", "properties": {"limit": {"type": "integer", "minItems": 1}}});
    charge(&Tool::new("task_list", "", schema.as_object().cloned().expect("an object")), "");
}

#[test]
fn the_server_and_the_plugin_have_the_names_codex_is_given() {
    let read = |file: &str| -> Value { serde_json::from_str(file).expect("the plugin's file is JSON") };
    let manifest = read(include_str!("../../../../integrations/codex/plugins/fwd/plugin.json"));
    let servers = read(include_str!("../../../../integrations/codex/plugins/fwd/mcp.json"));
    assert_eq!(manifest["extensions"]["com.openai"]["interface"]["displayName"], PLUGIN);
    let names: Vec<&String> = servers["mcpServers"].as_object().expect("the servers").keys().collect();
    assert_eq!(names, [NAMESPACE.trim_start_matches("mcp__")]);
}
