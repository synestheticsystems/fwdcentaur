//! A command given no name to act as, typed in the shell of a thread that is no principal at work: one
//! nobody was ever bound to, one whose own principal has retired, and one whose id is bound under another
//! session. It is the thread's, never the person's: what it may not do is refused, and each command a
//! refusal prints is typed here as it was printed and does what the sentence says.

use super::*;

/// What ends each refusal of such a command, for a person who typed it.
pub(super) const A_PERSON: &str = "; a person typing in this shell gives `--as <their name>`\n";
pub(super) const ROLES: &str = "lead|triage|implementer|reviewer";

/// Commands an agent that has not named itself is refused, and then those that run for it: every read of
/// [`READS`], other reads of its own and of the graph, and writes.
const REFUSED: &[&[&str]] = &[
    &["inbox"],
    &["inbox", "--unread"],
    &["inbox", "--for", "me"],
    &["inbox", "pop"],
    &["watch", "--count", "1", "--timeout", "1"],
    &["task", "list", "--mine"],
    &["task", "next"],
    &["memory", "list"],
    &["session", "stop-check"],
    &["session", "fading"],
    &["task", "create", "A task"],
    &["ask", "Which port?"],
    &["comment", "TASK", "Noted"],
    &["read", "NOTIFICATION"],
    &["dismiss", "NOTIFICATION"],
    &["scope", "create", "A scope"],
    &["memory", "create", "--why", "b", "--description", "c", "A title"],
    &["principal", "rename", "impl-other"],
    &["principal", "retire", "impl-old"],
    &["principal", "role", "impl-old", "reviewer"],
    &["principal", "succeed", "impl-old"],
    &["intention", "create", "Readers keep their place", "--words", "it jumps"],
];
const RUN: &[&[&str]] = &[
    &["whoami"],
    &["context"],
    &["graph"],
    &["inbox", "--for", "tester"],
    &["task", "list"],
    &["task", "list", "--ready"],
    &["task", "show", "TASK"],
    &["principal", "list", "--all"],
    &["memory", "list", "--all"],
    &["intention", "list", "--active"],
    &["decision", "list"],
    &["scope", "list"],
    &["capabilities"],
];

/// `printed`, a command line a thread is told, with `name` and `role` where it leaves them to the thread.
pub(super) fn filled(printed: &str, name: &str, role: &str) -> String {
    printed.replace("<name>", name).replace(ROLES, role)
}

impl Scratch {
    /// Types `printed`, which must succeed, in `dir` with `env`.
    pub(super) fn types(&self, dir: &Path, env: &[(&str, &str)], printed: &str) -> Result<()> {
        let ended = self.typed(dir, env, printed)?;
        assert_eq!(ended.status, Some(0), "{printed}: {ended:?}");
        Ok(())
    }
}

