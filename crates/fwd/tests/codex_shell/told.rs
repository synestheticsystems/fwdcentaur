//! What a thread is told of itself and of the principal it works as: the line after a command run by
//! `--as` that says how the thread becomes that principal, what `fwd whoami` says of the thread, and
//! the refusals that name `fwd principal bind` or the way around one.

use super::*;
use fwd_core::model::PrincipalKind;
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;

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
/// names that project, whatever its name holds, and which, typed as it is printed, binds the principal
/// there.
#[test]
fn the_bind_a_thread_is_told_names_the_project_the_command_was_sent_to() -> Result<()> {
    let s = Scratch::new()?;
    let (env, thread) = (shell(ROOT, ROOT), subject(ROOT, ROOT));
    let gamma = s.dir.path().join("gamma");
    s.makes_project(&gamma, "gamma's")?;
    s.json(&gamma, &[], &["--as", "lead-old", "principal", "add", "lead-old", "--role", "lead"])?;
    let sent = s.ended(&s.beta, "json", &env, &["--as", "lead-old", "--project", "gamma's", "task", "list"])?;
    assert_eq!(sent.err, hint("lead-old", r"--project 'gamma'\''s' ", &thread));
    let bound = s.typed(&s.beta, &env, printed(&sent.err, "principal bind")?)?;
    assert_eq!(bound.status, Some(0), "{bound:?}");
    assert_eq!(s.whoami(&gamma, &env)?, (json!("lead-old"), json!(thread)));
    Ok(())
}

/// A line that no one is left to read fails no command: one that is due the line, with its standard error
/// closed, ends and prints as it does in a shell that is no thread's.
#[test]
fn a_line_that_cannot_be_written_fails_no_command() -> Result<()> {
    let s = Scratch::new()?;
    let env = shell(ROOT, ROOT);
    s.unbound("lead-old", "lead")?;
    let read = ["--as", "lead-old", "principal", "list", "--all"];
    assert_ne!(s.ended(&s.alpha, "json", &env, &read)?.err, "", "the line is due");
    let (gone, closed) = UnixStream::pair()?;
    drop(gone);
    let unread =
        s.command(&s.alpha, "json", &env, &read).stdin(Stdio::null()).stderr(OwnedFd::from(closed)).output()?;
    assert_eq!(unread.status.code(), Some(0));
    assert_eq!(String::from_utf8(unread.stdout)?, s.ended(&s.alpha, "json", &[], &read)?.out);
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
    let by_name = [&["--as", "impl-2"][..], &add("impl-2")].concat();
    assert!(!said(&env, "json", &by_name)?.contains("is bound to this thread"), "it is bound to nothing");
    s.json(&s.alpha, &env, &["principal", "retire", "impl-1"])?;
    assert_eq!(said(&env, "text", &["principal", "add", "impl-1"])?, bound("impl-1", (ROOT, ROOT)));
    let succeeds = ["principal", "add", "impl-3", "--succeeds", "impl-2"];
    assert_eq!(said(&shell(ROOT, SPAWNED), "json", &succeeds)?, bound("impl-3", (ROOT, SPAWNED)));
    assert_eq!(said(&shell(OTHER, OTHER), "hook", &add("impl-4"))?, "");
    assert_eq!(s.principal("impl-4")?["subject"], subject(OTHER, OTHER));
    Ok(())
}

