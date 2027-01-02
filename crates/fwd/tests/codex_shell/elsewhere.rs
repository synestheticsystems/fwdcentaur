//! What the two commands that read what an agent's session holds in every project, `fwd context` and `fwd session
//! fading`, answer one that no principal of the project they run in is bound to: a thread, and an agent of Claude
//! Code's alike.

use super::context::STAMP;
use super::*;
use std::collections::BTreeMap;

/// The start of the refusal of a command in a project where `agent` is no principal.
fn not_named(agent: &str) -> String {
    format!("Error: this command runs as the agent {agent}, which has not named itself in this project, ")
}

/// `context` gives what it holds in the other project, and nothing that is ready in this one; the ages are refused
/// until it has named itself here, though its session holds something. Neither makes it a principal here.
#[test]
fn an_agent_bound_in_another_project_alone_is_shown_what_it_holds_there_and_refused_its_ages() -> Result<()> {
    let s = Scratch::new()?;
    s.json(&s.alpha, &[], &["task", "create", "Name the page"])?;
    let before = s.json(&s.alpha, &[], &["principal", "list", "--all"])?;
    for (env, agent, name) in
        [(shell(ROOT, ROOT), subject(ROOT, ROOT), "impl-zed"), (STAMP, "claude-code:c-1/main".into(), "impl-claude")]
    {
        let held = s.works(&s.beta, &env, name)?;
        let context = s.json(&s.alpha, &env, &["context"])?;
        assert_eq!(context["state"], "bound", "{context}");
        assert_eq!(s.shown(&s.alpha, &env)?, BTreeMap::from([(name.to_string(), held)]));
        assert!(!context.to_string().contains("Name the page"), "{context}");

        let ages = s.json(&s.beta, &env, &["session", "fading"])?;
        assert_eq!(
            ages["things"].as_array().map(Vec::len),
            Some(2),
            "its task and its question, where it is bound: {ages}"
        );
        let refused = s.refusal(&env, &["session", "fading"])?;
        assert!(refused.starts_with(&not_named(&agent)), "{refused}");
    }
    assert_eq!(s.json(&s.alpha, &[], &["principal", "list", "--all"])?, before);
    Ok(())
}

/// `context` says that no principal is bound to it, and how one comes to be; its ages are refused.
#[test]
fn an_agent_bound_in_no_project_is_told_so_and_refused_its_ages() -> Result<()> {
    let s = Scratch::new()?;
    let before = s.json(&s.alpha, &[], &["principal", "list", "--all"])?;
    for (env, agent) in [(shell(ROOT, ROOT), subject(ROOT, ROOT)), (STAMP, "claude-code:c-1/main".into())] {
        let context = s.json(&s.alpha, &env, &["context"])?;
        assert_eq!((&context["state"], &context["principals"]), (&json!("unbound"), &Value::Null), "{context}");
        assert!(context["fix"].as_str().is_some_and(|fix| fix.contains("fwd principal add")), "{context}");
        let refused = s.refusal(&env, &["session", "fading"])?;
        assert!(refused.starts_with(&not_named(&agent)), "{refused}");
    }
    assert_eq!(s.json(&s.alpha, &[], &["principal", "list", "--all"])?, before);
    Ok(())
}
