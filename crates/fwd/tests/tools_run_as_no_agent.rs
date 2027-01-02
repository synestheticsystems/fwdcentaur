//! The repository's own tools that run `fwd`, two test suites in JavaScript and two scripts, run it as no
//! agent, whoever's shell starts them: each takes out of its environment what names an agent or its session,
//! and the suites also what else the Rust ones do (`environment`). They cannot read the Rust list, so each
//! keeps the names in a list of its own, which this holds to the Rust one.
//!
//! Neither JavaScript suite nor script runs here, so this reads each list as text, where its tool is known to
//! keep it. It finds a name that is missing and a list that is gone; it cannot tell whether a command of the
//! tool runs in the environment that the names are taken out of.

#[path = "common/environment.rs"]
mod environment;

use std::path::Path;

/// A tool, by its path in the checkout, and how the names it takes out of its environment are read from its
/// source: none where it has no such list.
type Tool = (&'static str, fn(&str) -> Option<Vec<&str>>);

/// The tools that take out every name of the list.
const SUITES: &[Tool] =
    &[("crates/fwd-host/smoke.mjs", deleted_in_a_loop), ("extensions/vscode/.vscode-test.mjs", deleted_in_a_loop)];

/// The tools that take out what names an agent or its session, each with what else it takes out: the script
/// that acts for the person who runs it takes out the name to act as too. Their caller chooses the rest.
const SCRIPTS: &[(Tool, &[&str])] =
    &[(("scripts/import-decisions.py", left_out_of_a_set), &["FWD_AS"]), (("scripts/smoke-roles.sh", unset), &[])];

/// Those of the list that name no agent and no session: any other does, so that one added to the list is
/// missing from the scripts until it is put there, or here.
const OF_NO_AGENT: &[&str] = &["FWD_PROJECT", "FWD_AS", "FWD_SCOPE", "FWD_DAEMON_BIN", "FWD_HANDLE"];

/// What `list` has between quotes, without the lines that are comments, which open with `comment`.
fn quoted<'a>(list: &'a str, comment: &str) -> Vec<&'a str> {
    let code = list.lines().filter(|line| !line.trim_start().starts_with(comment));
    code.flat_map(|line| line.split(['"', '\'']).skip(1).step_by(2)).collect()
}

/// The names a JavaScript suite's loop deletes from its environment.
fn deleted_in_a_loop(source: &str) -> Option<Vec<&str>> {
    let (_, rest) = source.split_once("for (const name of [")?;
    let (list, body) = rest.split_once("]) {")?;
    body.trim_start().starts_with("delete ").then(|| quoted(list, "//"))
}

/// The names a Python script leaves out of the environment it gives `fwd`: those of its set, and those the
/// line that leaves them out adds to it.
fn left_out_of_a_set(source: &str) -> Option<Vec<&str>> {
    let (_, rest) = source.split_once("\nNAMES_AN_AGENT = {")?;
    let (list, rest) = rest.split_once('}')?;
    let (_, added) = rest.split_once("if name not in NAMES_AN_AGENT")?;
    Some([quoted(list, "#"), quoted(added.lines().next()?, "#")].concat())
}

/// The names a shell script unsets, on lines of their own.
fn unset(source: &str) -> Option<Vec<&str>> {
    let names: Vec<&str> =
        source.lines().filter_map(|line| line.strip_prefix("unset ")).flat_map(str::split_whitespace).collect();
    (!names.is_empty()).then_some(names)
}

/// A name added to the Rust list, or taken out of a tool's, is missing there until it is put in.
#[test]
fn each_tool_drops_every_name_of_its_caller() {
    let checkout = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let of_an_agent = |name: &&str| !OF_NO_AGENT.contains(name);
    let names_an_agent: Vec<&str> = environment::OF_THE_CALLER.iter().copied().filter(of_an_agent).collect();
    let suites = SUITES.iter().map(|suite| (suite, environment::OF_THE_CALLER.to_vec()));
    let scripts = SCRIPTS.iter().map(|(script, besides)| (script, [&names_an_agent, *besides].concat()));
    let mut missing = Vec::new();
    for ((tool, dropped), names) in suites.chain(scripts) {
        let source = std::fs::read_to_string(checkout.join(tool)).unwrap_or_else(|e| panic!("{tool}: {e}"));
        let dropped =
            dropped(&source).unwrap_or_else(|| panic!("{tool} keeps no list of names in the form this reads"));
        missing.extend(
            names.iter().filter(|name| !dropped.contains(name)).map(|name| format!("{tool} does not drop {name}")),
        );
    }
    assert!(missing.is_empty(), "of the names in crates/fwd/tests/common/environment.rs:\n{}", missing.join("\n"));
}
