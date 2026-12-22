//! The back-out, `fwd admin undo-session-keys`: the principals bound under a session's key go back
//! under its latest conversation, in every project, as a build from before the key binds them, and
//! the session's records are undone; its next conversation keys the session again. The back-out
//! runs the move to the key the other way, by the same rules: a principal that is not retired
//! stays under the key where another that is not retired holds its agent's place under that
//! conversation, or, holding lead, where another leads there, and the back-out says so; a retired
//! one goes back where no principal holds its place, and of several the one its agent acts as. It
//! does this beside the commands of a running session, and after a run that was cut off too. A
//! conversation recorded from the app's list becomes the latest once a command carries it.

use super::*;
use fwd_core::dormancy;
use fwd_core::session_key::{LeftUnderKey, Undone};

/// Undoes each record of `conversation`, as the back-out undoes one.
async fn undo_records(graph: &ProjectGraph, conversation: &str) -> Result<()> {
    for record in graph.sessions_of_conversation(conversation).await? {
        let trx = graph.graph_of(&record)?.begin();
        trx.edit(&record)?.undone()?.set(&Some(fwd_core::now_ms()))?;
        trx.commit().await?;
    }
    Ok(())
}

/// The back-out: the principals of a keyed session, none of whose places another holds, go back
/// under its latest conversation, as a build from before the key computes its subject, in every
/// project, and none stays under the key; the records are undone, so that the conversation names no
/// session; and a build with the key finds the session anew.
#[tokio::test]
async fn the_back_out_puts_a_sessions_principals_under_its_latest_conversation() -> Result<()> {
    let t = two().await?;
    command(&t.alpha, C1, Some(X), lists(&[C1])).await?;
    let lead = name(&t.alpha, &under(X, MAIN), "lead-sam", AgentRole::Lead).await?;
    let their_sub = name(&t.beta, &under(X, "a1"), "impl-ana", AgentRole::Implementer).await?;
    later().await;
    command(&t.alpha, C2, Some(X), lists(&[C2, C1])).await?;
    let undone = session_key::undo(&t.alpha).await?;
    assert_eq!(undone.len(), 1);
    assert_eq!((undone[0].session.as_str(), undone[0].conversation.as_str()), (X, C2));
    assert_eq!((undone[0].moved.len(), undone[0].left.len()), (2, 0));
    assert_eq!(bound_subject(&t.alpha, lead).await?, Some(under(C2, MAIN)));
    assert_eq!(bound_subject(&t.beta, their_sub).await?, Some(under(C2, "a1")));
    let undone =
        |app: Option<&str>| Key { id: C2.into(), origin: Origin::Undone { app_session: app.map(str::to_string) } };
    assert_eq!(recorded_key(&t.alpha, C2, None).await?, undone(None));
    assert!(session_key::undo(&t.alpha).await?.is_empty(), "a second back-out finds nothing");
    // It holds for a build with the key too, whose hooks run at once: the conversation keeps its own
    // id, and the app's record is not read for it.
    assert_eq!(recorded_key(&t.alpha, C2, Some(X)).await?, undone(Some(X)));
    assert_eq!(acting(&t.alpha, &under(C2, MAIN)).await?, Some(lead));
    Ok(())
}

/// After a back-out, a session that a build with the key meets in its next conversation is keyed
/// again at that conversation's first command: the conversations the app's record lists with it are
/// recorded anew, and the principals the back-out put under the latest of them move to the key.
#[tokio::test]
async fn a_session_rewound_after_a_back_out_is_keyed_again_with_its_principals() -> Result<()> {
    let t = two().await?;
    command(&t.alpha, C1, Some(X), lists(&[C1])).await?;
    let lead = name(&t.alpha, &under(X, MAIN), "lead-sam", AgentRole::Lead).await?;
    session_key::undo(&t.alpha).await?;
    assert_eq!(bound_subject(&t.alpha, lead).await?, Some(under(C1, MAIN)));
    assert_eq!(command(&t.alpha, C2, Some(X), lists(&[C2, C1])).await?, (app_key(), Vec::new()));
    assert_eq!(bound_subject(&t.alpha, lead).await?, Some(under(X, MAIN)));
    assert_eq!(session_key::named(&t.alpha, C1).await?, app_key(), "recorded anew beside its undone record");
    Ok(())
}

