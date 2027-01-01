//! What a thread is told of itself and of the principal it works as: the line after a command run by
//! `--as` that says how the thread becomes that principal, what `fwd whoami` says of the thread, and
//! the refusals that name `fwd principal bind` or the way around one.

use super::*;
use fwd_core::model::PrincipalKind;

/// The line that says how `thread` becomes `name`, with `options` among those of the command it names.
fn hint(name: &str, options: &str, thread: &str) -> String {
    format!(
        "fwd: @{name} is bound to no agent. If it is this thread's own principal, `fwd --as {name} {options}principal bind {name}` binds it to this thread ({thread}), once: the session's page then shows its work, and its commands need no `--as`.\n"
    )
}

/// A thread nobody is bound to that acts as an agent's principal nobody is bound to is told, after the
/// command's own output, how it becomes that principal, be the name typed or FWD_AS's and the command a
/// read, a write or the one that makes the principal; what the command prints and its exit status are
/// another shell's. The command the line names binds it, and no later command says it.
#[test]
fn a_thread_that_works_by_name_is_told_how_to_bind_the_principal() -> Result<()> {
    let s = Scratch::new()?;
    let (env, thread) = (shell(ROOT, ROOT), subject(ROOT, ROOT));
    s.unbound("lead-old", "lead")?;
    let by_name = |env: &[(&str, &str)], format: &str| {
        s.ended(&s.alpha, format, env, &["--as", "lead-old", "task", "list", "--mine"])
    };
    for format in ["json", "text"] {
        let (elsewhere, here) = (by_name(&[], format)?, by_name(&env, format)?);
        assert_eq!((here.status, &here.out), (elsewhere.status, &elsewhere.out));
        assert_eq!((elsewhere.err.as_str(), here.err), ("", hint("lead-old", "", &thread)));
    }
    let by_variable = s.ended(&s.alpha, "json", &[&env[..], &[("FWD_AS", "lead-old")]].concat(), &["whoami"])?;
    assert_eq!(by_variable.err, hint("lead-old", "", &thread));
    let writes = s.ended(&s.alpha, "json", &env, &["--as", "lead-old", "task", "create", "A task"])?;
    assert_eq!((writes.status, writes.err), (Some(0), hint("lead-old", "", &thread)));
    let add = ["--as", "impl-new", "principal", "add", "impl-new", "--role", "implementer"];
    assert_eq!(s.ended(&s.alpha, "json", &env, &add)?.err, hint("impl-new", "", &thread));

    let bind = s.ended(&s.alpha, "json", &env, &["--as", "lead-old", "principal", "bind", "lead-old"])?;
    assert_eq!((bind.status, bind.err.as_str()), (Some(0), ""));
    assert_eq!(by_name(&env, "json")?.err, "");
    Ok(())
}

/// A command that ran in another project than one typed in the same folder would is told a command that
/// names that project, and which binds the principal there.
#[test]
fn the_bind_a_thread_is_told_names_the_project_the_command_was_sent_to() -> Result<()> {
    let s = Scratch::new()?;
    let (env, thread) = (shell(ROOT, ROOT), subject(ROOT, ROOT));
    s.unbound("lead-old", "lead")?;
    let sent = s.ended(&s.beta, "json", &env, &["--as", "lead-old", "--project", "alpha", "task", "list"])?;
    assert_eq!(sent.err, hint("lead-old", "--project 'alpha' ", &thread));
    s.json(&s.beta, &env, &["--as", "lead-old", "--project", "alpha", "principal", "bind", "lead-old"])?;
    assert_eq!(s.principal("lead-old")?["subject"], thread);
    Ok(())
}

