//! What a session waits on the person for: the tasks of a person's that its active tasks depend on, and the
//! proposed decisions they cite.

use super::relation_of_a_word::make_relation;
use super::*;
use ankurah::property::value::LWWMut;
use ankurah::{Property, Ref, Value};
use fwd_core::rules::DecisionMove;

/// The active task of an agent waits on a person for each unfinished task of the person's that it depends on,
/// in the order it came to depend on them: one the person has yet to start, one on hold, and one of another
/// project's person. Not for one that is done, for one that no one or another agent has taken, for one it
/// no longer depends on, nor for what the person's task depends on itself.
#[tokio::test]
async fn an_active_task_waits_for_the_unfinished_tasks_of_people_it_depends_on() -> Result<()> {
    let t = two().await?;
    let lead = agent(&t.alpha, "lead-sam", LEAD).await?;
    let another = agent(&t.alpha, "impl-tide", "claude-code:s2/main").await?;
    let retry = started(&t.alpha, lead, "Retry on disconnect").await?;
    let open = assigned(&t.alpha, t.ines, "Write the copy").await?;
    let on_hold = assigned(&t.alpha, t.ines, "Name the page").await?;
    ops::hold(&t.alpha, t.ines, on_hold, "waits for the copy").await?;
    let theirs = assigned(&t.beta, t.omar, "Order the cable").await?;
    let done = assigned(&t.alpha, t.ines, "Pick the colour").await?;
    ops::transition(&t.alpha, t.ines, done, Verb::Done, None).await?;
    let no_ones = filed(&t.alpha, t.ines, "Sweep the logs").await?;
    let agents = started(&t.alpha, another, "Draw the panel").await?;
    let no_longer = assigned(&t.alpha, t.ines, "Measure the delay").await?;
    for on in [open, on_hold, theirs, done, no_ones, agents, no_longer] {
        depends(&t.alpha, lead, retry, on).await?;
    }
    ops::unlink(&t.alpha, lead, RelationKind::DependsOn, retry, no_longer, "the delay is known").await?;
    let beyond = assigned(&t.alpha, t.ines, "Hire a writer").await?;
    depends(&t.alpha, t.ines, open, beyond).await?;

    let active = records(&t.alpha, ActiveFor::Agent(LEAD)).await?;
    // The three relations may be made in one millisecond, and then go by their ids.
    assert_eq!(active[0], callers(retry, ActiveKind::Task));
    let waited: BTreeSet<EntityId> = active[1..].iter().map(|r| r.id).collect();
    assert_eq!((waited, active.len()), (BTreeSet::from([open, on_hold, theirs]), 4), "{active:?}");
    assert!(active[1..].iter().all(|r| *r == waited_for(r.id, ActiveKind::Task)), "{active:?}");
    Ok(())
}

/// It waits on a person for the ruling on each proposed decision it cites. A decision that was accepted or
/// rejected waits for no one, and one it no longer cites is not its matter.
#[tokio::test]
async fn an_active_task_waits_for_the_ruling_on_the_proposed_decisions_it_cites() -> Result<()> {
    let t = two().await?;
    let lead = agent(&t.alpha, "lead-sam", LEAD).await?;
    let retry = started(&t.alpha, lead, "Retry on disconnect").await?;
    let pending = proposed(&t.alpha, lead, "Retries jitter").await?;
    let accepted = proposed(&t.alpha, lead, "Retries back off").await?;
    let rejected = proposed(&t.alpha, lead, "Retries never end").await?;
    let no_longer = proposed(&t.alpha, lead, "Names are short").await?;
    for decision in [pending, accepted, rejected, no_longer] {
        ops::cite(&t.alpha, lead, retry, decision, None).await?;
    }
    ops::move_decision(&t.alpha, t.ines, accepted, DecisionMove::Accept, "it held under load").await?;
    ops::move_decision(&t.alpha, t.ines, rejected, DecisionMove::Reject, "a queue would grow").await?;
    ops::unlink(&t.alpha, lead, RelationKind::Cites, retry, no_longer, "it names nothing").await?;
    assert_eq!(
        records(&t.alpha, ActiveFor::Agent(LEAD)).await?,
        [callers(retry, ActiveKind::Task), waited_for(pending, ActiveKind::Decision)]
    );
    Ok(())
}