/// The back-out after retired principals moved: the session's lead was succeeded after a rewind and
/// its successor retired, and a subagent retired its principal, then came back under the key. Each
/// principal under the key, retired or not, goes back under the session's latest conversation,
/// where no principal holds its place and a build from before the key finds it for the agent bound
/// to it; the retired lead the move left under an earlier conversation stays there, where that
/// build found it before.
#[tokio::test]
async fn the_back_out_puts_moved_retired_principals_where_a_build_from_before_the_key_finds_them() -> Result<()> {
    let t = two().await?;
    let first = name(&t.alpha, &under(C1, MAIN), "lead-one", AgentRole::Lead).await?;
    let second =
        ops::add_successor(&t.alpha, "lead-two", None, None, None, None, Some(&under(C2, MAIN)), "lead-one").await?;
    ops::retire_principal(&t.alpha, "lead-two").await?;
    let done = name(&t.alpha, &under(C1, "a1"), "impl-done", AgentRole::Implementer).await?;
    ops::retire_principal(&t.alpha, "impl-done").await?;
    command(&t.alpha, C3, Some(X), lists(&[C3, C2, C1])).await?;
    add_as(&t.alpha, &under(X, "a1"), "impl-done", None).await?;

    let undone = session_key::undo(&t.alpha).await?;
    assert_eq!(undone[0].conversation, C3);
    assert_eq!(acting(&t.alpha, &under(C3, MAIN)).await?, Some(second.successor));
    assert_eq!(acting(&t.alpha, &under(C1, MAIN)).await?, Some(first));
    assert_eq!(acting(&t.alpha, &under(C3, "a1")).await?, Some(done));
    assert!(t.alpha.get::<PrincipalView>(done).await?.active()?, "it stays back");
    Ok(())
}

/// A session whose lead is bound under the key, and whose own thread named itself anew in its second
/// conversation before the app listed it: the move left that principal behind under the
/// conversation, the session's latest, and the thread acts as the lead. Gives the lead and the one
/// left behind.
async fn a_principal_left_behind_under_the_latest_conversation(t: &Two) -> Result<(EntityId, EntityId)> {
    command(&t.alpha, C1, Some(X), lists(&[C1])).await?;
    let sam = name(&t.alpha, &under(X, MAIN), "lead-sam", AgentRole::Lead).await?;
    let early = name(&t.alpha, &under(C2, MAIN), "impl-early", AgentRole::Implementer).await?;
    later().await;
    let (_, left) = command(&t.alpha, C2, Some(X), lists(&[C2, C1])).await?;
    assert_eq!(left.len(), 1, "the move leaves impl-early behind");
    assert_eq!(acting(&t.alpha, &under(X, MAIN)).await?, Some(sam));
    Ok((sam, early))
}

/// The back-out where the move left a principal that is not retired behind under the session's
/// latest conversation: the session's lead stays bound under the key, since the other holds its
/// agent's place under that conversation, and the back-out says so, naming both. The conversation's
/// subject holds the one principal, as which a build from before the key has the thread act. A
/// later run finds the lead under the key still, moves nothing, and says the same again; once the
/// principal that kept the lead out is retired, a run puts the lead back beside it.
#[tokio::test]
async fn the_back_out_leaves_under_the_key_a_principal_whose_place_another_holds() -> Result<()> {
    let t = two().await?;
    let (sam, early) = a_principal_left_behind_under_the_latest_conversation(&t).await?;
    let undone = session_key::undo(&t.alpha).await?;
    let stays = LeftUnderKey {
        project: "alpha".into(),
        principal: "lead-sam".into(),
        subject: under(X, MAIN),
        kept_out_by: "impl-early".into(),
        why: Why::AgentTaken,
    };
    assert_eq!(undone.len(), 1);
    assert_eq!(undone[0].conversation, C2);
    assert_eq!((&undone[0].moved, &undone[0].left), (&Vec::new(), &vec![stays.clone()]));
    assert_eq!(
        stays.to_string(),
        format!("in project alpha, @lead-sam stays bound to {}, under its session's key, since @impl-early is bound to the same agent under the session's latest conversation and is not retired: a build from before the key has the agent act as @impl-early, and no agent as @lead-sam", under(X, MAIN))
    );
    assert_eq!(bound_subject(&t.alpha, sam).await?, Some(under(X, MAIN)));
    assert_eq!(bound_to(&t.alpha, &under(C2, MAIN)).await?, vec![early]);
    assert_eq!(acting(&t.alpha, &under(C2, MAIN)).await?, Some(early));
    let later_run = Undone { session: X.into(), conversation: C2.into(), moved: Vec::new(), left: vec![stays] };
    assert_eq!(session_key::undo(&t.alpha).await?, vec![later_run]);
    ops::retire_principal(&t.alpha, "impl-early").await?;
    let put_back = Undone {
        session: X.into(),
        conversation: C2.into(),
        moved: vec![("alpha".into(), "lead-sam".into(), under(C2, MAIN))],
        left: Vec::new(),
    };
    assert_eq!(session_key::undo(&t.alpha).await?, vec![put_back]);
    assert_eq!(acting(&t.alpha, &under(C2, MAIN)).await?, Some(sam));
    Ok(())
}