/// A thread nobody is bound to is refused each command an unnamed agent of a Claude Code session is, in
/// the same words but for how the agents of its own harness name themselves, and each that runs for that
/// agent runs for the thread with the same answer. None of them acts for the person: nothing is written, and
/// the person's notification stays unread.
#[test]
fn a_thread_nobody_is_bound_to_meets_what_an_unnamed_claude_code_agent_does() -> Result<()> {
    let s = Scratch::new()?;
    let (thread, stamp) = (shell(ROOT, ROOT), [("FWD_CLAUDE_SESSION", "c-1"), ("FWD_CLAUDE_AGENT", "main")]);
    s.unbound("impl-old", "implementer")?;
    let made = s.json(&s.alpha, &[], &["task", "create", "A task"])?;
    let task = made["record"]["id"].as_str().unwrap_or_default().to_string();
    s.json(&s.alpha, &[], &["--as", "impl-old", "ask", "Which port?", "--to", "tester"])?;
    let lists: [&[&str]; 7] = [
        &["inbox", "--unread"],
        &["task", "list"],
        &["message", "list"],
        &["principal", "list", "--all"],
        &["scope", "list"],
        &["memory", "list", "--all"],
        &["intention", "list"],
    ];
    let state = || -> Result<Vec<Value>> { lists.iter().map(|list| s.json(&s.alpha, &[], list)).collect() };
    let before = state()?;
    let notification = before[0][0]["id"].as_str().ok_or_else(|| anyhow!("no id in {}", before[0]))?.to_string();
    let both = |args: &[&str]| -> Result<(Ended, Ended)> {
        let args: Vec<&str> = args
            .iter()
            .map(|arg| match *arg {
                "TASK" => task.as_str(),
                "NOTIFICATION" => notification.as_str(),
                arg => arg,
            })
            .collect();
        Ok((s.ended(&s.alpha, "json", &thread, &args)?, s.ended(&s.alpha, "json", &stamp, &args)?))
    };
    let refused = |agent: &str, ends: &str| {
        Ended {
        status: Some(1),
        out: String::new(),
        err: format!("Error: this command runs as the agent {agent}, which has not named itself in this project, and an agent writes, and reads its own inbox and its own tasks, only as itself: name yourself and select your role, `fwd principal add <name> --role {ROLES}`, with a name no other principal of this project has{ends}"),
    }
    };
    let takes_over = " (`fwd principal list --all`); or take over, once, a principal of your own that no agent is bound to: `fwd --as <its name> principal bind <its name>`\n";
    for args in REFUSED {
        let (here, claudes) = both(args)?;
        assert_eq!(here, refused(&subject(ROOT, ROOT), A_PERSON), "{args:?}");
        assert_eq!(claudes, refused("claude-code:c-1/main", takes_over), "{args:?}");
    }
    for args in RUN {
        let (mut here, mut claudes) = both(args)?;
        assert_eq!(here.status, Some(0), "{args:?}: {here:?}");
        if args == &["whoami"] {
            let me: Value = serde_json::from_str(&here.out)?;
            assert_eq!((&me["principal"], &me["subject"]), (&Value::Null, &json!(subject(ROOT, ROOT))));
        }
        // What each is told of itself, and of how its own harness has it name itself (context.rs).
        for ended in [&mut here, &mut claudes].into_iter().filter(|_| matches!(args, ["whoami"] | ["context"])) {
            let mut said: Value = serde_json::from_str(&ended.out)?;
            for its_own in ["subject", "session", "codex_thread", "fix"] {
                said[its_own].take();
            }
            ended.out = said.to_string();
        }
        assert_eq!(here, claudes, "{args:?}");
    }
    assert_eq!(state()?, before);
    Ok(())
}

/// A thread nobody is bound to is told the one command that names it, which names the project the refused
/// one was sent to, and the way of a person who types there. Each does what the sentence says.
#[test]
fn a_thread_nobody_is_bound_to_is_told_the_command_that_names_it() -> Result<()> {
    let s = Scratch::new()?;
    let (env, thread) = (shell(ROOT, ROOT), subject(ROOT, ROOT));
    let told = |flag: &str| {
        format!("this command runs as the agent {thread}, which has not named itself in this project, and an agent writes, and reads its own inbox and its own tasks, only as itself: name yourself and select your role, `fwd {flag}principal add <name> --role {ROLES}`, with a name no other principal of this project has{A_PERSON}")
    };
    let here = s.refusal(&env, &["inbox"])?;
    assert!(here.ends_with(&told("")), "{here}");
    let write = ["--project", "alpha", "task", "create", "A task"];
    let sent = s.ended(&s.beta, "json", &env, &write)?;
    assert!(sent.status != Some(0) && sent.err.ends_with(&told("--project 'alpha' ")), "{sent:?}");

    assert_eq!(s.files_as(&env, &["--as", "tester"])?, s.principal("tester")?["id"]);
    s.types(&s.beta, &env, &filled(printed(&sent.err, "principal add")?, "impl-zed", "implementer"))?;
    assert_eq!(s.whoami(&s.alpha, &env)?, (json!("impl-zed"), json!(thread)));
    assert_eq!(s.json(&s.beta, &env, &write)?["record"]["created_by"], s.principal("impl-zed")?["id"]);

    let other = shell(OTHER, OTHER);
    let here = s.refusal(&other, &["inbox"])?;
    s.types(&s.alpha, &other, &filled(printed(&here, "principal add")?, "impl-two", "implementer"))?;
    assert_eq!(s.json(&s.alpha, &other, &["inbox"])?, json!([]));
    Ok(())
}

