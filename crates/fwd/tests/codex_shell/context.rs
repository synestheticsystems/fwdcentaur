//! `fwd context` typed in a thread's shell with no name to act as: what each principal at work bound to the
//! thread holds, in every project and from any folder, as a Claude Code agent's shows; and, where none is,
//! one line that says so and what the thread does about it, each command of which is typed as printed.

use super::bare::{filled, A_PERSON, ROLES};
use super::*;

const STAMP: [(&str, &str); 2] = [("FWD_CLAUDE_SESSION", "c-1"), ("FWD_CLAUDE_AGENT", "main")];

impl Scratch {
    /// The text `fwd <options> context` prints in `dir` with `env`, which must succeed.
    fn context(&self, dir: &Path, env: &[(&str, &str)], options: &[&str]) -> Result<String> {
        let ended = self.ended(dir, "text", env, &[options, &["context"]].concat())?;
        assert_eq!(ended.status, Some(0), "{ended:?}");
        Ok(ended.out)
    }

    /// Adds the agent whose command has `env` to the project of `dir`, and gives it a task in progress there
    /// whose title is its name.
    fn works(&self, dir: &Path, env: &[(&str, &str)], name: &str) -> Result<()> {
        self.json(dir, env, &["principal", "add", name, "--role", "implementer"])?;
        let task = self.json(dir, env, &["task", "create", &format!("Held by {name}")])?;
        let id = task["record"]["id"].as_str().ok_or_else(|| anyhow!("no id in {task}"))?;
        self.json(dir, env, &["task", "start", id])?;
        Ok(())
    }
}

/// An agent is shown what it holds in the one project it is bound in from there, from a project it is not
/// bound in and from a folder that is no project's; and bound in two, what it holds in both, from each. A
/// thread is, and so is an agent of Claude Code's.
#[test]
fn a_thread_is_shown_what_it_holds_in_every_project_from_any_folder_as_a_claude_code_agent_is() -> Result<()> {
    let s = Scratch::new()?;
    let folders = [s.alpha.as_path(), s.beta.as_path(), s.dir.path()];
    for (env, name) in [(shell(ROOT, ROOT), "impl-zed"), (STAMP, "impl-claude")] {
        let holds = |dir: &Path, project: &str| -> Result<bool> {
            Ok(s.context(dir, &env, &[])?.contains(&format!("Held by {name}-{project}")))
        };
        s.works(&s.alpha, &env, &format!("{name}-alpha"))?;
        for dir in folders {
            assert!(holds(dir, "alpha")? && !holds(dir, "beta")?, "{name} in {}", dir.display());
        }
        s.works(&s.beta, &env, &format!("{name}-beta"))?;
        for dir in folders {
            assert!(holds(dir, "alpha")? && holds(dir, "beta")?, "{name} in {}", dir.display());
        }
    }
    Ok(())
}

/// A thread nobody is bound to in any project is told so, and the command that names it: for the project its
/// command runs in, and from a folder that is no project's with the project left to it.
#[test]
fn a_thread_bound_nowhere_is_told_the_command_that_names_it() -> Result<()> {
    let s = Scratch::new()?;
    let told = |thread: &str, place: &str, flag: &str| {
        format!("fwd: nothing to show: no principal is bound to the agent {} in any project; name yourself and select your role{place}, `fwd {flag}principal add <name> --role {ROLES}`, with a name no other principal of this project has{A_PERSON}", subject(thread, thread))
    };
    for (thread, dir, options, place, flag, name) in [
        (ROOT, s.alpha.as_path(), &[][..], "", "", "impl-one"),
        (SPAWNED, s.beta.as_path(), &["--project", "alpha"][..], "", "--project 'alpha' ", "impl-two"),
        (OTHER, s.dir.path(), &[][..], " in the project you work in", "--project <project> ", "impl-three"),
    ] {
        let env = shell(thread, thread);
        let said = s.context(dir, &env, options)?;
        assert_eq!(said, told(thread, place, flag));
        let names = filled(printed(&said, "principal add")?, name, "implementer").replace("<project>", "alpha");
        s.types(dir, &env, &names)?;
        assert!(s.context(dir, &env, options)?.contains(name));
        assert_eq!(s.principal(name)?["subject"], subject(thread, thread));
    }
    assert!(s.context(&s.alpha, &shell(ROOT, SPAWNED), &["--as", "tester"])?.contains("tester"));
    Ok(())
}