/// After a back-out that left the session's lead under the key, the session's next conversation
/// keys the session again: its own thread acts as the lead, as it did before the back-out, and the
/// principal that held the lead's place under the earlier conversation is left behind there again,
/// and said.
#[tokio::test]
async fn a_principal_the_back_out_left_under_the_key_is_its_agents_again_at_the_next_conversation() -> Result<()> {
    let t = two().await?;
    let (sam, early) = a_principal_left_behind_under_the_latest_conversation(&t).await?;
    session_key::undo(&t.alpha).await?;
    assert_eq!(acting(&t.alpha, &under(C2, MAIN)).await?, Some(early), "until the next conversation");
    let (key, left) = command(&t.alpha, C3, Some(X), lists(&[C3, C2, C1])).await?;
    assert_eq!(key, app_key());
    let said: Vec<(&str, &str)> = left.iter().map(|l| (l.principal.as_str(), l.kept_out_by.as_str())).collect();
    assert_eq!(said, vec![("impl-early", "lead-sam")]);
    assert_eq!(acting(&t.alpha, &under(X, MAIN)).await?, Some(sam));
    assert_eq!(bound_subject(&t.alpha, early).await?, Some(under(C2, MAIN)));
    Ok(())
}

/// The back-out where several principals are bound to one agent under the key, each a retired one
/// the move brought and one an older build named under the conversation since, which the agent's
/// next command moved beside it. Beside one that is not retired, the retired one stays under the
/// key, unsaid, and the other goes back. Of two retired ones, the one the agent acts as goes back,
/// the one that wrote last, whether it was named first or last and whichever of their names sorts
/// first, and the other stays. No subject ends with two principals bound to it.
#[tokio::test]
async fn of_several_principals_under_the_key_for_one_agent_the_back_out_puts_back_the_one_it_acts_as() -> Result<()> {
    let t = two().await?;
    let retired = async |agent: &str, handle: &str| {
        let made = name(&t.alpha, &under(C1, agent), handle, AgentRole::Implementer).await?;
        ops::retire_principal(&t.alpha, handle).await?;
        anyhow::Ok(made)
    };
    let (gone, a, c) =
        (retired("a1", "impl-gone").await?, retired("a2", "impl-a").await?, retired("a3", "impl-c").await?);
    command(&t.alpha, C1, Some(X), lists(&[C1])).await?;
    later().await;
    let here = name(&t.alpha, &under(C1, "a1"), "impl-here", AgentRole::Implementer).await?;
    let b = name(&t.alpha, &under(C1, "a2"), "impl-b", AgentRole::Implementer).await?;
    let d = name(&t.alpha, &under(C1, "a3"), "impl-d", AgentRole::Implementer).await?;
    for agent in ["a1", "a2", "a3"] {
        assert!(catch_up(&t.alpha, &under(X, agent)).await?, "{agent}");
    }
    ops::retire_principal(&t.alpha, "impl-b").await?;
    ops::retire_principal(&t.alpha, "impl-d").await?;
    // impl-c, named before impl-d, wrote after it: the person brought it back, it wrote, and it
    // was retired again.
    later().await;
    ops::add_principal(&t.alpha, "impl-c", None, None, None, Some(c), None).await?;
    dormancy::wrote(&t.alpha, c).await?;
    ops::retire_principal(&t.alpha, "impl-c").await?;

    let undone = session_key::undo(&t.alpha).await?;
    assert!(undone[0].left.is_empty(), "a retired principal that stays is not said");
    let mut moved: Vec<&str> = undone[0].moved.iter().map(|(_, principal, _)| principal.as_str()).collect();
    moved.sort();
    assert_eq!(moved, ["impl-b", "impl-c", "impl-here"]);
    for (agent, back, stays) in [("a1", here, gone), ("a2", b, a), ("a3", c, d)] {
        assert_eq!(bound_to(&t.alpha, &under(C1, agent)).await?, vec![back], "{agent}");
        assert_eq!(bound_to(&t.alpha, &under(X, agent)).await?, vec![stays], "{agent}");
    }
    Ok(())
}