/// A thread nobody is bound to holds no intention, and its list of its own is empty, as an unnamed Claude
/// Code agent's is, though the person who types there holds one. An intention it would record is refused
/// with the command that names the thread, and none is written until the thread has named itself by it.
#[test]
fn a_thread_nobody_is_bound_to_holds_no_intention_and_records_none() -> Result<()> {
    let s = Scratch::new()?;
    let (env, stamp) = (shell(ROOT, ROOT), [("FWD_CLAUDE_SESSION", "c-1"), ("FWD_CLAUDE_AGENT", "main")]);
    let held = s.json(&s.alpha, &[], &["intention", "create", "Builds stay quick", "--words", "a minute"])?;
    let held = held["record"]["id"].as_str().ok_or_else(|| anyhow!("no id in {held}"))?.to_string();
    s.json(&s.alpha, &[], &["intention", "assign", &held])?;
    let active = ["intention", "list", "--active"];
    let of_the_person = s.json(&s.alpha, &env, &[&["--as", "tester"][..], &active].concat())?;
    assert_eq!(of_the_person[0]["id"], held, "{of_the_person}");
    for agent in [env, stamp] {
        assert_eq!(s.json(&s.alpha, &agent, &active)?, json!([]), "{agent:?}");
    }

    let create = ["intention", "create", "Readers keep their place", "--words", "it jumps"];
    let recorded = || s.json(&s.alpha, &[], &["intention", "list"]);
    let before = recorded()?;
    let refused = s.refusal(&env, &create)?;
    assert!(refused.contains("which has not named itself in this project"), "{refused}");
    assert_eq!(recorded()?, before);
    s.types(&s.alpha, &env, &filled(printed(&refused, "principal add")?, "impl-zed", "implementer"))?;
    s.json(&s.alpha, &env, &create)?;
    assert_eq!(recorded()?.as_array().map(Vec::len), Some(2));
    Ok(())
}

/// A thread whose own principal has retired acts as it still: its reads are about that principal, and its
/// writes are refused with the command that brings it back, which does.
#[test]
fn a_thread_whose_principal_retired_reads_as_it_and_is_told_how_it_comes_back() -> Result<()> {
    let s = Scratch::new()?;
    let env = shell(ROOT, ROOT);
    s.json(&s.alpha, &env, &["principal", "add", "impl-gone", "--role", "implementer"])?;
    s.json(&s.alpha, &[], &["ask", "Which port?", "--to", "impl-gone"])?;
    s.json(&s.alpha, &env, &["principal", "retire", "impl-gone"])?;
    assert_eq!(s.whoami(&s.alpha, &env)?, (json!("impl-gone"), json!(subject(ROOT, ROOT))));
    let unread = s.json(&s.alpha, &env, &["inbox", "--unread"])?;
    assert_eq!(unread.as_array().map(Vec::len), Some(1), "{unread}");

    let told = |flag: &str| {
        format!("`@impl-gone` is retired, and a retired principal writes nothing, since no picker offers it: to write again, bring it back first with `fwd {flag}principal add impl-gone --role implementer`, run as it{A_PERSON}")
    };
    for write in [&["task", "create", "A task"][..], &["inbox", "pop"], &["principal", "role", "impl-gone", "lead"]] {
        let refused = s.refusal(&env, write)?;
        assert!(refused.ends_with(&told("")), "{write:?}: {refused}");
    }
    let sent = s.ended(&s.beta, "json", &env, &["--project", "alpha", "task", "create", "A task"])?;
    assert!(sent.status != Some(0) && sent.err.ends_with(&told("--project 'alpha' ")), "{sent:?}");
    assert_eq!(s.files_as(&env, &["--as", "tester"])?, s.principal("tester")?["id"]);

    s.types(&s.beta, &env, printed(&sent.err, "principal add")?)?;
    assert_eq!(s.files_as(&env, &[])?, s.principal("impl-gone")?["id"]);
    s.json(&s.alpha, &env, &["principal", "retire", "impl-gone"])?;
    s.types(&s.alpha, &env, printed(&s.refusal(&env, &["inbox", "pop"])?, "principal add")?)?;
    assert_eq!(s.files_as(&env, &[])?, s.principal("impl-gone")?["id"]);
    Ok(())
}