/// An agent whose own principal has retired is told that it is retired, never that it has none, and the
/// command that brings it back, which does from whichever folder it is told in: a thread in the words of its
/// recognizer, and an agent of Claude Code's.
#[test]
fn a_thread_and_a_claude_code_agent_whose_principal_retired_are_told_how_it_comes_back() -> Result<()> {
    let s = Scratch::new()?;
    let (thread, claude) = (subject(ROOT, ROOT), "claude-code:c-1/main".to_string());
    for (env, agent, name, ends) in
        [(shell(ROOT, ROOT), thread, "impl-zed", A_PERSON), (STAMP, claude, "impl-claude", "\n")]
    {
        s.works(&s.alpha, &env, name)?;
        for (dir, options, flag) in [
            (s.alpha.as_path(), &[][..], ""),
            (s.beta.as_path(), &[][..], "--project 'alpha' "),
            (s.beta.as_path(), &["--project", "alpha"][..], "--project 'alpha' "),
            (s.dir.path(), &[][..], "--project 'alpha' "),
        ] {
            s.json(&s.alpha, &env, &["principal", "retire", name])?;
            let way = format!("@{name} in alpha is retired, and comes back with `fwd {flag}principal add {name} --role implementer`, run as it");
            let said = s.context(dir, &env, options)?;
            let line =
                format!("fwd: nothing to show: no principal at work is bound to the agent {agent} in any project: ");
            assert_eq!(said, format!("{line}{way}{ends}"));
            let json = s.json(dir, &env, &[options, &["context"]].concat())?;
            assert_eq!((&json["state"], &json["fix"]), (&json!("unbound"), &json!(format!("{way}{ends}").trim_end())));
            s.types(dir, &env, printed(&said, "principal add")?)?;
            assert!(s.context(dir, &env, options)?.contains(&format!("Held by {name}")));
        }
    }
    Ok(())
}

/// A thread whose principals of two projects have retired is told of each, the one of the project its
/// command runs in first, whether another carries on its job, and what may keep a lead from coming back.
#[test]
fn a_thread_whose_principals_retired_is_told_of_each() -> Result<()> {
    let s = Scratch::new()?;
    let env = shell(ROOT, ROOT);
    s.json(&s.alpha, &env, &["principal", "add", "impl-old", "--role", "implementer"])?;
    s.json(&s.alpha, &[], &["--as", "impl-new", "principal", "add", "impl-new", "--succeeds", "impl-old"])?;
    s.json(&s.beta, &env, &["principal", "add", "lead-zed", "--role", "lead"])?;
    s.json(&s.beta, &env, &["principal", "retire", "lead-zed"])?;
    let said = s.context(&s.beta, &env, &[])?;
    let unless =
        ", unless another holds its role (the lead of this thread's session, or the triage agent of what it serves)";
    let told = format!("@lead-zed in beta is retired, and comes back with `fwd principal add lead-zed --role lead`, run as it{unless}; @impl-old in alpha is retired, succeeded by @impl-new, which carries on its job, and comes back with `fwd --project 'alpha' principal add impl-old --role {ROLES}`, run as it{unless}{A_PERSON}");
    assert!(said.ends_with(&format!(" in any project: {told}")), "{said}");
    s.types(&s.beta, &env, &filled(printed(&said, "impl-old")?, "", "implementer"))?;
    assert!(s.context(&s.beta, &env, &[])?.contains("impl-old"));
    s.json(&s.alpha, &env, &["principal", "retire", "impl-old"])?;
    s.types(&s.beta, &env, printed(&said, "lead-zed")?)?;
    assert!(s.context(&s.beta, &env, &[])?.contains("lead-zed"));
    Ok(())
}

/// A thread whose id a principal at work is bound to under another session is told what keeps it from one,
/// and the two commands that let it have one, from the project that principal is in and from another. It is
/// never told that nobody is bound to it alone.
#[test]
fn a_thread_bound_under_another_session_is_told_so_from_any_project() -> Result<()> {
    let s = Scratch::new()?;
    let (before, now) = (shell(ROOT, SPAWNED), shell(OTHER, SPAWNED));
    s.json(&s.alpha, &before, &["principal", "add", "impl-zed", "--role", "implementer"])?;
    let id = s.principal("impl-zed")?["id"].as_str().unwrap_or_default().to_string();
    let told = |place: &str, flag: &str| {
        format!(
            "fwd: nothing to show: {place}this thread, {SPAWNED}, is bound to @impl-zed as {}, under another session than its present one ({OTHER}): fwd refuses rather than make the thread a second principal. No command moves a principal to another session; a person can retire @impl-zed in a terminal (`fwd {flag}principal retire {id}`), and the thread then names itself, `fwd {flag}principal add <name> --role {ROLES}`, with a name no other principal of this project has, its earlier work staying with @impl-zed{A_PERSON}",
            subject(ROOT, SPAWNED)
        )
    };
    assert_eq!(s.context(&s.alpha, &now, &[])?, told("", ""));
    let said = s.context(&s.beta, &now, &[])?;
    assert_eq!(said, told("in project alpha, ", "--project 'alpha' "));
    s.types(&s.beta, &[], printed(&said, "principal retire")?)?;
    s.types(&s.beta, &now, &filled(printed(&said, "principal add")?, "impl-new", "implementer"))?;
    assert!(s.context(&s.beta, &now, &[])?.contains("impl-new"));
    assert_eq!(s.principal("impl-zed")?["subject"], subject(ROOT, SPAWNED));
    Ok(())
}