/// A session has one lead at the back-out too (D119): the session's lead stays bound under the key
/// where a lead the move left behind is bound to a subagent under the session's latest
/// conversation, and the back-out says so, naming that lead.
#[tokio::test]
async fn the_back_out_gives_the_latest_conversation_no_second_lead() -> Result<()> {
    let t = two().await?;
    let sam = name(&t.alpha, &under(X, MAIN), "lead-sam", AgentRole::Lead).await?;
    let other = name(&t.alpha, &under(C2, "a1"), "lead-other", AgentRole::Lead).await?;
    let (_, left) = command(&t.alpha, C2, Some(X), lists(&[C2])).await?;
    assert_eq!(left.len(), 1, "the move leaves lead-other behind");
    let undone = session_key::undo(&t.alpha).await?;
    let stays = &undone[0].left;
    assert_eq!(stays.len(), 1);
    assert_eq!(
        (stays[0].principal.as_str(), stays[0].kept_out_by.as_str(), stays[0].why),
        ("lead-sam", "lead-other", Why::SecondLead)
    );
    assert_eq!(
        stays[0].to_string(),
        format!("in project alpha, @lead-sam stays bound to {}, under its session's key, since it holds lead and the session's latest conversation has a lead already, @lead-other, and a session has one lead: a build from before the key has no agent act as @lead-sam", under(X, MAIN))
    );
    assert_eq!(bound_subject(&t.alpha, sam).await?, Some(under(X, MAIN)));
    assert_eq!(bound_subject(&t.alpha, other).await?, Some(under(C2, "a1")));
    assert!(bound_to(&t.alpha, &under(C2, MAIN)).await?.is_empty());
    Ok(())
}

/// The lead bound under the key of a session whose records are all undone, where a build from
/// before the key finds the thread unnamed. A command of the session leaves the lead so when it
/// runs between a back-out's move of the lead and its undoing of the session's records, and moves
/// the lead to the key again; this test binds it there by hand. A run of the back-out puts the lead
/// back under the session's latest conversation and gives it as put back, and the run after that
/// finds nothing to do.
#[tokio::test]
async fn the_back_out_puts_back_a_principal_bound_under_the_key_of_a_session_undone_before() -> Result<()> {
    let t = two().await?;
    command(&t.alpha, C1, Some(X), lists(&[C1])).await?;
    let lead = name(&t.alpha, &under(X, MAIN), "lead-sam", AgentRole::Lead).await?;
    later().await;
    command(&t.alpha, C2, Some(X), lists(&[C2, C1])).await?;
    session_key::undo(&t.alpha).await?;
    bind(&t.alpha, lead, &under(X, MAIN)).await?;
    assert_eq!(acting(&t.alpha, &under(C2, MAIN)).await?, None);

    let put_back = Undone {
        session: X.into(),
        conversation: C2.into(),
        moved: vec![("alpha".into(), "lead-sam".into(), under(C2, MAIN))],
        left: Vec::new(),
    };
    assert_eq!(session_key::undo(&t.alpha).await?, vec![put_back]);
    assert_eq!(acting(&t.alpha, &under(C2, MAIN)).await?, Some(lead));
    assert!(session_key::undo(&t.alpha).await?.is_empty(), "nothing is left to do");
    Ok(())
}