/// A retired lead comes back unless its session has another: its thread's refused write says so, and the
/// command it gives is refused while the other holds lead, and brings it back once that one has retired.
#[test]
fn a_thread_whose_lead_retired_is_told_what_keeps_it_from_coming_back() -> Result<()> {
    let s = Scratch::new()?;
    let env = shell(ROOT, SPAWNED);
    s.json(&s.alpha, &env, &["principal", "add", "lead-gone", "--role", "lead"])?;
    s.json(&s.alpha, &env, &["principal", "retire", "lead-gone"])?;
    s.json(&s.alpha, &shell(ROOT, ROOT), &["principal", "add", "lead-zed", "--role", "lead"])?;
    let refused = s.refusal(&env, &["task", "create", "A task"])?;
    let told = format!("`fwd principal add lead-gone --role lead`, run as it; it comes back unless another holds its role (the lead of its session, or the triage agent of what it serves){A_PERSON}");
    assert!(refused.ends_with(&told), "{refused}");
    let come_back = printed(&refused, "principal add")?;
    let held = s.typed(&s.alpha, &env, come_back)?;
    assert!(held.status != Some(0) && held.err.contains("has a lead already, @lead-zed"), "{held:?}");
    s.json(&s.alpha, &[], &["principal", "retire", "lead-zed"])?;
    s.types(&s.alpha, &env, come_back)?;
    assert_eq!(s.files_as(&env, &[])?, s.principal("lead-gone")?["id"]);
    Ok(())
}

/// A thread whose id a principal at work is bound to under another session has none under its own: a read
/// of the graph runs for no one, and a write, a read of its own and a `principal add` are refused with
/// what is true. Once a person has retired that principal, by the command the refusal gives, the one it
/// gives the thread names the thread under its present session, and the other stays as it was.
#[test]
fn a_thread_bound_under_another_session_is_told_what_lets_it_name_itself() -> Result<()> {
    let s = Scratch::new()?;
    let (before, now) = (shell(ROOT, SPAWNED), shell(OTHER, SPAWNED));
    s.json(&s.alpha, &before, &["principal", "add", "impl-zed", "--role", "implementer"])?;
    let id = s.principal("impl-zed")?["id"].as_str().unwrap_or_default().to_string();
    assert_eq!(s.whoami(&s.alpha, &now)?, (Value::Null, json!(subject(OTHER, SPAWNED))));
    s.json(&s.alpha, &now, &["task", "list"])?;

    let told = |flag: &str| {
        format!(
            "this thread, {SPAWNED}, is bound to @impl-zed as {}, under another session than its present one ({OTHER}): fwd refuses rather than make the thread a second principal. No command moves a principal to another session; a person can retire @impl-zed in a terminal (`fwd {flag}principal retire {id}`), and the thread then names itself, `fwd {flag}principal add <name> --role {ROLES}`, with a name no other principal of this project has, its earlier work staying with @impl-zed{A_PERSON}",
            subject(ROOT, SPAWNED)
        )
    };
    let add = ["principal", "add", "impl-new", "--role", "implementer"];
    for args in [&["task", "create", "A task"][..], &["inbox"], &add, &["principal", "add", "impl-zed"]] {
        let refused = s.refusal(&now, args)?;
        assert!(refused.ends_with(&told("")), "{args:?}: {refused}");
    }
    let sent = s.ended(&s.beta, "json", &now, &["--project", "alpha", "task", "create", "A task"])?;
    assert!(sent.status != Some(0) && sent.err.ends_with(&told("--project 'alpha' ")), "{sent:?}");
    assert_eq!(s.principals("impl-new")?, Vec::<Value>::new());

    s.types(&s.beta, &[], printed(&sent.err, "principal retire")?)?;
    s.types(&s.beta, &now, &filled(printed(&sent.err, "principal add")?, "impl-new", "implementer"))?;
    assert_eq!(s.whoami(&s.alpha, &now)?, (json!("impl-new"), json!(subject(OTHER, SPAWNED))));
    assert_eq!(s.files_as(&now, &[])?, s.principal("impl-new")?["id"]);
    assert_eq!(s.principal("impl-zed")?["subject"], subject(ROOT, SPAWNED));
    Ok(())
}

