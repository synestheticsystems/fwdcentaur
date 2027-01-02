//! `fwd context --session`, which reads for the own thread of the session it names, of any issuer,
//! whoever runs it.

use super::*;
use fwd_core::memories::{self, Actor, NewMemory, ATTACHED_TO_SESSION_THRESHOLD};
use fwd_core::working_set::Holder;
use fwd_core::{intentions, ops, rules::short_id};

/// Makes the agent `name` of alpha with `role`, bound to `subject`, whatever its issuer.
async fn bound(client: &Client, name: &str, role: AgentRole, subject: &str) -> Result<EntityId> {
    client.while_writing(ops::add_principal(&client.graph, name, Some(role), None, None, None, Some(subject))).await
}

/// Writes down `titles` as memories of the principal `me`.
async fn learned(client: &Client, me: EntityId, titles: &[String]) -> Result<()> {
    let actor = Actor::read(&client.graph, me, Holder::Principal(me)).await?;
    for title in titles {
        memories::create(&client.graph, &actor, NewMemory { title, why: "it was learned twice", description: "" })
            .await?;
    }
    Ok(())
}

/// What `fwd context --session <name>`, run in alpha by no agent, prints as text, given `flags` besides.
fn of_session(s: &Scratch, name: &str, flags: &[&str]) -> Result<String> {
    s.text(&s.alpha, None, &[&["context", "--session", name, "--format", "text"][..], flags].concat())
}

/// What `fwd context --session <name>`, run in alpha, is refused with.
fn refused(s: &Scratch, name: &str) -> Result<String> {
    let out = s.command(&s.alpha, None, &["context", "--session", name]).output()?;
    assert!(!out.status.success() && out.stdout.is_empty(), "{}", String::from_utf8_lossy(&out.stdout));
    Ok(String::from_utf8(out.stderr)?)
}

/// A skill names the session on the command, since nothing stamps a command it runs as it loads:
/// `--session` reads what the session's own thread holds, whoever runs it, a subagent's stamp
/// included, and writes nothing, and only `fwd context` takes it. A session no principal was ever
/// bound to gets one line, which names it as the command did and says how a principal comes to be bound to
/// it in the words of the person's view of it, exit 0, and in JSON a state that says so in the same.
#[test]
fn a_session_named_on_the_command_reads_as_its_own_thread_whoever_runs_it_and_writes_nothing() -> Result<()> {
    let s = Scratch::new()?;
    one_of_each(&s)?;
    s.json(&s.alpha, Some("a1"), &["principal", "add", "impl-other", "--role", "implementer"])?;
    let stamped = s.json(&s.alpha, Some("main"), &["context"])?;
    let before =
        (s.json(&s.alpha, None, &["principal", "list", "--all"])?, s.json(&s.alpha, Some("main"), &["inbox"])?);
    assert_eq!(s.json(&s.alpha, None, &["context", "--session", SESSION])?, stamped);
    assert_eq!(s.json(&s.alpha, Some("a1"), &["context", "--session", SESSION])?, stamped, "it wins over a stamp");
    let after = (s.json(&s.alpha, None, &["principal", "list", "--all"])?, s.json(&s.alpha, Some("main"), &["inbox"])?);
    assert_eq!(after, before, "nothing was written: no principal stamped, no notification read");

    for refused in [&["task", "create", "Leak", "--session", SESSION][..], &["inbox", "--session", SESSION]] {
        let out = s.command(&s.alpha, None, refused).output()?;
        let said = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success() && said.contains("unexpected argument '--session'"), "{refused:?}: {said}");
    }

    let outside = s.dir.path();
    let nobody = "0b5e55ed-1d1e-4c0a-9d2e-5ca1ab1e0002";
    let comes_to_be = "Its agent names itself with `fwd principal add <name> --role <role>`, or a principal that exists already is bound to it (`fwd principal bind`).";
    for name in [nobody.to_string(), format!("zed9:{nobody}")] {
        let line = s.text(outside, None, &["context", "--session", &name, "--format", "text"])?;
        assert_eq!(
            line,
            format!("fwd: nothing to show: no principal is bound to the own thread of the session {name} in any project. {comes_to_be}\n")
        );
        let state = s.json(outside, None, &["context", "--session", &name])?;
        assert_eq!((&state["state"], &state["fix"]), (&json!("unbound"), &json!(comes_to_be)));
        let view = s.json(outside, None, &["session", "view", &name])?;
        assert!(view["lines"][0].as_str().is_some_and(|line| line.ends_with(comes_to_be)), "{view}");
    }
    Ok(())
}

/// A skill runs the command for the session it loads in, so a lead is told on standard error what a lead is to
/// do, as its own command tells it, where a call of the MCP endpoint that names the session is not (mcp.rs).
#[test]
fn a_lead_is_told_to_make_a_triage_agent_by_the_command_that_names_its_session() -> Result<()> {
    let s = Scratch::new()?;
    s.json(&s.alpha, Some("main"), &["principal", "add", "lead-ann", "--role", "lead"])?;
    let said = |agent, args: &[&str]| anyhow::Ok(String::from_utf8(s.command(&s.alpha, agent, args).output()?.stderr)?);
    let own = said(Some("main"), &["context"])?;
    assert!(own.contains("no triage agent answers"), "{own}");
    assert_eq!(said(None, &["context", "--session", SESSION])?, own);
    Ok(())
}