/// The line is not said where the bind it names would be refused or would not put the thread to work, nor
/// to what is no thread's command, nor in a hook's output.
#[tokio::test(flavor = "multi_thread")]
async fn a_thread_is_told_of_no_bind_that_would_not_serve_it() -> Result<()> {
    let s = Scratch::new()?;
    let (lead, gone, free) = (shell(ROOT, ROOT), shell(ROOT, SPAWNED), shell(OTHER, OTHER));
    s.json(&s.alpha, &lead, &["principal", "add", "lead-zed", "--role", "lead"])?;
    s.json(&s.alpha, &gone, &["principal", "add", "impl-gone", "--role", "implementer"])?;
    s.json(&s.alpha, &gone, &["principal", "retire", "impl-gone"])?;
    for (name, role) in [("lead-old", "lead"), ("impl-old", "implementer"), ("impl-retired", "implementer")] {
        s.unbound(name, role)?;
    }
    s.json(&s.alpha, &[], &["principal", "retire", "impl-retired"])?;
    s.unbound("impl-succeeded", "implementer")?;
    s.json(&s.alpha, &[], &["--as", "impl-next", "principal", "add", "impl-next", "--succeeds", "impl-succeeded"])?;
    let client = s.client().await?;
    s.unbound("impl-shared", "implementer")?;
    let sharing = ops::ensure_principal(&client.graph, "impl-shared", "Shared", PrincipalKind::Human, None);
    client.while_writing(sharing).await?;
    let shared = s.principals("impl-shared")?.into_iter().find(|p| p["kind"] == "agent").unwrap_or_default();
    let shared = shared["id"].as_str().ok_or_else(|| anyhow!("no id in {shared}"))?;

    let told = |env: &[(&str, &str)], name: &str| -> Result<bool> {
        let ended = s.ended(&s.alpha, "json", env, &["--as", name, "task", "list"])?;
        assert_eq!(ended.status, Some(0), "{ended:?}");
        Ok(ended.err.contains("is bound to no agent"))
    };
    let another = shell(ROOT, OTHER);
    assert!(told(&free, "lead-old")? && told(&free, "impl-old")? && told(&another, "impl-old")?);
    for (env, name, why) in [
        (&lead[..], "impl-old", "a principal at work is bound to the thread"),
        (&gone, "impl-old", "a retired principal is bound to the thread"),
        (&shell(OTHER, ROOT), "impl-old", "one is bound to the thread's id under another session"),
        (&another, "lead-old", "the thread's session has a lead"),
        (&free, "tester", "a person's"),
        (&free, "lead-zed", "bound to another agent"),
        (&free, "impl-retired", "retired"),
        (&free, "impl-succeeded", "succeeded"),
        (&free, shared, "its name is another's too"),
        (&[], "impl-old", "no thread's command"),
        (&free[..1], "impl-old", "half a thread"),
        (&[&free[..], &[("CLAUDE_CODE_SESSION_ID", "c-1")]].concat(), "impl-old", "a Claude Code session's"),
    ] {
        assert!(!told(env, name)?, "{why}");
    }
    let bare = s.ended(&s.alpha, "json", &free, &["task", "list"])?;
    assert_eq!(bare.err, "", "no name is given");
    let hook = ["--as", "impl-old", "inbox", "pop", "--hook-event", "PostToolBatch"];
    assert_eq!(s.ended(&s.alpha, "hook", &free, &hook)?.err, "");
    let refused = s.refusal(&free, &["--as", "impl-old", "task", "show", "nothing"])?;
    assert!(!refused.contains("is bound to no agent"), "{refused}");
    Ok(())
}