/// A thread whose own principal has retired while another at work is bound to its id under another session
/// reads as its own, and is told that it brings its own back once a person has retired the other, and of a
/// lead what may keep it from coming back then.
#[test]
fn a_thread_whose_principal_retired_beside_one_of_another_session_is_told_both_steps() -> Result<()> {
    let s = Scratch::new()?;
    let unless = " unless another holds its role (the lead of its session, or the triage agent of what it serves)";
    for (thread, own, role, unless, there) in
        [(SPAWNED, "impl-zed", "implementer", "", "impl-there"), (ROOT, "lead-zed", "lead", unless, "impl-beside")]
    {
        let (env, elsewhere) = (shell(ROOT, thread), shell(OTHER, thread));
        s.json(&s.alpha, &env, &["principal", "add", own, "--role", role])?;
        s.json(&s.alpha, &env, &["principal", "retire", own])?;
        s.json(&s.alpha, &elsewhere, &["principal", "add", there, "--role", "implementer"])?;
        assert_eq!(s.whoami(&s.alpha, &env)?.0, own);
        let new = ["principal", "add", "impl-new", "--role", "implementer"];
        for args in [&["task", "create", "A task"][..], &new, &["principal", "add", own]] {
            let refused = s.refusal(&env, args)?;
            let back = format!("and the thread then brings its own, @{own}, back with `fwd principal add {own} --role {role}`{unless}, its earlier work staying with @{there}{A_PERSON}");
            let bound = format!("is bound to @{there} as");
            assert!(refused.contains(&bound) && refused.ends_with(&back), "{args:?}: {refused}");
        }
        let refused = s.refusal(&env, &["task", "create", "A task"])?;
        s.types(&s.alpha, &[], printed(&refused, "principal retire")?)?;
        s.types(&s.alpha, &env, printed(&refused, "principal add")?)?;
        assert_eq!(s.files_as(&env, &[])?, s.principal(own)?["id"]);
    }
    Ok(())
}