/// A Claude Code session named by its key or by its full id is given, to the byte, what its own
/// thread's command prints, in text and in JSON.
#[test]
fn a_claude_code_session_named_is_given_what_its_own_threads_command_prints() -> Result<()> {
    let s = Scratch::new()?;
    one_of_each(&s)?;
    for format in ["text", "json"] {
        let own = s.text(&s.alpha, Some("main"), &["context", "--format", format])?;
        assert!(own.contains("Retry on disconnect"), "{own}");
        for name in [SESSION.to_string(), format!("claude-code:{SESSION}")] {
            let named = s.text(&s.alpha, None, &["context", "--session", &name, "--format", format])?;
            assert_eq!(named, own, "{name}");
        }
    }
    Ok(())
}

/// The own thread of a session of an issuer no source holds is read by the session's key and by its
/// full id, whichever of its two spellings its principal's subject has: its intention, its question,
/// its task, its memories, how many its subagent has, and, since the session has many, the sentence
/// that asks it to go through them, as the principal's own command gives them.
#[tokio::test(flavor = "multi_thread")]
async fn the_own_thread_of_a_session_of_any_issuer_is_read_by_either_name_and_either_spelling() -> Result<()> {
    let s = Scratch::new()?;
    let client = s.client(&s.alpha).await?;
    for (key, spelled) in [("t1", "main"), ("t2", "t2")] {
        let lead_name = format!("lead-{key}");
        let lead = bound(&client, &lead_name, AgentRole::Lead, &format!("zed9:{key}/{spelled}")).await?;
        let sub = bound(&client, &format!("impl-{key}"), AgentRole::Implementer, &format!("zed9:{key}/a1")).await?;
        client
            .while_writing(async {
                let graph = &client.graph;
                let title = format!("Streams of {key} resume");
                let it = intentions::create(graph, lead, &title, "where they left off".into(), None).await?;
                intentions::assign(graph, lead, &it, lead).await?;
                let lessons: Vec<String> =
                    (0..ATTACHED_TO_SESSION_THRESHOLD).map(|n| format!("Lesson {n} of {key}")).collect();
                learned(&client, lead, &lessons).await?;
                learned(&client, sub, &[format!("What the subagent of {key} learned")]).await
            })
            .await?;
        let task = s.made(&s.alpha, None, &["--as", &lead_name, "task", "create", &format!("Resume {key}")])?;
        s.json(&s.alpha, None, &["--as", &lead_name, "task", "start", &task])?;
        s.made(&s.alpha, None, &["--as", &lead_name, "ask", "--to", "tester", &format!("Is {key} capped?")])?;

        // What routing brings and who takes a ready task change as the test runs, so neither is read.
        let include = ["--include", "questions,assigned,memories"];
        for format in ["text", "json"] {
            let run = |of: &[&str]| s.text(&s.alpha, None, &[of, &["--format", format], &include].concat());
            let own = run(&["--as", &lead_name, "context"])?;
            for held in [
                format!("Streams of {key} resume"),
                format!("Resume {key} [in_progress]"),
                format!("Is {key} capped?"),
                format!("Lesson 0 of {key}"),
                format!("This session has {} memories attached", ATTACHED_TO_SESSION_THRESHOLD + 1),
            ] {
                assert!(own.contains(&held), "{held}: {own}");
            }
            for name in [key.to_string(), format!("zed9:{key}")] {
                assert_eq!(run(&["context", "--session", &name])?, own, "{name}");
            }
        }
        let text = of_session(&s, key, &include)?;
        assert!(text.contains("Attached to this session's subagents: 1 "), "{text}");
    }
    Ok(())
}

/// A session whose subagent has a principal, and whose own thread has none, or one that retired, has
/// nothing to show. The line names the session as the command did and tells the two apart: an own
/// thread never bound is told how it comes to be, and one whose principal retired how its agent comes
/// back, in text and as the JSON's `fix`. What the second says is so: the agent runs it, with no role
/// given, and is read for again, where naming itself anew is refused it.
#[test]
fn an_own_thread_with_nobody_at_work_has_nothing_to_show_and_a_retired_one_is_told_how_it_comes_back() -> Result<()> {
    let s = Scratch::new()?;
    s.json(&s.alpha, Some("a1"), &["principal", "add", "impl-a1", "--role", "implementer"])?;
    let in_full = format!("claude-code:{SESSION}");
    let says = |but: &str, fix: &str| -> Result<()> {
        for name in [SESSION, &in_full] {
            assert_eq!(
                of_session(&s, name, &[])?,
                format!("fwd: nothing to show: no principal is bound to the own thread of the session {name} in any project{but}. {fix}\n")
            );
            let state = s.json(&s.alpha, None, &["context", "--session", name])?;
            assert_eq!((&state["state"], &state["fix"]), (&json!("unbound"), &json!(fix)));
        }
        Ok(())
    };
    says("", "Its agent names itself with `fwd principal add <name> --role <role>`, or a principal that exists already is bound to it (`fwd principal bind`).")?;
    s.json(&s.alpha, Some("main"), &["principal", "add", "lead-sam", "--role", "lead"])?;
    assert!(of_session(&s, SESSION, &[])?.contains("lead-sam"));
    s.json(&s.alpha, Some("main"), &["principal", "retire", "lead-sam"])?;
    says(
        ", except retired ones",
        "Its agent comes back with `fwd principal add <its own name>`, run in the project it retired in.",
    )?;
    let anew = s.command(&s.alpha, Some("main"), &["principal", "add", "lead-anew", "--role", "lead"]).output()?;
    let refused = String::from_utf8(anew.stderr)?;
    assert!(!anew.status.success() && refused.contains("which is @lead-sam already"), "{refused}");
    s.json(&s.alpha, Some("main"), &["principal", "add", "lead-sam"])?;
    assert!(of_session(&s, SESSION, &[])?.contains("lead-sam"));
    Ok(())
}

