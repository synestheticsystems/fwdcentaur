use super::*;
use crate::fixture::{copy, everything_in};

#[test]
fn an_account_gives_the_records_of_each_component_and_the_words_of_each_property() {
    let (_scratch, data) = copy("migrated");
    let account = Account::of(&data).unwrap().to_string();
    assert!(account.starts_with("729 records, 928 events\n"), "{account}");
    for (records, component, made) in [(22, "task", "made by a node"), (9, "cognition.intention", "minted")] {
        let line = |line: &str| {
            line.trim_start().starts_with(&format!("{records}  {component} (")) && line.ends_with(&format!(", {made}"))
        };
        assert!(account.lines().any(line), "{component} in {account}");
    }
    let roles = ["3  implementer", "1  lead", "2  reviewer", "1  triage", "2  supervisor, in earlier events alone"];
    let from = account.lines().skip_while(|line| !line.starts_with("  principal.agent_role ("));
    let given: Vec<&str> = from.skip(1).take_while(|line| line.starts_with("     ")).map(str::trim).collect();
    assert_eq!(given, roles, "{account}");
    for (label, property) in WORDED {
        assert!(account.contains(&format!("\n  {label}.{property} (")), "{label}.{property} in {account}");
    }
}

#[test]
fn reading_a_folder_leaves_every_file_of_it_as_it_was_and_none_beside_it() {
    let (scratch, data) = copy("migrated");
    let before = everything_in(scratch.path());
    Account::of(&data).unwrap();
    assert!(before == everything_in(scratch.path()), "reading the folder changed what is there");
}
