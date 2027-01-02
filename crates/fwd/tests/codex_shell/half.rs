//! A shell that carries one of the two variables Codex sets and not the other, or one that holds no id. fwd
//! cannot tell which thread a command typed there is, so one that names nobody to act as is refused before
//! it runs, as one that carries half of Claude Code's stamp is, and does not act as the person.

use super::*;

const SET: &str = "is set";
const UNSET: &str = "is not set";
const NO_ID: &str = "is set to what is no id (1 to 128 letters, digits, `.`, `_` and `-`)";

/// The refusal of a command typed where the two variables are as `session` and `thread` say.
fn told(session: &str, thread: &str) -> String {
    format!("CODEX_SESSION_ID and CODEX_THREAD_ID together name the Codex thread whose shell a command is typed in: here CODEX_SESSION_ID {session}, and CODEX_THREAD_ID {thread}, so fwd cannot tell which thread, if any, runs this command. Give `--as <name>`, which says whom the command acts as, or set both variables, or neither\n")
}

/// Every command that names nobody is refused, a read, a write and a hook's alike, with which variable is
/// there and which is not or holds no id, and nothing is written. So is one that carries half of Claude
/// Code's stamp. Each way out the sentence gives is one: a name, both variables, and neither.
#[test]
fn a_bare_command_of_half_a_thread_is_refused_before_it_runs() -> Result<()> {
    let s = Scratch::new()?;
    s.json(&s.alpha, &shell(ROOT, ROOT), &["principal", "add", "impl-zed", "--role", "implementer"])?;
    let state = || Ok::<_, anyhow::Error>((s.json(&s.alpha, &[], &["task", "list"])?, s.principals("impl-new")?));
    let before = state()?;
    let writes = [&["task", "create", "A task"][..], &["principal", "add", "impl-new", "--role", "implementer"]];
    let no_id = format!("{ROOT} ");
    for (env, session, thread) in [
        (vec![("CODEX_SESSION_ID", ROOT)], SET, UNSET),
        (vec![("CODEX_THREAD_ID", ROOT)], UNSET, SET),
        (vec![("CODEX_SESSION_ID", ROOT), ("CODEX_THREAD_ID", "")], SET, UNSET),
        (vec![("CODEX_SESSION_ID", no_id.as_str()), ("CODEX_THREAD_ID", ROOT)], NO_ID, SET),
    ] {
        for args in READS.iter().chain(&writes) {
            let refused = s.refusal(&env, args)?;
            assert!(refused.ends_with(&told(session, thread)), "{env:?} {args:?}: {refused}");
        }
    }
    let no_text = s
        .command(&s.alpha, "json", &[("CODEX_THREAD_ID", ROOT)], &["whoami"])
        .env("CODEX_SESSION_ID", OsStr::from_bytes(b"\xff"))
        .stdin(Stdio::null())
        .output()?;
    let no_text = Ended::from(no_text)?;
    assert!(no_text.status != Some(0) && no_text.err.ends_with(&told(NO_ID, SET)), "{no_text:?}");

    let half = [("CODEX_THREAD_ID", ROOT)];
    let hook = s.ended(&s.alpha, "hook", &half, &["inbox", "pop"])?;
    assert!(hook.status != Some(0) && hook.err.ends_with(&told(UNSET, SET)), "{hook:?}");
    for args in READS.iter().chain(&writes) {
        let refused = s.refusal(&[("FWD_CLAUDE_AGENT", "main")], args)?;
        assert!(refused.contains("set both, or neither"), "{args:?}: {refused}");
    }
    assert_eq!(state()?, before);

    assert_eq!(s.whoami(&s.alpha, &shell(ROOT, ROOT))?.0, "impl-zed");
    assert_eq!(s.whoami(&s.alpha, &[])?.0, "tester");
    assert_eq!(s.whoami(&s.alpha, &[&half[..], &[("FWD_AS", "impl-zed")]].concat())?, (json!("impl-zed"), Value::Null));
    assert_eq!(s.files_as(&half, &["--as", "tester"])?, s.principal("tester")?["id"]);
    Ok(())
}

/// What needs nobody who runs it answers there as in any shell: the machine's commands, and the two that
/// read of a session they name, its context and the ages of what it holds.
#[test]
fn a_command_that_asks_for_nobody_runs_in_the_shell_of_half_a_thread() -> Result<()> {
    let s = Scratch::new()?;
    s.json(&s.alpha, &shell(ROOT, ROOT), &["principal", "add", "impl-zed", "--role", "implementer"])?;
    let half = [("CODEX_SESSION_ID", ROOT)];
    for args in [
        &["project", "show"][..],
        &["ui", "--no-open"],
        &["context", "--session", ROOT],
        &["session", "fading", ROOT],
    ] {
        let (there, anywhere) = (s.ended(&s.alpha, "json", &half, args)?, s.ended(&s.alpha, "json", &[], args)?);
        assert_eq!(there.status, Some(0), "{args:?}: {there:?}");
        assert_eq!(there, anywhere, "{args:?}");
    }
    Ok(())
}