/// The lead of a thread's session is one at work that holds lead: an implementer at work there and a lead
/// that has retired keep no thread of it from being told, or from binding the lead it works as.
#[test]
fn a_session_with_no_lead_at_work_takes_the_one_a_thread_binds() -> Result<()> {
    let s = Scratch::new()?;
    s.json(&s.alpha, &shell(ROOT, SPAWNED), &["principal", "add", "impl-zed", "--role", "implementer"])?;
    s.json(&s.alpha, &shell(ROOT, OTHER), &["principal", "add", "lead-gone", "--role", "lead"])?;
    s.json(&s.alpha, &[], &["principal", "retire", "lead-gone"])?;
    s.unbound("lead-old", "lead")?;
    let (env, thread) = (shell(ROOT, ROOT), subject(ROOT, ROOT));
    let read = s.ended(&s.alpha, "json", &env, &["--as", "lead-old", "task", "list"])?;
    assert_eq!(read.err, hint("lead-old", "", &thread));
    let bound = s.json(&s.alpha, &env, &["--as", "lead-old", "principal", "bind", "lead-old"])?;
    assert_eq!(bound["subject"], thread, "{bound}");
    Ok(())
}

/// `fwd principal add` with no name to act as, by which a lead that works by `--as` may add a helper, says
/// where it makes the principal the thread's: one it makes, as another's successor too, and one it brings
/// back. It says nothing where the principal is bound to nothing, where it was at work on the thread
/// already, or in a hook's output.
#[test]
fn a_thread_is_told_when_a_principal_it_adds_is_its_own() -> Result<()> {
    let s = Scratch::new()?;
    let bound = |name: &str, (session, thread): (&str, &str)| {
        format!(
            "fwd: @{name} is bound to this thread ({}) now: from here on the thread's commands in project `alpha` act as it where they give neither `--as` nor FWD_AS\n",
            subject(session, thread)
        )
    };
    let env = shell(ROOT, ROOT);
    let said = |env: &[(&str, &str)], format: &str, args: &[&str]| -> Result<String> {
        let ended = s.ended(&s.alpha, format, env, args)?;
        assert_eq!(ended.status, Some(0), "{args:?}: {ended:?}");
        Ok(ended.err)
    };
    let add = |name| ["principal", "add", name, "--role", "implementer"];
    assert_eq!(said(&env, "json", &add("impl-1"))?, bound("impl-1", (ROOT, ROOT)));
    assert_eq!(said(&env, "json", &add("impl-1"))?, "", "it was at work on the thread");
    assert_eq!(said(&env, "json", &add("impl-2"))?, "", "it is bound to nothing");
    s.json(&s.alpha, &env, &["principal", "retire", "impl-1"])?;
    assert_eq!(said(&env, "text", &["principal", "add", "impl-1"])?, bound("impl-1", (ROOT, ROOT)));
    let succeeds = ["principal", "add", "impl-3", "--succeeds", "impl-2"];
    assert_eq!(said(&shell(ROOT, SPAWNED), "json", &succeeds)?, bound("impl-3", (ROOT, SPAWNED)));
    assert_eq!(said(&shell(OTHER, OTHER), "hook", &add("impl-4"))?, "");
    assert_eq!(s.principal("impl-4")?["subject"], subject(OTHER, OTHER));
    Ok(())
}

