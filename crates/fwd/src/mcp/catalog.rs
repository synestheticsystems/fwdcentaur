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

/// The commands that have a form that reads what is the caller's own (`crate::reads_about_caller`), which makes
/// the caller's principal where it is a thread's first call: `task next`; `task list` with `mine`; `memory
/// list` without `all`; `inbox` and `inbox pop` where `for` names no principal; `context` and `session fading`
/// where they name no session. A tool is annotated one way for all its calls, so one such form is enough, though
/// another only reads. `inbox pop` writes in every form.
const CALLER_READS: &[&str] =
    &["inbox", "inbox pop", "context", "task next", "task list", "memory list", "session fading"];

/// The commands that go by a search index, which the hosted endpoint offers no tool for: its host keeps none
/// (`super::person`), and a tool that an agent is told to use before it files anything, and that can only refuse,
/// costs each of them a call. A call that names one all the same is refused in the command's own words. The tool is
/// offered there once the hosted server keeps a search index (task D88UDB5o).
const NEED_A_SEARCH_INDEX: &[&str] = &["search"];

/// Whether `endpoint` offers the tool of the command `words`.
fn offers(endpoint: Endpoint, words: &str) -> bool {
    match endpoint {
        Endpoint::Daemon => true,
        Endpoint::Hosted => !NEED_A_SEARCH_INDEX.contains(&words),
    }
}

/// An argument that the daemon's tool takes and the hosted endpoint's does not.
pub(super) struct LeftOutHosted {
    /// The command of the tool, by its words.
    words: &'static str,
    pub(super) argument: &'static str,
    /// What the tool does there without it, which a call that gives it is refused with.
    pub(super) instead: &'static str,
}

/// What the hosted endpoint leaves out so that the tool only reads there and is used unasked: `task_next`'s
/// `claim`, the one argument with which it writes. A client of that endpoint asks its user before every tool that is
/// not marked read-only, and a mark is a tool's for all its calls. An assistant claims a task with `task_start`.
const LEFT_OUT_TO_READ_UNASKED: &[LeftOutHosted] =
    &[LeftOutHosted { words: "task next", argument: "claim", instead: "it only reads; claim a task with task_start" }];

/// What the hosted endpoint leaves out until the hosted node's policy allows it: the `session` of `context` and of
/// `session_fading`, which names a session, the caller's own or another's. What may be read of another's is the
/// policy's to say. `memory_list`'s stays: it is a switch, for the caller's own, and names none.
const LEFT_OUT_UNTIL_THE_POLICY_ALLOWS: &[LeftOutHosted] = &[
    LeftOutHosted { words: "context", argument: "session", instead: "it reads what you hold yourself" },
    LeftOutHosted { words: "session fading", argument: "session", instead: "it reads your own session" },
];

/// Everything the hosted endpoint leaves out of the tools it offers, for either reason.
fn all_left_out_hosted() -> impl Iterator<Item = &'static LeftOutHosted> {
    LEFT_OUT_TO_READ_UNASKED.iter().chain(LEFT_OUT_UNTIL_THE_POLICY_ALLOWS)
}