/// A command of a running session beside the back-out, which this test runs a step at a time. Once
/// the back-out has put a project's lead back under the session's conversation, and while that
/// conversation's record is live, the session's own thread runs a command: keyed by the session
/// still, it finds no principal under the key and moves the lead to the key again. The same run of
/// the back-out, once it has undone the session's records, puts that lead back, and gives it once
/// among the principals it put back.
#[tokio::test]
async fn a_command_of_a_running_session_beside_the_back_out_does_not_undo_it() -> Result<()> {
    let folder = tempfile::tempdir()?;
    let t = two_in(&folder).await?;
    command(&t.alpha, C1, Some(X), lists(&[C1])).await?;
    let lead = name(&t.alpha, &under(X, MAIN), "lead-sam", AgentRole::Lead).await?;
    let their_lead = name(&t.beta, &under(X, MAIN), "lead-sam", AgentRole::Lead).await?;
    let mut undo = std::pin::pin!(session_key::undo(&t.alpha));
    let mut ran_beside = false;
    let undone = loop {
        if let Some(undone) = step(&mut undo).await {
            break undone?;
        }
        for (graph, lead) in [(&t.alpha, lead), (&t.beta, their_lead)] {
            let put_back = bound_subject(graph, lead).await? == Some(under(C1, MAIN));
            if !ran_beside && put_back && recorded_key(graph, C1, Some(X)).await? == app_key() {
                assert!(catch_up(graph, &under(X, MAIN)).await?, "the command moves the lead to the key again");
                ran_beside = true;
            }
        }
        tokio::task::yield_now().await;
    };
    assert!(ran_beside, "the back-out never paused between putting a lead back and undoing the session's record");
    assert_eq!(bound_subject(&t.alpha, lead).await?, Some(under(C1, MAIN)));
    assert_eq!(bound_subject(&t.beta, their_lead).await?, Some(under(C1, MAIN)));
    let mut moved = undone[0].moved.clone();
    moved.sort();
    let back = |project: &str| (project.to_string(), "lead-sam".to_string(), under(C1, MAIN));
    assert_eq!((moved, &undone[0].left), (vec![back("alpha"), back("beta")], &Vec::new()));
    Ok(())
}

/// A session that starts a new conversation while the back-out runs, before the back-out comes to
/// it. The back-out reads a session's records at the session's turn, so it puts the session's lead
/// back under the new conversation, where a build from before the key finds the thread named, and
/// undoes the new conversation's record with the others. This test runs the back-out a step at a
/// time, and the other session's first command in its new conversation once the back-out has put
/// back the lead of the session whose key sorts first.
#[tokio::test]
async fn the_back_out_puts_a_lead_under_a_conversation_its_session_started_before_its_turn() -> Result<()> {
    let folder = tempfile::tempdir()?;
    let t = two_in(&folder).await?;
    command(&t.alpha, C1, Some(X), lists(&[C1])).await?;
    let first_lead = name(&t.alpha, &under(X, MAIN), "lead-first", AgentRole::Lead).await?;
    command(&t.alpha, C2, Some(Y), lists(&[C2])).await?;
    let lead = name(&t.alpha, &under(Y, MAIN), "lead-sam", AgentRole::Lead).await?;
    later().await;
    let mut undo = std::pin::pin!(session_key::undo(&t.alpha));
    let mut started = false;
    let undone = loop {
        if let Some(undone) = step(&mut undo).await {
            break undone?;
        }
        if !started && bound_subject(&t.alpha, first_lead).await? == Some(under(C1, MAIN)) {
            let keyed = Key { id: Y.into(), origin: Origin::App };
            assert_eq!(command(&t.alpha, C3, Some(Y), lists(&[C3, C2])).await?, (keyed, Vec::new()));
            started = true;
        }
        tokio::task::yield_now().await;
    };
    assert!(started, "the back-out never paused at the first session, its lead put back");
    assert_eq!(bound_subject(&t.alpha, lead).await?, Some(under(C3, MAIN)));
    let unkeyed = Key { id: C3.into(), origin: Origin::Undone { app_session: Some(Y.into()) } };
    assert_eq!(recorded_key(&t.alpha, C3, Some(Y)).await?, unkeyed);
    assert_eq!(acting(&t.alpha, &under(C3, MAIN)).await?, Some(lead));
    let given: Vec<(&str, &str)> = undone.iter().map(|u| (u.session.as_str(), u.conversation.as_str())).collect();
    assert_eq!(given, vec![(X, C1), (Y, C3)]);
    Ok(())
}