/// `fwd whoami` says the thread, its session by the name `fwd session view` takes, and who is bound to
/// it in the project, whoever the command acts as: nobody, one at work, or two, of whom neither is the
/// thread's. A shell that is no thread's has none.
#[tokio::test(flavor = "multi_thread")]
async fn whoami_says_the_thread_whoever_the_command_acts_as() -> Result<()> {
    let s = Scratch::new()?;
    let (env, own) = (shell(ROOT, SPAWNED), subject(ROOT, SPAWNED));
    s.unbound("lead-old", "lead")?;
    let whoami = |env: &[(&str, &str)], options: &[&str]| s.json(&s.alpha, env, &[options, &["whoami"]].concat());
    let line = |options: &[&str]| -> Result<Option<String>> {
        let text = s.ended(&s.alpha, "text", &env, &[options, &["whoami"]].concat())?;
        Ok(text.out.lines().find_map(|line| line.strip_prefix("codex_thread: ")).map(str::to_string))
    };
    let said = |bound: &str| Some(format!("{own} of the session codex:{ROOT}, {bound}"));

    assert_eq!(whoami(&[], &[])?["codex_thread"], Value::Null);
    let nobody = json!({"subject": own, "session": format!("codex:{ROOT}"), "principal": null, "why": null});
    for options in [&[][..], &["--as", "lead-old"]] {
        let me = whoami(&env, options)?;
        assert_eq!((&me["codex_thread"], &me["subject"]), (&nobody, &Value::Null), "{options:?}");
        assert_eq!(line(options)?, said("bound to no principal of this project"));
    }

    s.json(&s.alpha, &env, &["principal", "add", "impl-zed", "--role", "implementer"])?;
    for (options, acts_as, carries) in
        [(&[][..], "impl-zed", json!(own)), (&["--as", "lead-old"], "lead-old", Value::Null)]
    {
        let me = whoami(&env, options)?;
        assert_eq!((&me["principal"]["handle"], &me["subject"]), (&json!(acts_as), &carries));
        assert_eq!(me["codex_thread"]["principal"]["id"], s.principal("impl-zed")?["id"]);
        assert_eq!(line(options)?, said("bound to @impl-zed"));
    }

    s.bind_beside("impl-two", &own).await?;
    let two = whoami(&env, &["--as", "lead-old"])?["codex_thread"].clone();
    assert_eq!(two["principal"], Value::Null);
    let why = two["why"].as_str().unwrap_or_default();
    assert!(why.contains("2 principals of this project that are not retired are bound to"), "{two}");
    assert_eq!(line(&["--as", "lead-old"])?, said(why));
    Ok(())
}

/// The sentences that lead an agent to `fwd principal bind` say it for a thread as for an agent of Claude
/// Code's: the refusal of a command that carries neither, and of a name that is taken by a principal
/// nobody is bound to.
#[test]
fn the_sentences_that_lead_to_a_bind_say_it_for_a_thread() -> Result<()> {
    let s = Scratch::new()?;
    s.unbound("impl-old", "implementer")?;
    let none = s.refusal(&[], &["--as", "impl-old", "principal", "bind", "impl-old"])?;
    assert!(none.contains("run it from a Codex thread's shell, or from a Claude Code session"), "{none}");
    let taken = s.refusal(&shell(ROOT, ROOT), &["principal", "add", "impl-old", "--role", "implementer"])?;
    let bind = "if it is yours, take it over, once: `fwd --as impl-old principal bind impl-old`";
    assert!(taken.contains("the name `impl-old` is taken") && taken.contains(bind), "{taken}");
    Ok(())
}

/// A thread whose own principal has retired, and that asks to be bound to another, is told who binds it
/// one: the person, whose command then does, though the retired one holds the thread still. A write it
/// is refused says nothing of it.
#[test]
fn a_thread_whose_principal_retired_is_told_who_binds_it_another() -> Result<()> {
    let s = Scratch::new()?;
    let (env, thread) = (shell(ROOT, ROOT), subject(ROOT, ROOT));
    s.json(&s.alpha, &env, &["principal", "add", "impl-gone", "--role", "implementer"])?;
    s.json(&s.alpha, &env, &["principal", "retire", "impl-gone"])?;
    s.unbound("lead-old", "lead")?;
    let refused = s.refusal(&env, &["--as", "lead-old", "principal", "bind", "lead-old"])?;
    let person = format!("only a person binds another, a lead, with `fwd admin bind <its name> --subject {thread}`");
    assert!(refused.contains("`@impl-gone` is retired") && refused.contains(&person), "{refused}");
    let write = s.refusal(&env, &["--as", "impl-gone", "task", "create", "x"])?;
    assert!(write.contains("`@impl-gone` is retired") && !write.contains("admin bind"), "{write}");
    let bound = s.json(&s.alpha, &[], &["admin", "bind", "lead-old", "--subject", &thread])?;
    assert_eq!(bound["subject"], thread);
    assert_eq!(s.whoami(&s.alpha, &env)?.0, "lead-old");
    Ok(())
}
