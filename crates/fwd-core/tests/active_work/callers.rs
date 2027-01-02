//! For whom what is active is read: an agent of either harness, a session, a principal, and a
//! caller no principal is known of.

use super::*;

/// A subagent of a Claude Code session stands on the whole session: what its own principal holds is the
/// caller's, and what the session's own thread holds, in either project, is given by that agent's name. So
/// does a subagent no principal is bound to yet, which holds nothing itself, and a command that names the
/// subagent's principal and carries no subject. To the session's own thread its principals of both projects
/// are the caller, and the subagent another agent. What an agent of another session holds is active for
/// none of them. It is the same whichever project it is read through.
#[tokio::test]
async fn a_subagent_stands_on_its_whole_claude_code_session() -> Result<()> {
    let t = two().await?;
    let their_lead = agent(&t.beta, "lead-sam", LEAD).await?;
    let lead = agent(&t.alpha, "lead-sam", LEAD).await?;
    let subagent = agent(&t.alpha, "impl-sam", SUBAGENT).await?;
    let others = agent(&t.alpha, "lead-tide", "claude-code:s2/main").await?;
    let retry = started(&t.alpha, lead, "Retry on disconnect").await?;
    let place = intention(&t.alpha, lead, "Readers keep their place").await?;
    let log = started(&t.beta, their_lead, "Log each retry").await?;
    let cap = started(&t.alpha, subagent, "Cap the backoff").await?;
    started(&t.alpha, others, "Draw the panel").await?;

    let of_the_lead = [
        held_by("lead-sam", retry, ActiveKind::Task),
        held_by("lead-sam", place, ActiveKind::Intention),
        held_by("lead-sam", log, ActiveKind::Task),
    ];
    for graph in [&t.alpha, &t.beta] {
        let to_the_subagent = [&[callers(cap, ActiveKind::Task)][..], &of_the_lead[..]].concat();
        assert_eq!(records(graph, ActiveFor::Agent(SUBAGENT)).await?, to_the_subagent);
        assert_eq!(records(graph, ActiveFor::Principal(subagent)).await?, to_the_subagent, "by its principal");
        let to_one_unnamed = [&of_the_lead[..], &[held_by("impl-sam", cap, ActiveKind::Task)]].concat();
        assert_eq!(records(graph, ActiveFor::Agent("claude-code:s1/a2")).await?, to_one_unnamed);
        let to_the_lead = [
            callers(retry, ActiveKind::Task),
            callers(place, ActiveKind::Intention),
            callers(log, ActiveKind::Task),
            held_by("impl-sam", cap, ActiveKind::Task),
        ];
        assert_eq!(records(graph, ActiveFor::Agent(LEAD)).await?, to_the_lead);
    }
    Ok(())
}

/// A Codex thread stands on the whole tree of threads it is of, the intention of the thread at its root
/// among what is active. A Claude Code session with the same id gives it nothing, and gets nothing of it,
/// by its agent's subject or by the session.
#[tokio::test]
async fn a_thread_stands_on_its_whole_codex_session() -> Result<()> {
    let t = two().await?;
    let root = agent(&t.alpha, "root-ada", "codex:s1/s1").await?;
    let thread = agent(&t.alpha, "impl-ada", "codex:s1/t2").await?;
    let lead = agent(&t.alpha, "lead-sam", LEAD).await?;
    let place = intention(&t.alpha, root, "Readers keep their place").await?;
    let retry = started(&t.alpha, root, "Retry on disconnect").await?;
    let cap = started(&t.alpha, thread, "Cap the backoff").await?;
    let panel = started(&t.alpha, lead, "Draw the panel").await?;

    assert_eq!(
        records(&t.alpha, ActiveFor::Agent("codex:s1/t2")).await?,
        [
            callers(cap, ActiveKind::Task),
            held_by("root-ada", retry, ActiveKind::Task),
            held_by("root-ada", place, ActiveKind::Intention),
        ]
    );
    assert_eq!(records(&t.alpha, ActiveFor::Agent(LEAD)).await?, [callers(panel, ActiveKind::Task)]);
    let by_the_session = records(&t.alpha, ActiveFor::Session(&session("s1"))).await?;
    assert_eq!(by_the_session, [held_by("lead-sam", panel, ActiveKind::Task)]);
    Ok(())
}

/// Of a caller no principal is known of there is nothing to say, and that is no error: the subject of an
/// agent of no session that has one, such a session, and an id that is no principal's.
#[tokio::test]
async fn a_caller_no_principal_is_known_of_gets_none() -> Result<()> {
    let t = two().await?;
    let lead = agent(&t.alpha, "lead-sam", LEAD).await?;
    let task = started(&t.alpha, lead, "Retry on disconnect").await?;
    let no_ones = session("s2");
    for unknown in [
        ActiveFor::Agent("claude-code:s2/main"),
        ActiveFor::Agent("codex:s1/s1"),
        ActiveFor::Session(&no_ones),
        ActiveFor::Principal(task),
    ] {
        assert_eq!(active::read(&t.alpha, unknown).await?, None, "{unknown:?}");
    }
    Ok(())
}

