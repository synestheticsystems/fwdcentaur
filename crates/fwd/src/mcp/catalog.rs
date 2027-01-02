//! The catalog of the MCP endpoint: every tool as `tools/list` gives it, the endpoint's own beside
//! the offered commands (`super::tools`), each annotated read-only where no call of it writes, as
//! the endpoint that serves it counts writes ([`Endpoint`]).

use super::{tools, Endpoint};
use rmcp::model::{Tool, ToolAnnotations};
use serde_json::{json, Value};
use std::sync::Arc;

/// The discovery tool: which projects a call may work in, to choose one before anything is made.
pub(super) const PROJECT_LIST: &str = "project_list";
/// Who the caller is, and in a project the principal it acts as.
pub(super) const WHOAMI: &str = "whoami";
/// The CLI's full help for a tool's command, which the catalog's descriptions abridge.
pub(super) const HELP: &str = "help";

/// The commands that read the caller's own inbox or tasks (`crate::reads_about_caller`), and so
/// make the caller's principal on a thread's first call: `task list` with `mine`, `context` but where it
/// names a session, the rest always. A tool is annotated one way for all its calls, so a command stands
/// here when any call of it makes a principal: `context` too, though with `session` it only reads.
const CALLER_READS: &[&str] = &["inbox", "inbox pop", "context", "task next", "task list"];

/// The commands the hosted endpoint offers no tool for: its host keeps no search index (`super::person`), and a
/// tool that an agent is told to use before it files anything, and that can only refuse, costs each of them a
/// call. A call that names one all the same is refused in the command's own words. The tool is offered there once the
/// hosted server keeps a search index (task D88UDB5o).
const NOT_FOR_PEOPLE: &[&str] = &["search"];

/// Whether `endpoint` offers the tool of the command `words`.
fn offers(endpoint: Endpoint, words: &str) -> bool {
    match endpoint {
        Endpoint::Daemon => true,
        Endpoint::Hosted => !NOT_FOR_PEOPLE.contains(&words),
    }
}

/// An argument that the daemon's tool takes and the hosted endpoint's does not.
pub(super) struct LeftOutForPeople {
    /// The command of the tool, by its words.
    words: &'static str,
    pub(super) argument: &'static str,
    /// What the tool does there without it, which a call that gives it is refused with.
    pub(super) instead: &'static str,
}

/// What the hosted endpoint leaves out of the tools it offers:
///
/// - `task_next`'s `claim`, the one argument with which it writes, so that there it only reads: a tool
///   is annotated one way for all its calls, and a person claims a task with `task_start`;
/// - `context`'s `session`: what a person may read of another's session is the hosted node's policy's to
///   say, and the endpoint offers no such read before the policy says it.
const LEFT_OUT_FOR_PEOPLE: &[LeftOutForPeople] = &[
    LeftOutForPeople { words: "task next", argument: "claim", instead: "it only reads; claim a task with task_start" },
    LeftOutForPeople { words: "context", argument: "session", instead: "it reads what you hold yourself" },
];

/// What `endpoint` leaves out of the tool of the command `words`, when it leaves an argument out.
pub(super) fn left_out_for_people(endpoint: Endpoint, words: &str) -> Option<&'static LeftOutForPeople> {
    match endpoint {
        Endpoint::Daemon => None,
        Endpoint::Hosted => LEFT_OUT_FOR_PEOPLE.iter().find(|left_out| left_out.words == words),
    }
}

/// Whether a call of the command `words` may write, as the CLI counts writes, where its tool takes every
/// argument but `left_out`.
fn writes(words: &str, left_out: Option<&str>) -> bool {
    let joins = |writes: &crate::Writes| match writes {
        crate::Writes::Yes => true,
        crate::Writes::No => false,
        crate::Writes::With(argument) => left_out != Some(argument),
    };
    crate::JOINING.iter().any(|(line, writes)| *line == words && joins(writes)) || crate::WRITES_TOO.contains(&words)
}