/// `fwd whoami` says the thread, its session by the name `fwd session view` takes, and who is bound to
/// it in the project, whoever the command acts as: nobody, one at work, one that has retired, or two, of
/// whom neither is the thread's. A shell that is no thread's has none.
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
    for (options, acts_as, carries) in
        [(&[][..], Value::Null, json!(own)), (&["--as", "lead-old"], json!("lead-old"), Value::Null)]
    {
        let me = whoami(&env, options)?;
        assert_eq!((&me["codex_thread"], &me["subject"]), (&nobody, &carries), "{options:?}");
        assert_eq!(me["principal"]["handle"], acts_as, "{options:?}");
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

    s.json(&s.alpha, &env, &["principal", "retire", "impl-zed"])?;
    let retired = whoami(&env, &[])?;
    assert_eq!((&retired["principal"]["handle"], &retired["subject"]), (&json!("impl-zed"), &json!(own)));
    assert_eq!(retired["codex_thread"]["principal"]["active"], false);
    assert_eq!(line(&[])?, said("bound to @impl-zed, which is retired"));
    s.json(&s.alpha, &env, &["principal", "add", "impl-zed"])?;

    s.bind_beside("impl-two", &own).await?;
    let two = whoami(&env, &["--as", "lead-old"])?["codex_thread"].clone();
    assert_eq!(two["principal"], Value::Null);
    let why = two["why"].as_str().unwrap_or_default();
    assert!(why.contains("2 principals of this project that are not retired are bound to"), "{two}");
    assert!(why.contains("or the thread itself does from its shell"), "{two}");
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
    let where_from = "run it from the shell of a Codex thread that was not started inside a Claude Code session, or from a Claude Code session with the fwd plugin installed";
    assert!(none.contains(where_from), "{none}");
    let inside = [&[("CLAUDE_CODE_SESSION_ID", "c-1")][..], &shell(ROOT, ROOT)].concat();
    let none = s.refusal(&inside, &["--as", "impl-old", "principal", "bind", "impl-old"])?;
    assert!(none.contains(where_from), "{none}");
    let taken = s.refusal(&shell(ROOT, ROOT), &["principal", "add", "impl-old", "--role", "implementer"])?;
    let bind = format!(
        "if it is yours, take it over, once: `fwd --as impl-old principal bind impl-old`{}",
        super::bare::A_PERSON
    );
    assert!(taken.contains("the name `impl-old` is taken") && taken.ends_with(&bind), "{taken}");
    let bound = s.typed(&s.alpha, &shell(ROOT, ROOT), printed(&taken, "principal bind")?)?;
    assert_eq!(bound.status, Some(0), "{bound:?}");
    assert_eq!(s.whoami(&s.alpha, &shell(ROOT, ROOT))?, (json!("impl-old"), json!(subject(ROOT, ROOT))));
    Ok(())
}

/// An agent of either harness that asks, from a folder of beta, for a name in alpha that nobody is bound to is
/// given the bind of alpha's principal of that name, which binds that one when it is typed in beta as it was
/// printed, where beta has one of the same name too.
#[test]
fn the_bind_of_a_taken_name_binds_the_principal_of_the_project_it_was_refused_in() -> Result<()> {
    let s = Scratch::new()?;
    let stamp = [("FWD_CLAUDE_SESSION", "c-1"), ("FWD_CLAUDE_AGENT", "main")];
    for (env, agent, name, ends) in [
        (shell(ROOT, ROOT), subject(ROOT, ROOT), "impl-old", super::bare::A_PERSON),
        (stamp, "claude-code:c-1/main".to_string(), "impl-older", "\n"),
    ] {
        s.unbound(name, "implementer")?;
        let add = ["principal", "add", name, "--role", "implementer"];
        s.json(&s.beta, &[], &[&["--as", name][..], &add].concat())?;
        let refused = s.ended(&s.beta, "json", &env, &[&["--project", "alpha"][..], &add].concat())?;
        let bind = format!(
            "; if it is yours, take it over, once: `fwd --as {name} --project 'alpha' principal bind {name}`{ends}"
        );
        assert!(refused.status != Some(0) && refused.err.ends_with(&bind), "{refused:?}");
        let bound = s.typed(&s.beta, &env, printed(&refused.err, "principal bind")?)?;
        assert_eq!(bound.status, Some(0), "{bound:?}");
        assert_eq!(s.principal(name)?["subject"], agent);
        assert_eq!(s.whoami(&s.beta, &env)?.0, Value::Null, "beta's {name} is nobody's still");
    }
    Ok(())
}

