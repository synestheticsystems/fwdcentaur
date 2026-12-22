//! The first contact: the first command that carries a conversation with its session's key, the
//! app's record listing it, records it, with every conversation that record lists and no command
//! has recorded, and moves the principals bound under their ids to the key, once, in every
//! project. The records and the moves are one transaction, made whole or not at all, and two first
//! commands at once leave duplicates that name one session. A principal that is not retired stays
//! under its conversation's id where another that is not retired holds its agent's place under the
//! key, or, holding lead, where the session has a lead already, and the command says so, naming
//! both.

use super::*;

/// Principals bound under a conversation's id, as every principal was before the app's id was read,
/// move to the key once, in every project, as the first command that carries the conversation with
/// the key records it; a second command reads the graph alone and writes nothing. A retired
/// principal moves too, and a Codex thread's subject is no Claude Code agent's.
#[tokio::test]
async fn principals_bound_under_a_conversations_id_move_to_the_key_once_in_every_project() -> Result<()> {
    let t = two().await?;
    let lead = name(&t.alpha, &under(C1, MAIN), "lead-sam", AgentRole::Lead).await?;
    let sub = name(&t.alpha, &under(C1, "a7b8a42"), "impl-ana", AgentRole::Implementer).await?;
    let gone = name(&t.alpha, &under(C1, "a0ld"), "impl-gone", AgentRole::Implementer).await?;
    ops::retire_principal(&t.alpha, "impl-gone").await?;
    let their_lead = name(&t.beta, &under(C1, MAIN), "lead-sam", AgentRole::Lead).await?;
    let codex = name(&t.alpha, &format!("codex:{C1}/{C1}"), "lead-codex", AgentRole::Lead).await?;

    assert_eq!(command(&t.alpha, C1, Some(X), lists(&[C1])).await?, (app_key(), Vec::new()));
    assert_eq!(bound_subject(&t.alpha, lead).await?, Some(under(X, MAIN)));
    assert_eq!(bound_subject(&t.alpha, sub).await?, Some(under(X, "a7b8a42")));
    assert_eq!(bound_subject(&t.beta, their_lead).await?, Some(under(X, MAIN)), "in the other project too");
    assert_eq!(bound_subject(&t.alpha, gone).await?, Some(under(X, "a0ld")), "a retired principal moves too");
    assert_eq!(bound_subject(&t.alpha, codex).await?, Some(format!("codex:{C1}/{C1}")));
    assert_eq!(records(&t).await?, 1);

    assert_eq!(recorded_key(&t.alpha, C1, Some(X)).await?, app_key());
    assert_eq!(recorded_key(&t.beta, C1, Some(X)).await?, app_key());
    assert_eq!(records(&t).await?, 1, "nothing was recorded again");
    Ok(())
}

/// A session that met this build only after a rewind: its agent was named in the earlier
/// conversation, which the app's record lists and no command carried with the key. The first
/// command records it with its own conversation and moves its principal; a listed conversation
/// recorded for another session is left alone.
#[tokio::test]
async fn a_principal_under_an_earlier_listed_conversation_moves_at_first_contact() -> Result<()> {
    let t = two().await?;
    let lead = name(&t.alpha, &under(C1, MAIN), "lead-sam", AgentRole::Lead).await?;
    assert_eq!(command(&t.alpha, C2, Some(X), lists(&[C2, C1])).await?, (app_key(), Vec::new()));
    assert_eq!(bound_subject(&t.alpha, lead).await?, Some(under(X, MAIN)));
    assert_eq!(session_key::named(&t.alpha, C1).await?, app_key(), "the earlier conversation is recorded too");
    command(&t.beta, NESTED, Some(Y), lists(&[NESTED])).await?;
    command(&t.alpha, C3, Some(X), lists(&[C3, NESTED])).await?;
    assert_eq!(recorded_key(&t.alpha, NESTED, None).await?, Key { id: Y.into(), origin: Origin::App });
    // So is one two other sessions claim, whose refusal is for a command that carries it.
    let claimed = "55555555-5555-4555-8555-555555555555";
    for (graph, session) in [(&t.alpha, Y), (&t.beta, "local_third")] {
        let trx = graph.begin();
        let record = SessionConversation {
            project: graph.project(),
            conversation: claimed.into(),
            session: session.into(),
            first_carried: Some(1),
            undone: None,
        };
        trx.create(&record).await?;
        trx.commit().await?;
    }
    let later = "66666666-6666-4666-8666-666666666666";
    assert_eq!(command(&t.alpha, later, Some(X), lists(&[later, claimed])).await?.0, app_key());
    Ok(())
}