/// What `endpoint` leaves out of the tool of the command `words`, when it leaves an argument out: one of a command,
/// and no more.
pub(super) fn left_out_at(endpoint: Endpoint, words: &str) -> Option<&'static LeftOutHosted> {
    match endpoint {
        Endpoint::Daemon => None,
        Endpoint::Hosted => all_left_out_hosted().find(|left_out| left_out.words == words),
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
/// `endpoint` serves, and one per offered command (`tools::specs`) but those it has none for ([`offers`]).
pub(super) fn catalog(specs: &[tools::Spec], endpoint: Endpoint) -> Vec<Tool> {
    let object = |v: Value| Arc::new(v.as_object().cloned().unwrap_or_default());
    let (projects, whoami, not_taken) = match endpoint {
        Endpoint::Daemon => (
            "The projects the daemon hosts, by name and id (`fwd project list`). Every other tool but whoami and help takes one as `project`, and an optional `scope` (a scope's id or its first six characters or more: the CLI's --scope; none without it). Makes no principal.",
            "Who this thread is to fwd (`fwd whoami`): its subject and ids, and given a project the principal it acts as there, or the one its first call that writes or reads its own inbox or tasks would make, an implementer named after its thread unless principal_add names it first. Every call acts as the calling thread, from the ids the host attaches; no tool takes an actor. Makes no principal.",
            "--as, --format, file arguments, context's --timeout, inbox pop's --hook-event and memory detach's --from",
        ),
        Endpoint::Hosted => (
            "The projects the person who signed in may work in, by name and id. Every other tool but whoami and help takes one as `project`, and an optional `scope` (a scope's id or its first six characters or more; none without it). Makes no principal.",
            "Who you are to fwd: an agent of your own, which acts for the person who signed in, in every chat; and given a project the principal you act as there, or the one your first write there would make, an implementer unless principal_add names it first. What you write is yours and not the person's. No tool takes an actor. Makes no principal.",
            "--as, --format, file arguments, context's --timeout, context's --session, session fading's --session, inbox pop's --hook-event, memory detach's --from and task next's --claim",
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
            format!("The CLI's full help for a tool's command (`fwd <command> --help`): what each tool's short description leaves out. A command `fwd a b` that an answer names is the tool `a_b`, if offered. Each argument there is the tool's property of the same name; {not_taken} are not taken."),
            object(json!({
                "type": "object",
                "properties": {"command": {"type": "string", "description": "A tool's name (task_create) or its CLI words (task create)"}},
                "required": ["command"],
            })),
        )
        .with_annotations(ToolAnnotations::new().read_only(true)),
    ];
    for spec in specs.iter().filter(|spec| offers(endpoint, spec.words)) {
        // On the daemon's endpoint a read of what is the caller's own makes the caller's principal on its first
        // call, so it is not read-only either; on the hosted one a first write alone makes one. A tool marked read-only
        // may still record the present hour, once, as an active one of the calling agent's session, and writes
        // no other record of fwd's; the database may write its own definition of a kind of record the first time
        // a store meets that kind. The hour is fwd's own account that a session was at work, which the caller
        // did not ask for and which changes nothing of the person's, and it is an exception to the strict words
        // of the hint, by which a marked tool writes nothing. Only a read-only tool is annotated, which is all
        // the annotation says: a write keeps MCP's defaults (not read-only, possibly destructive), claiming
        // nothing it cannot keep.
        let mut schema = spec.schema.clone();
        let left_out = left_out_at(endpoint, spec.words).map(|left_out| left_out.argument);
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
    use clap::Parser;
    use std::collections::{BTreeMap, BTreeSet};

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

    /// `whoami` is how a caller learns who it is to fwd, and `project_list` whose projects it works in.
    #[test]
    fn each_endpoint_tells_its_caller_who_it_is() {
        let said = |endpoint: Endpoint, name: &str| {
            let tool = catalog(&tools::specs(), endpoint).into_iter().find(|t| t.name == name).expect("offered");
            tool.description.expect("described").to_string()
        };
        let (to_a_thread, to_an_assistant) = (said(Endpoint::Daemon, WHOAMI), said(Endpoint::Hosted, WHOAMI));
        assert!(to_a_thread.starts_with("Who this thread is to fwd"), "{to_a_thread}");
        for part in ["an agent of your own, which acts for the person who signed in", "yours and not the person's"] {
            assert!(to_an_assistant.contains(part), "{to_an_assistant}");
        }
        assert!(!to_an_assistant.contains("thread"), "{to_an_assistant}");
        let projects = said(Endpoint::Hosted, PROJECT_LIST);
        assert!(projects.starts_with("The projects the person who signed in may work in"), "{projects}");
    }

    #[test]
    fn an_assistants_reads_of_its_own_work_are_annotated_read_only_and_a_threads_are_not() {
        let offered = |endpoint: Endpoint, name: &str| {
            let tool = catalog(&tools::specs(), endpoint).into_iter().find(|t| t.name == name).expect("offered");
            let read_only = tool.annotations.as_ref().and_then(|a| a.read_only_hint) == Some(true);
            (read_only, tool.input_schema["properties"].as_object().expect("properties").contains_key("claim"))
        };
        for name in ["task_list", "task_next", "inbox", "context"] {
            assert!(offered(Endpoint::Hosted, name).0, "{name} only reads for an assistant");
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

    /// The tools on memories and on a session's ages, each as a thread's endpoint marks it and as an assistant's
    /// does, where a read of what is the caller's own makes no principal. One that is not marked carries no
    /// annotation at all, so that MCP's defaults hold for it.
    #[test]
    fn the_memory_tools_and_session_fading_are_annotated_by_what_a_call_of_them_makes_at_each_endpoint() {
        let marks = |endpoint: Endpoint| -> BTreeMap<String, Option<ToolAnnotations>> {
            catalog(&tools::specs(), endpoint).into_iter().map(|t| (t.name.to_string(), t.annotations)).collect()
        };
        let (for_a_thread, for_an_assistant) = (marks(Endpoint::Daemon), marks(Endpoint::Hosted));
        for (name, (marked_for_a_thread, marked_for_an_assistant)) in [
            ("memory_create", (false, false)),
            ("memory_list", (false, true)),
            ("memory_show", (true, true)),
            ("memory_attach", (false, false)),
            ("memory_touch", (false, false)),
            ("memory_detach", (false, false)),
            ("session_fading", (false, true)),
        ] {
            let annotated = |marked: bool| marked.then(|| ToolAnnotations::new().read_only(true));
            assert_eq!(for_a_thread[name], annotated(marked_for_a_thread), "{name}, for a thread");
            assert_eq!(for_an_assistant[name], annotated(marked_for_an_assistant), "{name}, for an assistant");
        }
    }

    /// `CALLER_READS` against `crate::reads_about_caller`, for a call of each offered command with what it
    /// requires alone, and with each of its other arguments beside that.
    #[test]
    fn every_read_about_the_caller_is_unmarked_where_it_makes_a_principal() {
        // Whether the call with no more than it requires reads about the caller, and what turns that.
        let about_the_caller: BTreeMap<&str, (bool, &[&str])> = BTreeMap::from([
            ("inbox", (true, &["for"][..])),
            // With `for` it reads another's, and makes the caller's principal all the same, since it writes.
            ("inbox pop", (true, &["for"])),
            ("context", (true, &["session"])),
            ("session fading", (true, &["session"])),
            ("memory list", (true, &["all"])),
            ("task next", (true, &[])),
            ("task list", (false, &["mine"])),
        ]);
        for spec in tools::specs() {
            let reads = |arguments: &[&str]| crate::reads_about_caller(&called(&spec, arguments));
            let bare = reads(&[]);
            let properties = spec.schema["properties"].as_object().expect("properties").keys();
            let turning: Vec<&str> = properties.map(String::as_str).filter(|name| reads(&[name]) != bare).collect();
            let expected = about_the_caller.get(spec.words).copied().unwrap_or((false, &[]));
            assert_eq!((bare, turning.as_slice()), expected, "`fwd {}`", spec.words);
        }
        let listed: BTreeSet<&str> = CALLER_READS.iter().copied().collect();
        assert_eq!(listed, about_the_caller.into_keys().collect::<BTreeSet<_>>());
        assert!(crate::WRITES_TOO.contains(&"inbox pop"));
        for tool in catalog(&tools::specs(), Endpoint::Daemon) {
            let listed = CALLER_READS.iter().any(|words| tools::tool_name(words) == tool.name);
            assert!(!listed || tool.annotations.is_none(), "{} is not said to only read", tool.name);
        }
    }

    /// What a call of `spec` with `arguments`, beside those it requires, parses to, whatever its texts say.
    fn called(spec: &tools::Spec, arguments: &[&str]) -> crate::Command {
        fn value(property: &Value, word: &str) -> Value {
            match property["type"].as_str() {
                Some("boolean") => json!(true),
                Some("integer") => json!(1),
                Some("array") => json!([value(&property["items"], word)]),
                _ => property["enum"].get(0).cloned().unwrap_or(json!(word)),
            }
        }
        // `scope intention` requires its `set` by the parser alone, which the schema does not say.
        let by_the_parser = (spec.words == "scope intention").then_some("set");
        let required = spec.schema["required"].as_array().into_iter().flatten().filter_map(Value::as_str);
        let given: Vec<&str> = required.chain(by_the_parser).chain(arguments.iter().copied()).collect();
        // A text may be one of a few words, a date or a number, which the parser alone says: the first that it takes.
        let words =
            ["any", "implementer", "depends_on", "active", "open", "accepted", "next", "2027-01-01", "1", "relations"];
        let parsed = words.iter().find_map(|word| {
            let args = given.iter().map(|name| (name.to_string(), value(&spec.schema["properties"][name], word)));
            let argv = spec.argv(&args.collect()).ok()?;
            crate::Cli::try_parse_from(&argv).ok()
        });
        parsed.unwrap_or_else(|| panic!("no call of `{}` with {given:?} parses", spec.name)).command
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

    /// What `help` says is not taken is the whole of what the tools leave out of their commands: what is left out
    /// of one command by that command, and what is left out of any as the file arguments it is.
    #[test]
    fn help_names_every_argument_that_a_tool_leaves_out_and_no_other() {
        let flag = |words: &str, argument: &str| format!("{words}'s --{}", argument.replace('_', "-"));
        for endpoint in [Endpoint::Daemon, Endpoint::Hosted] {
            let tools = catalog(&tools::specs(), endpoint);
            let said = tools.iter().find(|tool| tool.name == HELP).and_then(|help| help.description.as_deref());
            let not_taken = said.and_then(|said| said.rsplit_once("the same name; ")).expect("help's list").1;
            let named = not_taken.strip_suffix(" are not taken.").expect("its end").replace(" and ", ", ");
            let named: BTreeSet<String> = named.split(", ").map(str::to_string).collect();

            let mut left_out = BTreeSet::from(["--as", "--format", "file arguments"].map(str::to_string));
            left_out.extend(tools::LEFT_OUT.iter().filter_map(|(left_out_of, argument)| match left_out_of {
                tools::LeftOutOf::AnyCommand => None,
                tools::LeftOutOf::Command(words) => Some(flag(words, argument)),
            }));
            if endpoint == Endpoint::Hosted {
                left_out.extend(all_left_out_hosted().map(|one| flag(one.words, one.argument)));
            }
            assert_eq!(named, left_out, "{endpoint:?}");
        }
    }

    /// [`left_out_at`] finds the first of a command's, so a second would be offered, and taken from a call.
    #[test]
    fn the_hosted_endpoint_leaves_out_one_argument_of_a_command_and_no_more() {
        let mut commands = BTreeSet::new();
        for left_out in all_left_out_hosted() {
            assert!(commands.insert(left_out.words), "{} is a second of `{}`", left_out.argument, left_out.words);
        }
    }

    #[test]
    fn the_hosted_catalog_leaves_out_a_claim_and_what_names_anothers_session() {
        let taking = |endpoint: Endpoint, argument: &str| {
            catalog(&tools::specs(), endpoint)
                .iter()
                .filter(|t| t.input_schema["properties"].as_object().is_some_and(|p| p.contains_key(argument)))
                .map(|t| t.name.to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(taking(Endpoint::Daemon, "claim"), ["task_next"]);
        assert!(taking(Endpoint::Hosted, "claim").is_empty());
        assert_eq!(taking(Endpoint::Daemon, "session"), ["memory_list", "context", "session_fading"]);
        assert_eq!(taking(Endpoint::Hosted, "session"), ["memory_list"], "which is a switch, for the caller's own");
    }
}