/// A thread whose own principal has retired, and that asks to be bound to another, is told how its own
/// comes back and which command of a person's binds it the other. Each command it is told, typed as it is
/// printed where the refused one was, does so: with FWD_AS naming another, and in the project the refused
/// one was sent to.
#[test]
fn a_thread_whose_principal_retired_is_told_who_binds_it_another() -> Result<()> {
    let s = Scratch::new()?;
    let (env, thread) = (shell(ROOT, ROOT), subject(ROOT, ROOT));
    s.json(&s.alpha, &env, &["principal", "add", "impl-gone", "--role", "implementer"])?;
    s.json(&s.alpha, &env, &["principal", "retire", "impl-gone"])?;
    s.unbound("lead-old", "lead")?;
    let by_name = s.refusal(&env, &["--as", "lead-old", "principal", "bind", "lead-old"])?;
    let told = format!("bring it back first with `fwd --as impl-gone principal add impl-gone --role implementer`, run as it; it still holds this thread, to which only a person binds @lead-old: `fwd admin bind lead-old --subject {thread}`");
    assert!(by_name.contains("`@impl-gone` is retired") && by_name.contains(&told), "{by_name}");

    let id = s.principal("lead-old")?["id"].as_str().unwrap_or_default().to_string();
    let by_id = s.refusal(&env, &["--as", "lead-old", "principal", "bind", &id])?;
    let told = format!("only a person binds @lead-old: `fwd admin bind {id} --subject {thread}`");
    assert!(by_id.contains(&told), "{by_id}");

    let by_variable = [&env[..], &[("FWD_AS", "lead-old")]].concat();
    let sent = ["--project", "alpha", "principal", "bind", "lead-old"];
    let refused = s.ended(&s.beta, "json", &by_variable, &sent)?.err;
    let back = s.typed(&s.beta, &by_variable, printed(&refused, "principal add")?)?;
    assert_eq!(back.status, Some(0), "{back:?}");
    assert_eq!(s.whoami(&s.alpha, &env)?.0, "impl-gone");

    s.json(&s.alpha, &env, &["principal", "retire", "impl-gone"])?;
    let bound = s.typed(&s.beta, &[], printed(&refused, "admin bind")?)?;
    assert_eq!(bound.status, Some(0), "{bound:?}");
    assert_eq!(s.whoami(&s.alpha, &env)?, (json!("lead-old"), json!(thread)));
    Ok(())
}

/// A thread whose own principal has retired is told of no person's bind where `fwd admin bind` would
/// refuse the principal it asks for, and of none where it asks for no other or only writes.
#[test]
fn a_thread_whose_principal_retired_is_told_of_no_bind_a_person_could_not_make() -> Result<()> {
    let s = Scratch::new()?;
    let gone = shell(ROOT, SPAWNED);
    s.json(&s.alpha, &gone, &["principal", "add", "impl-gone", "--role", "implementer"])?;
    s.json(&s.alpha, &gone, &["principal", "retire", "impl-gone"])?;
    for (name, role) in [("impl-old", "implementer"), ("lead-old", "lead"), ("lead-retired", "lead")] {
        s.unbound(name, role)?;
    }
    s.json(&s.alpha, &[], &["principal", "retire", "lead-retired"])?;
    let bind = |name: &str| s.refusal(&gone, &["--as", name, "principal", "bind", name]);
    assert!(bind("lead-old")?.contains("`fwd admin bind lead-old --subject"), "the session has no lead yet");
    s.json(&s.alpha, &shell(ROOT, ROOT), &["principal", "add", "lead-zed", "--role", "lead"])?;
    for name in ["impl-old", "lead-old", "lead-retired", "lead-zed", "tester"] {
        let refused = bind(name)?;
        let none = format!("; it still holds this thread, and no command binds @{name} to it: the person's `fwd admin bind` takes only a lead at work that no agent is bound to, in a session with no other lead");
        assert!(refused.contains("`@impl-gone` is retired") && refused.contains(&none), "{refused}");
        let person = s.refusal(&[], &["admin", "bind", name, "--subject", &subject(ROOT, SPAWNED)])?;
        assert!(!person.is_empty(), "{name}");
    }
    let id = s.principal("impl-old")?["id"].as_str().unwrap_or_default().to_string();
    let by_id = bind(&id)?;
    assert!(by_id.contains("no command binds @impl-old to it"), "{by_id}");
    let write = s.refusal(&gone, &["--as", "impl-gone", "task", "create", "x"])?;
    for refused in [bind("impl-gone")?, write] {
        assert!(refused.contains("`@impl-gone` is retired") && !refused.contains("still holds"), "{refused}");
    }
    Ok(())
}

