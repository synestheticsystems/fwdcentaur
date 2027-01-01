use super::*;
use fwd_core::memories::ATTACHED_TO_SESSION_THRESHOLD;

/// The sentence that asks the own thread of a session that has `held` memories to go through them.
fn asks(held: usize) -> String {
    format!("This session has {held} memories attached: ask of each whether it is still valid and bears on the work, and let go of one that does not with `fwd memory detach --reason '<why>' <id>` (`fwd memory list --session` lists them all).")
}

/// The sentence that asks a subagent of such a session to go through its own.
fn asks_a_subagent(held: usize) -> String {
    format!("This session has {held} memories attached: ask of each of those attached to you whether it is still valid and bears on the work, and let go of one that does not with `fwd memory detach --reason '<why>' <id>` (`fwd memory list` lists yours).")
}

/// Writes down as many memories as the threshold in the session of the lead, one of them its subagent's;
/// none of the answers asks anything. The id of the subagent's.
fn up_to_the_threshold(s: &Scratch) -> Result<String> {
    for n in 1..ATTACHED_TO_SESSION_THRESHOLD {
        let out = s.run(&s.widgets, LEAD, &["memory", "create", &format!("Lesson {n}"), "--why", WHY])?;
        assert!(out.status.success() && out.stderr.is_empty(), "{}", String::from_utf8_lossy(&out.stderr));
    }
    s.memory(SAM, BACKOFF)
}

/// The own thread of a session with one memory more than the threshold is asked to go through the session's,
/// and a subagent of it that has one of its own to go through its own; at the threshold neither is, nor is an agent of
/// another session, nor one that asks for its other sections alone.
#[test]
fn a_session_with_more_memories_than_the_threshold_is_asked_to_go_through_them_and_one_at_it_is_not() -> Result<()> {
    let s = Scratch::new()?;
    up_to_the_threshold(&s)?;
    for agent in [LEAD, SAM] {
        assert!(!s.text(agent, &["context"])?.contains("This session has"));
        assert_eq!(s.json(&s.widgets, agent, &["context"])?["nudges"], json!([]));
    }

    let last = s.memory(LEAD, RETRY)?;
    let held = ATTACHED_TO_SESSION_THRESHOLD + 1;
    for (agent, says) in [(LEAD, asks(held)), (SAM, asks_a_subagent(held))] {
        let text = s.text(agent, &["context"])?;
        assert_eq!(text.lines().filter(|line| *line == says).count(), 1, "{text}");
        let nudge = json!({"about": "memories", "held": held, "threshold": held - 1, "says": says});
        assert_eq!(s.json(&s.widgets, agent, &["context"])?["nudges"], json!([nudge]));
    }
    assert!(!s.text(TIDE, &["context"])?.contains("This session has"));
    assert!(!s.text(LEAD, &["context", "--include", "questions,assigned"])?.contains("This session has"));

    s.json(&s.widgets, LEAD, &["memory", "detach", "--reason", "merged", &last])?;
    assert!(!s.text(LEAD, &["context"])?.contains("This session has"), "one let go");
    Ok(())
}

/// A subagent can let go of its own memories alone, so one that has none is asked nothing, however many
/// its session has.
#[test]
fn a_subagent_with_no_memory_of_its_own_is_not_asked_to_go_through_its_sessions() -> Result<()> {
    let s = Scratch::new()?;
    let sams = up_to_the_threshold(&s)?;
    s.json(&s.widgets, LEAD, &["memory", "attach", &sams])?;
    s.json(&s.widgets, SAM, &["memory", "detach", "--reason", "the lead keeps it", &sams])?;
    s.memory(LEAD, RETRY)?;
    assert!(s.text(LEAD, &["context"])?.contains(&asks(ATTACHED_TO_SESSION_THRESHOLD + 1)));
    let text = s.text(SAM, &["context"])?;
    assert!(!text.contains("This session has"), "{text}");
    assert_eq!(s.json(&s.widgets, SAM, &["context"])?["nudges"], json!([]));
    Ok(())
}

/// The memory that is one too many is made, and its answer says beside it what the agent would read at its
/// start, whichever format the answer is in and whether it is the own thread or a subagent.
#[test]
fn writing_down_the_one_too_many_is_answered_with_the_same_sentence_as_a_start() -> Result<()> {
    let s = Scratch::new()?;
    up_to_the_threshold(&s)?;
    for (past, (agent, format)) in (1..).zip([(LEAD, "json"), (LEAD, "text"), (SAM, "json"), (SAM, "text")]) {
        let title = format!("Lesson {past} past the threshold");
        let create = ["--format", format, "memory", "create", &title, "--why", WHY];
        let out = s.run(&s.widgets, agent, &create)?;
        assert!(out.status.success() && String::from_utf8_lossy(&out.stdout).contains(&title), "{out:?}");
        let held = ATTACHED_TO_SESSION_THRESHOLD + past;
        let says = if agent == SAM { asks_a_subagent(held) } else { asks(held) };
        assert_eq!(String::from_utf8_lossy(&out.stderr), format!("fwd: {says}\n"));
        assert!(s.text(agent, &["context"])?.lines().any(|line| line == says));
    }
    Ok(())
}