/// Every tool, as `tools/list` gives it: the three of the endpoint's own, which describe the caller
/// `endpoint` serves, and one per offered command (`tools::specs`) but those it has none for ([`NOT_FOR_PEOPLE`]).
pub(super) fn catalog(specs: &[tools::Spec], endpoint: Endpoint) -> Vec<Tool> {
    let object = |v: Value| Arc::new(v.as_object().cloned().unwrap_or_default());
    let (projects, whoami, not_taken) = match endpoint {
        Endpoint::Daemon => (
            "The projects the daemon hosts, by name and id (`fwd project list`). Every other tool but whoami and help takes one as `project`, and an optional `scope` (a scope's id or its first six characters or more: the CLI's --scope; none without it). Makes no principal.",
            "Who this thread is to fwd (`fwd whoami`): its subject and ids, and given a project the principal it acts as there, or the one its first call that writes or reads its own inbox or tasks would make, an implementer named after its thread unless principal_add names it first. Every call acts as the calling thread, from the ids the host attaches; no tool takes an actor. Makes no principal.",
            "--as, --format, file arguments, context's --timeout and inbox pop's --hook-event",
        ),
        Endpoint::Hosted => (
            "Your projects in fwd, by name and id. Every other tool but whoami and help takes one as `project`, and an optional `scope` (a scope's id or its first six characters or more; none without it). Makes no principal.",
            "Who you are to fwd: the signed-in person, and given a project your principal there, or the one your first write there would make. Every call acts as you, from the sign-in; no tool takes an actor. Makes no principal.",
            "--as, --format, file arguments, context's --timeout and --session, inbox pop's --hook-event and task next's --claim",
        ),
    };
    let mut out = vec![
        Tool::new(
            PROJECT_LIST,
            projects,
            object(json!({"type": "object", "properties": {}, "additionalProperties": false})),
        )
        .with_annotations(ToolAnnotations::new().read_only(true)),
        Tool::new(
            WHOAMI,
            whoami,
            object(json!({
                "type": "object",
                "properties": {tools::PROJECT: {"type": "string", "description": "A project's name or id, as project_list gives them."}},
                "additionalProperties": false,
            })),
        )
        .with_annotations(ToolAnnotations::new().read_only(true)),
        Tool::new(
            HELP,
            format!("The CLI's full help for a tool's command (`fwd <command> --help`): what each tool's short description leaves out. Each argument there is the tool's property of the same name; {not_taken} are not taken."),
            object(json!({
                "type": "object",
                "properties": {"command": {"type": "string", "description": "A tool's name (task_create) or its CLI words (task create)"}},
                "required": ["command"],
            })),
        )
        .with_annotations(ToolAnnotations::new().read_only(true)),
    ];
    for spec in specs.iter().filter(|spec| offers(endpoint, spec.words)) {
        // On the daemon's endpoint a read of the caller's own inbox or tasks makes the caller's principal on its
        // first call, so it is not read-only either; on the hosted one it makes no one. A tool marked read-only
        // may still record the present hour, once, as an active one of the calling agent's session, and writes
        // no other record of fwd's; the database may write its own definition of a kind of record the first time
        // a store meets that kind. The hour is fwd's own account that a session was at work, which the caller
        // did not ask for and which changes nothing of the person's, and it is an exception to the strict words
        // of the hint, by which a marked tool writes nothing. Only a read-only tool is annotated, which is all
        // the annotation says: a write keeps MCP's defaults (not read-only, possibly destructive), claiming
        // nothing it cannot keep.
        let mut schema = spec.schema.clone();
        let left_out = left_out_for_people(endpoint, spec.words).map(|left_out| left_out.argument);
        if let (Some(argument), Some(Value::Object(properties))) = (left_out, schema.get_mut("properties")) {
            properties.remove(argument);
        }
        let writes =
            writes(spec.words, left_out) || (endpoint == Endpoint::Daemon && CALLER_READS.contains(&spec.words));
        let tool = Tool::new(spec.name.clone(), spec.description.clone(), object(Value::Object(schema)));
        out.push(if writes { tool } else { tool.with_annotations(ToolAnnotations::new().read_only(true)) });
    }
    out
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::codex::tool_budget;

    /// The most that the daemon's catalog may take of the budget Codex has for the tools of all
    /// plugins of the portable form together (`tool_budget::ALL_PLUGINS`, 64,000), in Codex's own
    /// count. Codex hides a tool past that budget from the model without a word, whichever plugin's
    /// it is. fwd takes most of it, because each command an agent has is a tool with a schema of its
    /// own, and leaves 5,000 for the tools of the person's other plugins of that form: raising this
    /// takes from theirs. Shortening a tool is the other way to make room: its description is the
    /// CLI's short help, abridged (`tools::short`), and the full help is one `help` call away.
    pub(crate) const SHARE_OF_CODEX_BUDGET: usize = 59_000;
    const _: () = assert!(SHARE_OF_CODEX_BUDGET < tool_budget::ALL_PLUGINS);

    #[test]
    fn codex_shows_every_tool_of_the_catalog_whole_within_fwds_share() {
        let tools = catalog(&tools::specs(), Endpoint::Daemon);
        // The server sends no instructions, which `transport`'s test holds.
        let charged = tool_budget::charge_for_all(&tools, "");
        let mut charges: Vec<(usize, &str)> = Vec::new();
        for tool in &tools {
            let charge = tool_budget::charge(tool, "");
            assert!(charge.description <= tool_budget::DESCRIPTION, "{}'s description is cut", tool.name);
            assert!(charge.schema <= tool_budget::SCHEMA, "{}'s schema is compacted", tool.name);
            assert!(charge.whole <= tool_budget::ONE_TOOL, "{} loses its schema", tool.name);
            charges.push((charge.whole, &tool.name));
        }
        charges.sort();
        assert!(
            charged <= SHARE_OF_CODEX_BUDGET,
            "Codex charges the catalog {charged} bytes, over {SHARE_OF_CODEX_BUDGET}; the largest: {:?}",
            &charges[charges.len() - 8..]
        );
        assert_eq!(tools.len(), tools::OFFERED.len() + 3, "every offered command, project_list, whoami and help");
        for name in ["task_create", "task_start", "task_submit", "reply", "whoami", "scope_list", "step_add", "unlink"]
        {
            assert!(tools.iter().any(|t| t.name == name), "{name} is in the catalog");
        }
    }

    #[test]
    fn a_persons_reads_of_their_own_work_are_annotated_read_only_and_a_threads_are_not() {
        let offered = |endpoint: Endpoint, name: &str| {
            let tool = catalog(&tools::specs(), endpoint).into_iter().find(|t| t.name == name).expect("offered");
            let read_only = tool.annotations.as_ref().and_then(|a| a.read_only_hint) == Some(true);
            (read_only, tool.input_schema["properties"].as_object().expect("properties").contains_key("claim"))
        };
        for name in ["task_list", "task_next", "inbox", "context"] {
            assert!(offered(Endpoint::Hosted, name).0, "{name} only reads for a person");
            assert!(!offered(Endpoint::Daemon, name).0, "{name} makes a thread's principal");
        }
        for name in ["inbox_pop", "task_create", "task_start", "read"] {
            assert!(!offered(Endpoint::Hosted, name).0, "{name} writes");
        }
    }

    /// A client runs a tool marked read-only without asking its person, so each of these is decided here
    /// by name: those that only read the graph or the build are marked, `intention_list` with `active`
    /// too, which reads what the caller's principals hold and makes none; and each endpoint offers them all.
    #[test]
    fn the_reads_of_intentions_and_capabilities_are_annotated_read_only_and_no_write_of_an_intention_is() {
        for endpoint in [Endpoint::Daemon, Endpoint::Hosted] {
            let marks: Vec<(String, Option<bool>)> = catalog(&tools::specs(), endpoint)
                .into_iter()
                .filter(|t| t.name.starts_with("intention_") || t.name == "capabilities")
                .map(|t| (t.name.to_string(), t.annotations.and_then(|a| a.read_only_hint)))
                .collect();
            assert_eq!(
                marks,
                [
                    ("intention_create", None),
                    ("intention_list", Some(true)),
                    ("intention_show", Some(true)),
                    ("intention_respond", None),
                    ("intention_reword", None),
                    ("intention_fulfil", None),
                    ("intention_withdraw", None),
                    ("intention_assign", None),
                    ("intention_unassign", None),
                    ("capabilities", Some(true)),
                ]
                .map(|(name, mark)| (name.to_string(), mark)),
                "{endpoint:?}"
            );
        }
    }

    #[test]
    fn the_hosted_catalog_offers_every_tool_of_the_daemons_but_search() {
        let names = |endpoint: Endpoint| -> Vec<String> {
            catalog(&tools::specs(), endpoint).iter().map(|tool| tool.name.to_string()).collect()
        };
        let (daemons, hosted) = (names(Endpoint::Daemon), names(Endpoint::Hosted));
        assert!(daemons.iter().any(|name| name == "search"));
        assert_eq!(hosted, daemons.into_iter().filter(|name| name != "search").collect::<Vec<_>>());
    }

    #[test]
    fn the_hosted_catalog_offers_task_next_without_its_claim_and_context_without_its_session() {
        let taking = |endpoint: Endpoint, argument: &str| {
            catalog(&tools::specs(), endpoint)
                .iter()
                .filter(|t| t.input_schema["properties"].as_object().is_some_and(|p| p.contains_key(argument)))
                .map(|t| t.name.to_string())
                .collect::<Vec<_>>()
        };
        for (argument, tool) in [("claim", "task_next"), ("session", "context")] {
            assert_eq!(taking(Endpoint::Daemon, argument), [tool]);
            assert!(taking(Endpoint::Hosted, argument).is_empty(), "{argument}");
        }
    }
}