/// A session alone, where which of its agents asks is not known, gives what each of them
/// holds by that agent's name, and nothing as the caller's. The person's own task in progress is not among
/// it: the person is no agent of the session.
#[tokio::test]
async fn a_session_alone_gives_what_each_agent_holds_by_its_name() -> Result<()> {
    let t = two().await?;
    let lead = agent(&t.alpha, "lead-sam", LEAD).await?;
    let subagent = agent(&t.alpha, "impl-sam", SUBAGENT).await?;
    let retry = started(&t.alpha, lead, "Retry on disconnect").await?;
    let cap = started(&t.alpha, subagent, "Cap the backoff").await?;
    started(&t.alpha, t.ines, "Name the page").await?;
    assert_eq!(
        records(&t.alpha, ActiveFor::Session(&session("s1"))).await?,
        [held_by("lead-sam", retry, ActiveKind::Task), held_by("impl-sam", cap, ActiveKind::Task)]
    );
    Ok(())
}

/// A person gets what is active for the person's own principal: the task in progress, the question an agent
/// asks them and the intention assigned to them, and nothing of any agent's. Nothing is given as waited
/// for, though their task depends on another person's open task and cites a proposed decision: for an
/// agent's task both would be.
#[tokio::test]
async fn a_person_gets_their_own_active_work_and_nothing_waited_for() -> Result<()> {
    let t = two().await?;
    let noor = ops::ensure_principal(&t.alpha, "noor", "Noor", PrincipalKind::Human, None).await?;
    let lead = agent(&t.alpha, "lead-sam", LEAD).await?;
    let retry = started(&t.alpha, lead, "Retry on disconnect").await?;
    let page = started(&t.alpha, t.ines, "Name the page").await?;
    let copy = assigned(&t.alpha, noor, "Write the copy").await?;
    let short = proposed(&t.alpha, lead, "Names are short").await?;
    for task in [page, retry] {
        depends(&t.alpha, t.ines, task, copy).await?;
        ops::cite(&t.alpha, t.ines, task, short, None).await?;
    }
    let which = asked(&t.alpha, lead, t.ines, "Which name is right?").await?;
    let place = intention(&t.alpha, t.ines, "Readers keep their place").await?;

    let hers =
        [callers(page, ActiveKind::Task), callers(which, ActiveKind::Question), callers(place, ActiveKind::Intention)];
    assert_eq!(records(&t.alpha, ActiveFor::Principal(t.ines)).await?, hers);
    assert_eq!(records(&t.beta, ActiveFor::Principal(t.ines)).await?, hers, "read through another project");
    let to_the_agent = records(&t.alpha, ActiveFor::Agent(LEAD)).await?;
    let waited = [waited_for(copy, ActiveKind::Task), waited_for(short, ActiveKind::Decision)];
    assert!(to_the_agent.ends_with(&waited), "{to_the_agent:?}");
    Ok(())
}

/// An agent that no session is known of, as one from before the plugin, stands on its own principal, its own
/// intention among what is active, and waits on people as any agent does.
#[tokio::test]
async fn an_agent_of_no_session_stands_on_its_own_principal() -> Result<()> {
    let t = two().await?;
    let role = Some(AgentRole::Implementer);
    let alone = ops::ensure_principal(&t.alpha, "impl-reed", "Reed", PrincipalKind::Agent, role).await?;
    let retry = started(&t.alpha, alone, "Retry on disconnect").await?;
    let place = intention(&t.alpha, alone, "Readers keep their place").await?;
    let copy = assigned(&t.alpha, t.ines, "Write the copy").await?;
    depends(&t.alpha, alone, retry, copy).await?;
    assert_eq!(
        records(&t.alpha, ActiveFor::Principal(alone)).await?,
        [callers(retry, ActiveKind::Task), callers(place, ActiveKind::Intention), waited_for(copy, ActiveKind::Task)]
    );
    Ok(())
}

/// What a subagent whose job has ended left in progress is not active: its principal has retired and acts for
/// no agent. A session whose principals have all retired is known still, and holds nothing, however it is
/// named.
#[tokio::test]
async fn what_a_retired_principal_left_in_progress_is_not_active() -> Result<()> {
    let t = two().await?;
    let lead = agent(&t.alpha, "lead-sam", LEAD).await?;
    let subagent = agent(&t.alpha, "impl-sam", SUBAGENT).await?;
    let retry = started(&t.alpha, lead, "Retry on disconnect").await?;
    let cap = started(&t.alpha, subagent, "Cap the backoff").await?;
    let to_the_lead = || records(&t.alpha, ActiveFor::Agent(LEAD));
    let own = callers(retry, ActiveKind::Task);
    assert_eq!(to_the_lead().await?, [own.clone(), held_by("impl-sam", cap, ActiveKind::Task)]);
    ops::retire_principal(&t.alpha, "impl-sam").await?;
    assert_eq!(t.alpha.get::<TaskView>(cap).await?.status()?, TaskStatus::InProgress, "the task stands as it was left");
    assert_eq!(to_the_lead().await?, [own]);

    ops::retire_principal(&t.alpha, "lead-sam").await?;
    let session = session("s1");
    for whose in [ActiveFor::Agent(LEAD), ActiveFor::Session(&session), ActiveFor::Principal(subagent)] {
        assert_eq!(records(&t.alpha, whose).await?, [], "{whose:?}");
    }
    Ok(())
}