/// The back-out undoes the record of a session's latest conversation before the record of an
/// earlier one: a command of the session moves a principal the back-out has put back to the key
/// again only while the record of the latest conversation, which the principal is under, is live.
/// Run a step at a time, the back-out is found with the latest conversation's record undone and
/// the earlier one's live, and never the other way round.
#[tokio::test]
async fn the_back_out_undoes_the_record_of_a_sessions_latest_conversation_first() -> Result<()> {
    let folder = tempfile::tempdir()?;
    let t = two_in(&folder).await?;
    command(&t.alpha, C1, Some(X), lists(&[C1])).await?;
    later().await;
    command(&t.alpha, C2, Some(X), lists(&[C2, C1])).await?;
    let live = async |conversation| anyhow::Ok(recorded_key(&t.alpha, conversation, Some(X)).await? == app_key());
    let mut undo = std::pin::pin!(session_key::undo(&t.alpha));
    let mut latest_first = false;
    while step(&mut undo).await.transpose()?.is_none() {
        let (earlier, latest) = (live(C1).await?, live(C2).await?);
        assert!(earlier || !latest, "the earlier conversation's record is undone and the latest's is live");
        latest_first |= earlier && !latest;
        tokio::task::yield_now().await;
    }
    assert!(latest_first, "the back-out never paused between undoing the two records");
    Ok(())
}

/// A back-out cut off once it had put a session's principals back and undone the record of the
/// session's latest conversation, the record of its earlier one still live, and run again: it ends
/// as a back-out that ran through ends. The subagent the first run put back stays under the latest
/// conversation, and the lead the first run left under the key, since another principal holds the
/// thread's place under that conversation, is left there again and said, not bound under the
/// earlier conversation, whose record is the one still live.
#[tokio::test]
async fn a_back_out_cut_off_and_run_again_ends_as_one_that_ran_through() -> Result<()> {
    let keyed = async || {
        let t = two().await?;
        let (sam, early) = a_principal_left_behind_under_the_latest_conversation(&t).await?;
        let ana = name(&t.alpha, &under(X, "a1"), "impl-ana", AgentRole::Implementer).await?;
        anyhow::Ok((t, [sam, early, ana]))
    };
    let (through, principals) = keyed().await?;
    let ran_through = session_key::undo(&through.alpha).await?;
    let mut ends = Vec::new();
    for principal in principals {
        ends.push(bound_subject(&through.alpha, principal).await?);
    }
    assert_eq!(ends, [Some(under(X, MAIN)), Some(under(C2, MAIN)), Some(under(C2, "a1"))]);

    let (cut, principals) = keyed().await?;
    // What a run wrote before it was cut off: the subagent put back, and the latest conversation's
    // record undone.
    bind(&cut.alpha, principals[2], &under(C2, "a1")).await?;
    undo_records(&cut.alpha, C2).await?;
    let again = session_key::undo(&cut.alpha).await?;
    for (principal, end) in principals.into_iter().zip(&ends) {
        assert_eq!(&bound_subject(&cut.alpha, principal).await?, end);
    }
    assert_eq!((again[0].conversation.as_str(), &again[0].left), (C2, &ran_through[0].left));
    assert!(again[0].moved.is_empty(), "the run that was cut off had put impl-ana back");
    let undone = Key { id: C1.into(), origin: Origin::Undone { app_session: None } };
    assert_eq!(recorded_key(&cut.alpha, C1, None).await?, undone, "the earlier conversation's record is undone too");
    Ok(())
}

/// A conversation recorded from the app's list is dated by the first command that carries it, as
/// after resuming an earlier conversation, so that the graph knows it is the latest: the back-out
/// puts the session's principals under it.
#[tokio::test]
async fn a_listed_conversation_a_command_carries_later_becomes_the_latest() -> Result<()> {
    let t = two().await?;
    command(&t.alpha, C2, Some(X), lists(&[C2, C1])).await?;
    let lead = name(&t.alpha, &under(X, MAIN), "lead-sam", AgentRole::Lead).await?;
    later().await;
    let found = session_key::find(&t.alpha, C1, Some(X), |app| panic!("the app's record of {app} was read")).await?;
    assert_eq!(found.key, app_key());
    found.recording.expect("the date to write").write(&t.alpha).await?;
    let again = session_key::find(&t.alpha, C1, Some(X), |app| panic!("the app's record of {app} was read")).await?;
    assert!(again.recording.is_none(), "dated once");
    let undone = session_key::undo(&t.alpha).await?;
    assert_eq!(undone[0].conversation, C1);
    assert_eq!(bound_subject(&t.alpha, lead).await?, Some(under(C1, MAIN)));
    Ok(())
}