/// A session waits for what the active tasks of any of its agents wait for, each once, after all that it
/// holds; and not for what a task in the backlog would wait for, since no one is held up by it now.
#[tokio::test]
async fn a_session_waits_once_for_what_any_of_its_active_tasks_waits_for() -> Result<()> {
    let t = two().await?;
    let lead = agent(&t.alpha, "lead-sam", LEAD).await?;
    let subagent = agent(&t.alpha, "impl-sam", SUBAGENT).await?;
    let retry = started(&t.alpha, lead, "Retry on disconnect").await?;
    let cap = started(&t.alpha, subagent, "Cap the backoff").await?;
    let next_up = assigned(&t.alpha, lead, "Log each retry").await?;
    let copy = assigned(&t.alpha, t.ines, "Write the copy").await?;
    let jitter = proposed(&t.alpha, lead, "Retries jitter").await?;
    for task in [retry, cap] {
        depends(&t.alpha, lead, task, copy).await?;
        ops::cite(&t.alpha, lead, task, jitter, None).await?;
    }
    let later = assigned(&t.alpha, t.ines, "Name the page").await?;
    let short = proposed(&t.alpha, lead, "Names are short").await?;
    depends(&t.alpha, lead, next_up, later).await?;
    ops::cite(&t.alpha, lead, next_up, short, None).await?;
    let waited = [waited_for(copy, ActiveKind::Task), waited_for(jitter, ActiveKind::Decision)];
    let held = [callers(retry, ActiveKind::Task), held_by("impl-sam", cap, ActiveKind::Task)];
    assert_eq!(records(&t.alpha, ActiveFor::Agent(LEAD)).await?, [&held[..], &waited[..]].concat());

    // Finished, the lead's task waits for nothing more, and the subagent's does still.
    ops::transition(&t.alpha, lead, retry, Verb::Done, None).await?;
    let held = [held_by("impl-sam", cap, ActiveKind::Task)];
    assert_eq!(records(&t.alpha, ActiveFor::Agent(LEAD)).await?, [&held[..], &waited[..]].concat());
    Ok(())
}

/// A dependency that does not say whether it holds is told by the relation's id, and a citation of a decision
/// the node does not hold by the id it cites, beside what can be read.
#[tokio::test]
async fn what_is_waited_for_and_does_not_read_is_told_by_its_id() -> Result<()> {
    let t = two().await?;
    let lead = agent(&t.alpha, "lead-sam", LEAD).await?;
    let retry = started(&t.alpha, lead, "Retry on disconnect").await?;
    let copy = assigned(&t.alpha, t.ines, "Write the copy").await?;
    depends(&t.alpha, lead, retry, copy).await?;
    let without_status =
        make_relation(&t.alpha, lead, Some("depends_on"), (retry, copy), None::<RelationStatus>).await?;
    let nobodys = EntityId::from_bytes([7; 32]);
    make_relation(&t.alpha, lead, Some("cites"), (retry, nobodys), RelationStatus::Accepted).await?;
    let active = read(&t.alpha, ActiveFor::Agent(LEAD)).await?;
    assert_eq!(active.records, [callers(retry, ActiveKind::Task), waited_for(copy, ActiveKind::Task)]);
    assert_eq!(active.unreadable, BTreeSet::from([without_status, nobodys]));
    Ok(())
}

/// A value of what an active task depends on or cites that does not say whether the person is waited for.
#[derive(Debug, Clone, Copy)]
enum NotSaid {
    StatusOfTheTask,
    WhoTheAssigneeIs,
    StatusOfTheDecision,
    ProjectOfTheDecision,
}

/// Stores in `property` a value of another type than it has, as no writer of fwd's leaves one.
fn mistype<T: Property>(property: LWWMut<T>) {
    property.backend.set(property.property, Some(Value::Bool(true)));
}

/// Each is told by the id of the record that has the value, and an assignee that is no principal of the node by the
/// id the task holds. The person is not said to be waited for there, and the rest stands.
#[tokio::test]
async fn what_may_be_waited_for_and_does_not_say_so_is_told_by_its_id() -> Result<()> {
    for not_said in [
        NotSaid::StatusOfTheTask,
        NotSaid::WhoTheAssigneeIs,
        NotSaid::StatusOfTheDecision,
        NotSaid::ProjectOfTheDecision,
    ] {
        let t = two().await?;
        let lead = agent(&t.alpha, "lead-sam", LEAD).await?;
        let retry = started(&t.alpha, lead, "Retry on disconnect").await?;
        let copy = assigned(&t.alpha, t.ines, "Write the copy").await?;
        let jitter = proposed(&t.alpha, lead, "Retries jitter").await?;
        depends(&t.alpha, lead, retry, copy).await?;
        ops::cite(&t.alpha, lead, retry, jitter, None).await?;

        let (task, decision): (TaskView, DecisionView) = (t.alpha.get(copy).await?, t.alpha.get(jitter).await?);
        let nobody = EntityId::from_bytes([7; 32]);
        let trx = t.node.begin();
        let told = match not_said {
            NotSaid::StatusOfTheTask => {
                mistype(task.edit(&trx)?.status()?);
                copy
            }
            NotSaid::WhoTheAssigneeIs => {
                task.edit(&trx)?.assignee()?.set(&Some(Ref::new(nobody)))?;
                nobody
            }
            NotSaid::StatusOfTheDecision => {
                mistype(decision.edit(&trx)?.status()?);
                jitter
            }
            NotSaid::ProjectOfTheDecision => {
                mistype(decision.edit(&trx)?.project()?);
                jitter
            }
        };
        trx.commit().await?;

        let active = read(&t.alpha, ActiveFor::Agent(LEAD)).await?;
        let other = match not_said {
            NotSaid::StatusOfTheTask | NotSaid::WhoTheAssigneeIs => waited_for(jitter, ActiveKind::Decision),
            NotSaid::StatusOfTheDecision | NotSaid::ProjectOfTheDecision => waited_for(copy, ActiveKind::Task),
        };
        assert_eq!(active.records, [callers(retry, ActiveKind::Task), other], "{not_said:?}");
        assert_eq!(active.unreadable, BTreeSet::from([told]), "{not_said:?}");
    }
    Ok(())
}
