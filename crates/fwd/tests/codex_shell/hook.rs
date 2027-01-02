//! A command given `--format hook`, typed in a thread's shell with no name to act as and no hook's JSON on
//! its standard input: a hook's, which fails no turn of a thread that is no principal at work.

use super::*;

/// Each hook's command prints nothing, marks nothing read and succeeds for a thread nobody is bound to, for
/// one whose principal has retired and for one whose id is bound under another session, as it does for an
/// agent of Claude Code's in the first two. Without `--format hook`, the thread's `inbox pop` is refused.
#[test]
fn a_hooks_command_of_a_thread_that_is_no_principal_at_work_prints_nothing_as_claude_codes_does() -> Result<()> {
    let s = Scratch::new()?;
    let stamp = |session| [("FWD_CLAUDE_SESSION", session), ("FWD_CLAUDE_AGENT", "main")];
    for (env, name) in [(shell(ROOT, ROOT), "impl-gone"), (stamp("c-gone"), "impl-left")] {
        s.json(&s.alpha, &env, &["principal", "add", name, "--role", "implementer"])?;
        s.json(&s.alpha, &[], &["ask", "Which port?", "--to", name])?;
        s.json(&s.alpha, &env, &["principal", "retire", name])?;
    }
    s.json(&s.alpha, &shell(ROOT, SPAWNED), &["principal", "add", "impl-zed", "--role", "implementer"])?;
    s.json(&s.alpha, &shell(ROOT, SPAWNED), &["ask", "Which host?", "--to", "tester"])?;
    let unread = || -> Result<Vec<Value>> {
        let of = |name| s.json(&s.alpha, &[], &["inbox", "--unread", "--for", name]);
        ["impl-gone", "impl-left", "tester"].into_iter().map(of).collect()
    };
    let before = unread()?;
    assert!(before.iter().all(|inbox| inbox.as_array().is_some_and(|unread| unread.len() == 1)), "{before:?}");

    let nothing = Ended { status: Some(0), out: String::new(), err: String::new() };
    for command in fwd::RUN_BY_HOOKS.iter().chain(&["context"]) {
        let args = &command.split(' ').collect::<Vec<_>>()[..];
        for (session, thread) in [(OTHER, OTHER), (ROOT, ROOT), (OTHER, SPAWNED)] {
            assert_eq!(s.ended(&s.alpha, "hook", &shell(session, thread), args)?, nothing, "{thread}: {args:?}");
        }
        for session in ["c-new", "c-gone"] {
            assert_eq!(s.claudes_hook(session, &[], args)?, nothing, "{session}: {args:?}");
        }
    }
    for (session, thread, why) in [
        (OTHER, OTHER, "has not named itself"),
        (ROOT, ROOT, "`@impl-gone` is retired"),
        (OTHER, SPAWNED, "is bound to @impl-zed as"),
    ] {
        let refused = s.refusal(&shell(session, thread), &["inbox", "pop"])?;
        assert!(refused.contains(why), "{refused}");
    }
    assert_eq!(unread()?, before);
    Ok(())
}

/// What no hook runs is refused in the hook's form as it is without it, and nothing is written: to a thread
/// nobody is bound to, with the command that names it, and to one whose principal has retired, with the one
/// that brings it back.
#[test]
fn a_write_no_hook_runs_is_refused_in_the_hooks_form_too() -> Result<()> {
    let s = Scratch::new()?;
    let (unnamed, retired) = (shell(OTHER, OTHER), shell(ROOT, ROOT));
    s.json(&s.alpha, &retired, &["principal", "add", "impl-gone", "--role", "implementer"])?;
    s.json(&s.alpha, &retired, &["principal", "retire", "impl-gone"])?;
    let create = ["task", "create", "A task"];
    for (env, way) in [(unnamed, "`fwd principal add <name> --role"), (retired, "`fwd principal add impl-gone --role")]
    {
        let hooks = s.ended(&s.alpha, "hook", &env, &create)?;
        assert!(hooks.status != Some(0) && hooks.err.contains(way), "{hooks:?}");
        assert_eq!(hooks.err, s.refusal(&env, &create)?);
    }
    assert_eq!(s.json(&s.alpha, &[], &["task", "list"])?, json!([]));
    Ok(())
}

/// The command that names a thread does so in the hook's form too, and a thread that has a principal at work
/// has its notifications and what it holds from its hooks' commands.
#[test]
fn a_hooks_command_of_a_thread_that_named_itself_is_its_principals() -> Result<()> {
    let s = Scratch::new()?;
    let env = shell(ROOT, ROOT);
    let add = s.ended(&s.alpha, "hook", &env, &["principal", "add", "impl-zed", "--role", "implementer"])?;
    assert_eq!(add.status, Some(0), "{add:?}");
    assert_eq!(s.principal("impl-zed")?["subject"], subject(ROOT, ROOT));
    s.json(&s.alpha, &[], &["ask", "Which port?", "--to", "impl-zed"])?;
    for args in [&["context"][..], &["inbox", "pop"]] {
        let ended = s.ended(&s.alpha, "hook", &env, args)?;
        assert!(ended.status == Some(0) && ended.out.contains("Which port?"), "{args:?}: {ended:?}");
    }
    assert_eq!(s.json(&s.alpha, &env, &["inbox", "--unread"])?, json!([]));
    Ok(())
}

/// A hook's `fwd context` given a scope that does not exist fails for an agent of Claude Code's that no
/// principal is bound to, as for any other, so that a wrong FWD_SCOPE is seen.
#[test]
fn a_hooks_context_given_a_scope_that_does_not_exist_fails() -> Result<()> {
    let s = Scratch::new()?;
    let failed = s.claudes_hook("c-1", &[("FWD_SCOPE", "zzzzzzzz")], &["context"])?;
    let told = "Error: no scope has an id starting with `zzzzzzzz`\n".to_string();
    assert_eq!(failed, Ended { status: Some(1), out: String::new(), err: told });
    Ok(())
}

/// Given a deadline, a hook's `fwd context` always prints one line, which says what the thread or the agent
/// of Claude Code's does to hold something.
#[test]
fn a_hooks_context_given_a_deadline_says_why_it_shows_nothing() -> Result<()> {
    let s = Scratch::new()?;
    let args = ["context", "--timeout", "60"];
    for (ended, agent) in [
        (s.ended(&s.alpha, "hook", &shell(ROOT, ROOT), &args)?, subject(ROOT, ROOT)),
        (s.claudes_hook("c-1", &[], &args)?, "claude-code:c-1/main".to_string()),
    ] {
        let line =
            format!("fwd: nothing to show: no principal is bound to the agent {agent} in any project; name yourself");
        assert!(ended.status == Some(0) && ended.out.contains(&line), "{ended:?}");
    }
    Ok(())
}