/// A bind leaves a retired principal retired, so that the thread's bare writes are refused: the thread is
/// told so, with the command that brings it back, which names the project where the bind was
/// sent to another and, typed as it is printed, does.
#[test]
fn a_thread_that_binds_a_retired_principal_is_told_how_it_comes_back() -> Result<()> {
    let s = Scratch::new()?;
    let (env, thread) = (shell(ROOT, ROOT), subject(ROOT, ROOT));
    s.unbound("impl-old", "implementer")?;
    s.json(&s.alpha, &[], &["principal", "retire", "impl-old"])?;
    let bind = ["--project", "alpha", "--as", "impl-old", "principal", "bind", "impl-old"];
    let bound = s.ended(&s.beta, "json", &env, &bind)?;
    let told = format!("fwd: @impl-old is bound to this thread ({thread}) and is retired still: `fwd --project 'alpha' principal add impl-old`, given neither `--as` nor FWD_AS, brings it back, and until then the thread's commands that give neither are refused their writes\n");
    assert_eq!((bound.status, bound.err.as_str()), (Some(0), told.as_str()));
    assert_eq!(s.whoami(&s.alpha, &env)?, (json!("impl-old"), json!(thread)));
    assert!(s.refusal(&env, &["task", "create", "A task"])?.contains("`@impl-old` is retired"));

    let back = s.typed(&s.beta, &env, printed(&told, "principal add")?)?;
    assert_eq!(back.status, Some(0), "{back:?}");
    assert_eq!(s.whoami(&s.alpha, &env)?, (json!("impl-old"), json!(thread)));
    Ok(())
}

/// A retired lead binds to a thread whose session has a lead, which counts only once it comes back: the
/// thread is told under what condition the command it is given brings it back. Typed as it is printed, that
/// command is refused while the session has its lead, and brings the other back once that one has retired.
#[test]
fn a_thread_that_binds_a_retired_lead_is_told_what_keeps_it_from_coming_back() -> Result<()> {
    let s = Scratch::new()?;
    let (env, thread) = (shell(ROOT, SPAWNED), subject(ROOT, SPAWNED));
    s.json(&s.alpha, &shell(ROOT, ROOT), &["principal", "add", "lead-zed", "--role", "lead"])?;
    s.unbound("lead-old", "lead")?;
    s.json(&s.alpha, &[], &["principal", "retire", "lead-old"])?;
    let bound = s.ended(&s.alpha, "json", &env, &["--as", "lead-old", "principal", "bind", "lead-old"])?;
    let told = format!("fwd: @lead-old is bound to this thread ({thread}) and is retired still: `fwd principal add lead-old`, given neither `--as` nor FWD_AS, brings it back unless another holds its role (the lead of this thread's session, or the triage agent of what it serves), and until then the thread's commands that give neither are refused their writes\n");
    assert_eq!((bound.status, bound.err.as_str()), (Some(0), told.as_str()));

    let come_back = printed(&told, "principal add")?;
    let refused = s.typed(&s.alpha, &env, come_back)?;
    assert_ne!(refused.status, Some(0), "{refused:?}");
    let has_one = format!("the session codex:{ROOT} has a lead already, @lead-zed, and a session has one lead");
    assert!(refused.err.contains(&has_one), "{refused:?}");
    assert_eq!(s.principal("lead-old")?["active"], false);

    s.json(&s.alpha, &[], &["principal", "retire", "lead-zed"])?;
    let back = s.typed(&s.alpha, &env, come_back)?;
    assert_eq!(back.status, Some(0), "{back:?}");
    assert_eq!(s.whoami(&s.alpha, &env)?, (json!("lead-old"), json!(thread)));
    Ok(())
}