/// A key two sessions have names neither: the command says both full ids and reads nothing. By its
/// full id each is read, and nothing of the other's with it; and a cut text names the session so too
/// in the command it gives for the standing directions whole and in the one for the records it left
/// out: run as printed, it prints both.
#[tokio::test(flavor = "multi_thread")]
async fn a_key_several_sessions_have_is_refused_and_each_is_read_by_its_full_id() -> Result<()> {
    let s = Scratch::new()?;
    s.json(&s.alpha, Some("main"), &["principal", "add", "lead-sam", "--role", "lead"])?;
    let same_key = format!("zed9:{SESSION}");
    bound(&s.client(&s.alpha).await?, "lead-kim", AgentRole::Lead, &format!("{same_key}/main")).await?;
    for (agent, by, title) in
        [(Some("main"), &[][..], "Draw the panel"), (None, &["--as", "lead-kim"], "Resume a stream")]
    {
        let task = s.made(&s.alpha, agent, &[by, &["task", "create", title]].concat())?;
        s.json(&s.alpha, agent, &[by, &["task", "start", &task]].concat())?;
    }
    let said = refused(&s, SESSION)?;
    let several = format!(
        "`{SESSION}` is the key of several sessions, claude-code:{SESSION}, {same_key}: name one by its full id"
    );
    assert!(said.contains(&several), "{said}");

    let holds = |read: &str, whose: [&str; 2], others: [&str; 2]| {
        assert!(whose.iter().all(|held| read.contains(held)), "{whose:?}: {read}");
        assert!(!others.iter().any(|held| read.contains(held)), "{others:?}: {read}");
    };
    let (sams, kims) = (["lead-sam", "Draw the panel"], ["lead-kim", "Resume a stream"]);
    holds(&of_session(&s, &format!("claude-code:{SESSION}"), &[])?, sams, kims);
    let cut = of_session(&s, &same_key, &["--max-chars", "10"])?;
    assert!(!cut.contains("Resume a stream"), "{cut}");
    let given = format!("fwd context --session {same_key} --format text");
    let short = format!("Keep these lists true as you work, not at the end: `{given}` says how.");
    assert!(cut.lines().any(|line| line == short), "{cut}");
    assert!(cut.lines().last().is_some_and(|last| last.contains(&format!("`{given}`"))), "{cut}");
    let rest = s.text(&s.alpha, None, &given.split(' ').skip(1).collect::<Vec<_>>())?;
    holds(&rest, kims, sams);
    assert!(rest.lines().any(|line| line == UPKEEP), "{rest}");
    Ok(())
}

/// An own thread that two principals at work are bound to, one by each of its spellings, is refused by
/// either name of its session, which the refusal gives as the command did. It names each principal by
/// its id: once one of them is retired by it, as the refusal says, the other is read for.
#[tokio::test(flavor = "multi_thread")]
async fn an_own_thread_bound_under_both_its_spellings_is_refused_until_one_retires() -> Result<()> {
    let s = Scratch::new()?;
    let client = s.client(&s.alpha).await?;
    let lead = short_id(&bound(&client, "lead-main", AgentRole::Lead, "zed9:t1/main").await?);
    let by_key = short_id(&bound(&client, "impl-key", AgentRole::Implementer, "zed9:t1/t1").await?);
    for name in ["t1", "zed9:t1"] {
        let said = refused(&s, name)?;
        let whole = format!("the own thread of the session {name} is bound under two spellings, zed9:t1/main to {lead} (@lead-main in alpha), and zed9:t1/t1 to {by_key} (@impl-key in alpha). Both name one agent, and this command reads the principals of one spelling: retire each principal of the spelling the agent does not run as, with `fwd principal retire <its id>` in its project");
        assert!(said.contains(&whole), "{said}");
    }
    s.json(&s.alpha, None, &["principal", "retire", &lead])?;
    for name in ["t1", "zed9:t1"] {
        let text = of_session(&s, name, &[])?;
        assert!(text.contains("impl-key") && !text.contains("lead-main"), "{text}");
    }
    Ok(())
}