/// A thread that has a principal is refused another name, and told how it makes a principal for another
/// agent: by the same command given the name to act as, which makes one bound to nobody that serves what the
/// command asked for. One whose own has retired is told that, and how that one comes back, which it does.
#[test]
fn a_thread_that_has_a_principal_is_refused_a_second_name() -> Result<()> {
    let s = Scratch::new()?;
    let env = shell(ROOT, ROOT);
    s.json(&s.alpha, &env, &["principal", "add", "impl-zed", "--role", "implementer"])?;
    let scope = s.json(&s.alpha, &env, &["scope", "create", "A scope"])?;
    let scope = scope["record"]["id"].as_str().ok_or_else(|| anyhow!("no id in {scope}"))?;
    let helper = "a principal for another agent is made by this same command given its name to act as, `--as <name>` after `fwd`";
    let refused = |name: &str, more: &[&str], told: &str| -> Result<(String, Value)> {
        let add = [&["--project", "alpha", "principal", "add", name], more].concat();
        let ended = s.ended(&s.beta, "json", &env, &add)?;
        let told = format!("this command runs as the agent {}, which is @impl-zed already, and a subject binds one principal: {told}{A_PERSON}", subject(ROOT, ROOT));
        assert!(ended.status != Some(0) && ended.err.ends_with(&told), "{ended:?}");
        assert_eq!(s.principals(name)?, Vec::<Value>::new());
        let made = s.json(&s.beta, &env, &[&["--as", name][..], &add].concat())?["record"].take();
        assert_eq!((&made["handle"], &made["subject"]), (&json!(name), &Value::Null));
        Ok((ended.err, made))
    };
    refused("rev-a", &["--role", "reviewer"], helper)?;
    let (_, whole) = refused(
        "triage-all",
        &["--role", "triage", "--project-wide", "--display-name", "The project's triage"],
        helper,
    )?;
    assert_eq!(
        (&whole["serves"]["project_wide"], &whole["display_name"]),
        (&json!(true), &json!("The project's triage"))
    );
    let (_, of_one) = refused("triage-one", &["--role", "triage", "--scope", scope], helper)?;
    assert_eq!(of_one["serves"]["scopes"][0]["id"], scope, "{of_one}");

    let add = ["principal", "add", "rev-c"];
    let no_role = s.refusal(&env, &add)?;
    assert!(no_role.ends_with(&format!("{helper}, and a role, `--role {ROLES}`{A_PERSON}")), "{no_role}");
    s.json(&s.alpha, &env, &[&["--as", "rev-c"][..], &add, &["--role", "reviewer"]].concat())?;

    s.json(&s.alpha, &env, &["principal", "retire", "impl-zed"])?;
    let back =
        "@impl-zed is retired, and `fwd --project 'alpha' principal add impl-zed --role implementer` brings it back";
    let (said, _) = refused("rev-b", &["--role", "reviewer"], &format!("{back}; {helper}"))?;
    s.types(&s.beta, &env, printed(&said, "add impl-zed")?)?;
    assert_eq!(s.files_as(&env, &[])?, s.principal("impl-zed")?["id"]);
    Ok(())
}

/// A thread that has a principal at work, and would make another to carry on a third one's job, is told the
/// command by which its own does, whatever that one's name holds; and where no principal is its own to
/// succeed, why, as `fwd principal succeed` would say it, and no such command.
#[test]
fn a_thread_that_has_a_principal_is_told_how_it_carries_on_anothers_job() -> Result<()> {
    let s = Scratch::new()?;
    let (env, old) = (shell(ROOT, ROOT), "impl old's");
    s.json(&s.alpha, &env, &["principal", "add", "impl-zed", "--role", "implementer"])?;
    s.unbound(old, "implementer")?;
    let refused = |succeeds: &str| -> Result<String> {
        let add = ["--project", "alpha", "principal", "add", "impl-next", "--succeeds", succeeds];
        let ended = s.ended(&s.beta, "json", &env, &add)?;
        assert_ne!(ended.status, Some(0), "{ended:?}");
        Ok(ended.err)
    };
    let already = "is @impl-zed already, and a subject binds one principal: ";
    for (succeeds, why) in [
        ("nobody", "no principal of this project is named `nobody`, so there is none to succeed"),
        ("tester", "`@tester` is a person, and a person is never succeeded"),
    ] {
        let said = refused(succeeds)?;
        assert!(said.contains(&format!("{already}{why}")) && said.ends_with(A_PERSON), "{said}");
        assert!(printed(&said, "principal succeed").is_err(), "{said}");
    }
    let (said, id) = (refused(old)?, s.principal(old)?["id"].as_str().unwrap_or_default().to_string());
    let told =
        format!("{already}it carries on @{old}'s job with `fwd --project 'alpha' principal succeed {id}`{A_PERSON}");
    assert!(said.ends_with(&told), "{said}");
    s.types(&s.beta, &env, printed(&said, "principal succeed")?)?;
    assert_eq!(s.principal(old)?["active"], false);
    assert_eq!(s.principals("impl-next")?, Vec::<Value>::new());
    Ok(())
}

