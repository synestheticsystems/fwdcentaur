//! The JavaScript test harnesses run `fwd` against a scratch daemon too, and take out of their
//! caller's environment what the suites here do (`environment`). They cannot read the Rust list, so
//! each keeps the names in a list of its own, which this holds to the Rust one.

#[path = "common/environment.rs"]
mod environment;

use std::path::Path;

/// The harnesses, by their paths in the checkout.
const HARNESSES: &[&str] = &["crates/fwd-host/smoke.mjs", "extensions/vscode/.vscode-test.mjs"];

/// The code of the list a harness's loop deletes from its environment, without the comments in it.
fn dropped(source: &str) -> Option<String> {
    let (_, rest) = source.split_once("for (const name of [")?;
    let (list, body) = rest.split_once("]) {")?;
    let code = list.lines().filter(|line| !line.trim_start().starts_with("//"));
    body.trim_start().starts_with("delete ").then(|| code.collect())
}

/// A name added to the Rust list, or taken out of a harness's, is missing there until it is put in.
#[test]
fn each_javascript_harness_drops_every_name_of_the_caller() {
    let checkout = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut missing = Vec::new();
    for harness in HARNESSES {
        let source = std::fs::read_to_string(checkout.join(harness)).unwrap_or_else(|e| panic!("{harness}: {e}"));
        let dropped = dropped(&source)
            .unwrap_or_else(|| panic!("{harness} has no `for (const name of [...])` loop that deletes each name"));
        for name in environment::OF_THE_CALLER {
            if !dropped.contains(&format!("\"{name}\"")) && !dropped.contains(&format!("'{name}'")) {
                missing.push(format!("{harness} does not drop {name}"));
            }
        }
    }
    assert!(missing.is_empty(), "of the names in crates/fwd/tests/common/environment.rs:\n{}", missing.join("\n"));
}