/// Where a principal that is not retired holds the agent's place under the key, the one under the
/// conversation stays, and what stays is said: naming both, and that the agent acts as the one
/// under the key.
#[tokio::test]
async fn a_principal_beside_an_active_one_under_the_key_stays_and_is_said() -> Result<()> {
    let t = two().await?;
    let sam = name(&t.alpha, &under(X, MAIN), "lead-sam", AgentRole::Lead).await?;
    let other = name(&t.alpha, &under(C2, MAIN), "impl-other", AgentRole::Implementer).await?;
    let (_, left) = command(&t.alpha, C2, Some(X), lists(&[C2])).await?;
    let expected = LeftBehind {
        project: "alpha".into(),
        principal: "impl-other".into(),
        subject: under(C2, MAIN),
        kept_out_by: "lead-sam".into(),
        why: Why::AgentTaken,
    };
    assert_eq!(left, vec![expected.clone()]);
    assert_eq!(
        expected.to_string(),
        format!("in project alpha, @impl-other stays bound to {}, since @lead-sam is bound to the same agent under its session's key and is not retired: the agent acts as @lead-sam", under(C2, MAIN))
    );
    assert_eq!(bound_subject(&t.alpha, other).await?, Some(under(C2, MAIN)));
    assert_eq!(acting(&t.alpha, &under(X, MAIN)).await?, Some(sam));
    Ok(())
}

/// A session has one lead (D119): a lead bound under a conversation's id stays there when another
/// lead of the session is bound under the key, and what stays is said; a second lead named in a
/// later conversation is refused as before.
#[tokio::test]
async fn no_move_and_no_naming_gives_a_session_a_second_lead() -> Result<()> {
    let t = two().await?;
    name(&t.alpha, &under(X, MAIN), "lead-sam", AgentRole::Lead).await?;
    let other = name(&t.alpha, &under(C2, "a1"), "lead-other", AgentRole::Lead).await?;
    let (_, left) = command(&t.alpha, C2, Some(X), lists(&[C2])).await?;
    assert_eq!(left.len(), 1);
    let first = &left[0];
    assert_eq!(
        (first.principal.as_str(), first.kept_out_by.as_str(), first.why),
        ("lead-other", "lead-sam", Why::SecondLead)
    );
    assert_eq!(
        first.to_string(),
        format!("in project alpha, @lead-other stays bound to {}, since it holds lead and its session has a lead already, @lead-sam, and a session has one lead: its agent does not act as @lead-other under the session's key", under(C2, "a1"))
    );
    assert_eq!(bound_subject(&t.alpha, other).await?, Some(under(C2, "a1")));
    let refused = name(&t.alpha, &under(X, "a2"), "lead-two", AgentRole::Lead).await.expect_err("a second lead");
    assert!(format!("{refused:#}").contains("has a lead already, @lead-sam"), "{refused:#}");
    Ok(())
}

/// The moves of every project and the records of a first contact are one commit, so that a command
/// cut off at any moment leaves all of them made or none. Run a step at a time, the first contact
/// is never found with the other project's lead under the key and its own project's under the
/// conversation still, nor with a lead under the key while no record names the session, where the
/// back-out, which finds the sessions by their records, would leave it. At each pause the test
/// reads what the store holds in the order a move made project by project would write it, the other
/// project's lead, then its own project's, then the records, so that a commit that lands between
/// two readings shows in the later one alone, which neither assertion forbids. Another session is
/// recorded first: the store makes the table of the conversations' records with the first of them,
/// a reader of them waits until it is made, and the first contact this test has paused would be the
/// one making it.
#[tokio::test]
async fn a_first_contact_moves_every_projects_principals_and_records_the_session_in_one_commit() -> Result<()> {
    let folder = tempfile::tempdir()?;
    let t = two_in(&folder).await?;
    command(&t.alpha, C2, Some(Y), lists(&[C2])).await?;
    let lead = name(&t.alpha, &under(C1, MAIN), "lead-sam", AgentRole::Lead).await?;
    let their_lead = name(&t.beta, &under(C1, MAIN), "lead-sam", AgentRole::Lead).await?;
    let found = session_key::find(&t.alpha, C1, Some(X), |_| lists(&[C1])).await?;
    let mut first_contact = std::pin::pin!(found.recording.expect("to record").write(&t.alpha));
    let mut paused_before_the_commit = false;
    while step(&mut first_contact).await.transpose()?.is_none() {
        let theirs_moved = bound_to(&t.beta, &under(X, MAIN)).await? == vec![their_lead];
        let ours_moved = bound_to(&t.alpha, &under(X, MAIN)).await? == vec![lead];
        let recorded = records(&t).await? == 2;
        assert!(ours_moved || !theirs_moved, "beta's lead is under the key and alpha's is not");
        assert!(recorded || !(theirs_moved || ours_moved), "a lead is under the key and no record names the session");
        paused_before_the_commit |= !recorded;
        tokio::task::yield_now().await;
    }
    assert!(paused_before_the_commit, "the first contact never paused before its commit");
    assert_eq!(bound_to(&t.beta, &under(X, MAIN)).await?, vec![their_lead]);
    assert_eq!(bound_to(&t.alpha, &under(X, MAIN)).await?, vec![lead]);
    assert_eq!(records(&t).await?, 2);
    Ok(())
}