/// A thread whose own principal has retired, and that would be made another to carry on a third one's job, is
/// told how its own comes back, which it does, and of no other way: nothing is made and nobody succeeded.
#[test]
fn a_thread_whose_principal_retired_is_refused_one_that_succeeds_another() -> Result<()> {
    let s = Scratch::new()?;
    let env = shell(ROOT, ROOT);
    s.json(&s.alpha, &env, &["principal", "add", "impl-zed", "--role", "implementer"])?;
    s.json(&s.alpha, &env, &["principal", "retire", "impl-zed"])?;
    s.unbound("impl-old", "implementer")?;
    let refused = s.refusal(&env, &["principal", "add", "impl-next", "--succeeds", "impl-old"])?;
    let told = format!("Error: this command runs as the agent {}, which is @impl-zed already, and a subject binds one principal: @impl-zed is retired, and `fwd principal add impl-zed --role implementer` brings it back{A_PERSON}", subject(ROOT, ROOT));
    assert_eq!(refused, told);
    assert_eq!(s.principals("impl-next")?, Vec::<Value>::new());
    assert_eq!(s.principal("impl-old")?["active"], true);
    s.types(&s.alpha, &env, printed(&refused, "principal add")?)?;
    assert_eq!(s.files_as(&env, &[])?, s.principal("impl-zed")?["id"]);
    Ok(())
}

/// A person's name is taken, for a thread as for any agent, whether or not the thread has a principal, and
/// one whose own has retired is told how that one comes back; the person adds themself again there by their
/// name.
#[test]
fn a_thread_is_refused_a_persons_name() -> Result<()> {
    let s = Scratch::new()?;
    let (env, add) = (shell(ROOT, ROOT), ["principal", "add", "tester"]);
    let person = s.principal("tester")?;
    let refused = s.refusal(&env, &add)?;
    let told = format!("the name `tester` is taken: a person of this project has it, and a thread names itself, `fwd principal add <name> --role {ROLES}`, with a name no other principal of this project has{A_PERSON}");
    assert!(refused.ends_with(&told), "{refused}");
    s.types(&s.alpha, &env, &filled(printed(&refused, "principal add")?, "impl-zed", "implementer"))?;
    assert_eq!(s.whoami(&s.alpha, &env)?, (json!("impl-zed"), json!(subject(ROOT, ROOT))));
    let refused = s.refusal(&env, &add)?;
    let told = format!("the name `tester` is taken: a person of this project has it{A_PERSON}");
    assert!(refused.ends_with(&told), "{refused}");
    s.json(&s.alpha, &env, &["principal", "retire", "impl-zed"])?;
    let refused = s.refusal(&env, &add)?;
    let told = format!("the name `tester` is taken: a person of this project has it; @impl-zed, bound to this thread, is retired, and `fwd principal add impl-zed --role implementer` brings it back{A_PERSON}");
    assert!(refused.ends_with(&told), "{refused}");
    s.types(&s.alpha, &env, printed(&refused, "principal add")?)?;
    assert_eq!(s.files_as(&env, &[])?, s.principal("impl-zed")?["id"]);
    assert_eq!(s.principal("tester")?, person);
    let again = s.json(&s.alpha, &env, &[&["--as", "tester"][..], &add].concat())?;
    assert_eq!((&again["record"]["id"], &again["record"]["subject"]), (&person["id"], &Value::Null), "{again}");
    Ok(())
}