/// A first contact that fails moves no principal in any project and records nothing. A principal of
/// the project the command runs in is bound, under the conversation's id, to an agent whose id no
/// stamp carries, as a store can hold one, so the move of that project cannot be planned, which the
/// first contact finds once it has planned the other project's move: the other project's lead stays
/// under the conversation's id, as the command's own project's does, and no record names the
/// session.
#[tokio::test]
async fn a_first_contact_that_fails_moves_no_principal_and_records_nothing() -> Result<()> {
    let t = two().await?;
    let lead = name(&t.alpha, &under(C1, MAIN), "lead-sam", AgentRole::Lead).await?;
    let their_lead = name(&t.beta, &under(C1, MAIN), "lead-sam", AgentRole::Lead).await?;
    name(&t.alpha, &format!("claude-code:{C1}/not an id"), "impl-odd", AgentRole::Implementer).await?;
    let failed = command(&t.alpha, C1, Some(X), lists(&[C1])).await.expect_err("alpha's move cannot be planned");
    assert!(failed.to_string().contains("`not an id` is not a Claude Code agent id"), "{failed}");
    assert_eq!(bound_subject(&t.beta, their_lead).await?, Some(under(C1, MAIN)));
    assert_eq!(bound_subject(&t.alpha, lead).await?, Some(under(C1, MAIN)));
    assert_eq!(records(&t).await?, 0);
    Ok(())
}

/// A principal of another project bound under the session's key while no record names the session,
/// as a first contact that moved each project in a transaction of its own left one where its
/// command was cut off between two of them: the next command that carries the conversation moves
/// the rest and records the conversation, so that the session is found by its records from then
/// on.
#[tokio::test]
async fn a_first_contact_finishes_a_move_that_left_another_projects_principal_under_the_key() -> Result<()> {
    let t = two().await?;
    let lead = name(&t.alpha, &under(C1, MAIN), "lead-sam", AgentRole::Lead).await?;
    let their_lead = name(&t.beta, &under(C1, MAIN), "lead-sam", AgentRole::Lead).await?;
    // What such a first contact wrote before it was cut off: beta's move alone.
    bind(&t.beta, their_lead, &under(X, MAIN)).await?;
    assert_eq!(records(&t).await?, 0);
    assert_eq!(command(&t.alpha, C1, Some(X), lists(&[C1])).await?, (app_key(), Vec::new()));
    assert_eq!(bound_subject(&t.alpha, lead).await?, Some(under(X, MAIN)));
    assert_eq!(bound_subject(&t.beta, their_lead).await?, Some(under(X, MAIN)));
    assert_eq!(records(&t).await?, 1);
    Ok(())
}

/// Two first commands of a conversation at once both find it unrecorded, and both may record it
/// where neither sees the other's record before it commits: the duplicates name one session, and
/// every later reader finds it and the principal they moved.
#[tokio::test]
async fn two_first_commands_at_once_leave_harmless_duplicates() -> Result<()> {
    let t = two().await?;
    let lead = name(&t.alpha, &under(C1, MAIN), "lead-sam", AgentRole::Lead).await?;
    let first = session_key::find(&t.alpha, C1, Some(X), |_| lists(&[C1])).await?;
    let second = session_key::find(&t.beta, C1, Some(X), |_| lists(&[C1])).await?;
    let (a, b) = (first.recording.expect("to record"), second.recording.expect("to record"));
    let (left_a, left_b) = tokio::join!(a.write(&t.alpha), b.write(&t.beta));
    assert!(left_a?.is_empty() && left_b?.is_empty());
    // Where both committed before either saw the other, as two daemons' clients can: a duplicate.
    let trx = t.beta.begin();
    let duplicate = SessionConversation {
        project: t.beta.project(),
        conversation: C1.into(),
        session: X.into(),
        first_carried: Some(2),
        undone: None,
    };
    trx.create(&duplicate).await?;
    trx.commit().await?;
    assert!(records(&t).await? >= 2);
    assert_eq!(recorded_key(&t.alpha, C1, None).await?, app_key());
    assert_eq!(session_key::named(&t.beta, C1).await?, app_key());
    assert_eq!(acting(&t.alpha, &under(X, MAIN)).await?, Some(lead));
    Ok(())
}
