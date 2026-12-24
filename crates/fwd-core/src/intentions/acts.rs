//! What is done to an intention that whoever works by it must hear of at once: a response to it,
//! a new title or new words, its fulfilment or its withdrawal, and its being taken off principals.
//! Each act that changes the intention writes its change and a comment saying in plain words what
//! it did, with the note its writer adds, in one transaction ([`prepare_comment`]), whoever makes
//! it, so that routing tells each principal the intention is assigned to, those the act took it off
//! and whoever's words it is in exactly what changed (docs/design/agents-and-inbox.md, rule 15), and
//! a refused act writes neither. The intention is changed, and its comment written, in its own
//! project, where it is placed, whichever project's graph an act is given; what the comment's text
//! names is read in the graph the act is given, the project its writer names things in.

use super::{
    assignments, at, followed_principal, outcome, principal_ref, quotation, whose_words, IntentionParts, Outcome,
};
use crate::model::{MessagePriority, PlacementView, PrincipalKind, PrincipalView, RelationStatus};
use crate::now_ms;
use crate::ops::{self, MessageContext, Post};
use crate::project_graph::{ProjectGraph, ProjectTransaction};
use crate::references;
use crate::rules;
use ankurah::component::Mutable;
use ankurah::entity::LocalTrxEntity;
use ankurah::property::Ref;
use ankurah::EntityId;
use ankurah_commons::cognition::Intention;
use ankurah_commons::records::{Closed, ClosedView, Edited, EditedView};
use anyhow::{bail, Result};

/// Responds to the intention as `by`: a comment on it, `text` as given, its references resolved in
/// `graph`'s project as any message's are ([`ops::post_message`]), since that is the project its
/// writer names things in, made in the intention's project and joined to the intention there by a
/// `concerns` relation, in one transaction. The comment's id.
pub async fn respond(
    graph: &ProjectGraph,
    by: EntityId,
    (placement, _): &(PlacementView, IntentionParts),
    text: &str,
) -> Result<EntityId> {
    let comment = Post::prepare(graph, by, text, MessagePriority::Next, MessageContext::default()).await?;
    let trx = graph.graph_of(placement)?.begin();
    let made = comment.concerning(placement.id()).write(&trx).await?;
    trx.commit().await?;
    Ok(made)
}

/// Gives the intention a new title, new words, or both, as `by` rewords it in its speaker's words
/// (`in_speakers_words`): new words are quoted as theirs, beside the quotations of the words
/// before. One fulfilled or withdrawn is not reworded. Its comment gives the old title and the new,
/// and the new words, then `note`. Whatever is given as it stands changes nothing, and when nothing
/// changes nothing is written: a note given then is refused rather than dropped. True when it
/// changed.
pub async fn reword(
    graph: &ProjectGraph,
    by: EntityId,
    (placement, (intention, _)): &(PlacementView, IntentionParts),
    title: Option<&str>,
    words: Option<&str>,
    said_by: Option<EntityId>,
    note: Option<&str>,
) -> Result<bool> {
    if let Some(ended) = outcome(graph.component_of::<ClosedView>(placement).await?.as_ref())? {
        bail!("the intention is {ended}, and is not reworded");
    }
    let written_for = in_speakers_words(graph, placement, by, said_by).await?;
    let title = title.map(str::trim);
    if title.is_some_and(str::is_empty) {
        bail!("an intention's title cannot be blank");
    }
    let (now_title, now_words) = (intention.title()?, intention.description()?);
    let new_title = title.filter(|t| *t != now_title);
    let new_words = words.filter(|w| *w != now_words);
    if new_title.is_none() && new_words.is_none() {
        if given(note).is_some() {
            bail!(
                "the intention already has that title and those words, so nothing changed and the note was not written; respond to it instead"
            );
        }
        return Ok(false);
    }
    let mut said = Vec::new();
    if let Some(t) = new_title {
        said.push(format!("Retitled from “{now_title}” to “{t}”."));
    }
    if let Some(w) = new_words {
        said.push(words_now(w));
    }
    let comment = prepare_comment(graph, by, placement.id(), &said, note, &[]).await?;
    let now = now_ms();
    let there = graph.graph_of(placement)?;
    let trx = there.begin();
    let m = trx.edit_part::<Intention>(placement).await?;
    if let Some(t) = new_title {
        m.title()?.set(&t.to_string())?;
    }
    if let Some(w) = new_words {
        m.description()?.set(&w.to_string())?;
        quotation::quote_given(&trx, placement.id(), w.to_string(), written_for, by, now).await?;
    }
    record_edit(&there, &trx, placement, Mutable::entity(&*m), by, now).await?;
    comment.write(&trx).await?;
    trx.commit().await?;
    Ok(true)
}

/// What a rewording's comment says of the words it gave: them, quoted, or that there are none now.
fn words_now(words: &str) -> String {
    if words.trim().is_empty() {
        return "Its words are taken out.".into();
    }
    let quoted: Vec<String> = words.lines().map(|l| format!("> {l}").trim_end().to_string()).collect();
    format!("Its words are now:\n\n{}", quoted.join("\n"))
}

/// Marks the intention fulfilled, as `by` does in its speaker's words, as [`reword`] takes them,
/// saying how when `reason` does; its comment says so, then `note`.
pub async fn fulfil(
    graph: &ProjectGraph,
    by: EntityId,
    record: &(PlacementView, IntentionParts),
    reason: Option<&str>,
    said_by: Option<EntityId>,
    note: Option<&str>,
) -> Result<()> {
    close(graph, by, record, Outcome::Fulfilled, reason, said_by, note).await
}

/// Withdraws the intention, as `by` does in its speaker's words, as [`reword`] takes them, saying
/// why: an intention is withdrawn with a reason, as a task's cancellation is. Its comment says it
/// was withdrawn and why, then `note`.
pub async fn withdraw(
    graph: &ProjectGraph,
    by: EntityId,
    record: &(PlacementView, IntentionParts),
    reason: &str,
    said_by: Option<EntityId>,
    note: Option<&str>,
) -> Result<()> {
    if reason.trim().is_empty() {
        bail!("an intention is withdrawn with a reason saying why");
    }
    close(graph, by, record, Outcome::Withdrawn, Some(reason), said_by, note).await
}

/// Ends the intention as `ending` says, with `reason`, trimmed, as its `Closed`'s reason when it
/// says anything, and a comment saying how it ended and why, then `note`. One ended already is
/// refused. One reopened carries its `Closed` still, every field cleared, as the Commons reopen a
/// record, so closing it again fills that in.
async fn close(
    graph: &ProjectGraph,
    by: EntityId,
    (placement, _): &(PlacementView, IntentionParts),
    ending: Outcome,
    reason: Option<&str>,
    said_by: Option<EntityId>,
    note: Option<&str>,
) -> Result<()> {
    let carried = graph.component_of::<ClosedView>(placement).await?;
    if let Some(ended) = outcome(carried.as_ref())? {
        bail!("the intention is {ended} already");
    }
    in_speakers_words(graph, placement, by, said_by).await?;
    let reason = given(reason).map(str::to_string);
    let ended = match ending {
        Outcome::Fulfilled => "Fulfilled",
        Outcome::Withdrawn => "Withdrawn",
    };
    let said = match &reason {
        Some(why) => format!("{ended}: {why}"),
        None => format!("{ended}."),
    };
    let comment = prepare_comment(graph, by, placement.id(), &[said], note, &[]).await?;
    let there = graph.graph_of(placement)?;
    let trx = there.begin();
    let closed =
        Closed { closed: Some(at(now_ms())), by: Some(principal_ref(by)), outcome: Some(ending.to_string()), reason };
    match carried {
        Some(_) => {
            let m = trx.edit_part::<Closed>(placement).await?;
            m.closed()?.set(&closed.closed)?;
            m.by()?.set(&closed.by)?;
            m.outcome()?.set(&closed.outcome)?;
            m.reason()?.set(&closed.reason)?;
        }
        None => {
            let taken = trx.edit(placement)?;
            trx.add(Mutable::entity(&*taken), &closed).await?;
        }
    }
    comment.write(&trx).await?;
    Ok(trx.commit().await?)
}

/// Takes the intention off each principal of `from`, as `by` does: retracts each accepted
/// `assigned_to` from the intention to them, in the intention's project, where they live, with a
/// comment naming whom it was taken off, then `note`. Anyone takes an intention off themselves and
/// a person takes one off anyone, but an agent taking one off another principal is refused. Those
/// of `from` it was taken off, each once: none when the intention was assigned to none of them,
/// when nothing is written and a note given is refused rather than dropped.
pub async fn unassign_from(
    graph: &ProjectGraph,
    by: EntityId,
    (placement, _): &(PlacementView, IntentionParts),
    from: &[EntityId],
    note: Option<&str>,
) -> Result<Vec<EntityId>> {
    if from.is_empty() {
        bail!("no principal was named to take the intention off");
    }
    if from.iter().any(|p| *p != by) && graph.get::<PrincipalView>(by).await?.kind()? != PrincipalKind::Human {
        bail!(
            "refused: an agent takes an intention off itself alone, since whether one stays assigned to another principal is for that principal or a person to decide; leave out --to"
        );
    }
    let (mut holding, mut off) = (Vec::new(), Vec::new());
    for principal in from {
        if off.contains(principal) {
            continue;
        }
        let theirs = assignments(graph, placement.id(), *principal).await?;
        if !theirs.is_empty() {
            off.push(*principal);
            holding.extend(theirs);
        }
    }
    if holding.is_empty() {
        if given(note).is_some() {
            bail!("the intention is assigned to none of them, so nothing was taken off and the note was not written");
        }
        return Ok(off);
    }
    // Each named by a stored reference, as a message's text names one, so that every reader names
    // it as it is named when read.
    let whom: Vec<String> = off.iter().map(|principal| references::Named::entity(*principal).stored()).collect();
    let said = format!("Taken off {}.", ops::and_list(&whom));
    let comment = prepare_comment(graph, by, placement.id(), &[said], note, &off).await?;
    let trx = graph.graph_of(placement)?.begin();
    for r in &holding {
        let m = trx.edit(r)?;
        m.status()?.set(&RelationStatus::Retracted)?;
        m.closed_by()?.set(&Some(Ref::new(by)))?;
        m.closed()?.set(&Some(now_ms()))?;
    }
    comment.write(&trx).await?;
    trx.commit().await?;
    Ok(off)
}

/// Refuses a change to the intention `placement` is on unless it is written in its speaker's words
/// ([`rules::can_change_words`]): `by`'s own, or those of the person `said_by` names. An intention
/// no quotation names a speaker for is refused, since no one is known to change its words. Whose
/// words the change records.
async fn in_speakers_words(
    graph: &ProjectGraph,
    placement: &PlacementView,
    by: EntityId,
    said_by: Option<EntityId>,
) -> Result<EntityId> {
    let written_for = rules::speaker_of(by, followed_principal(graph, said_by).await?)?;
    let Some((Some(speaker), _)) = whose_words(graph, placement.id()).await? else {
        bail!("no quotation says whose words the intention holds, so no one is known to change them");
    };
    rules::can_change_words(speaker, written_for)?;
    Ok(written_for)
}

/// Records in `trx` that `by` changed the words of the placed record `placement` is on at `now`,
/// which `record` changes in it: its `Edited`, added at its first edit.
async fn record_edit(
    graph: &ProjectGraph,
    trx: &ProjectTransaction,
    placement: &PlacementView,
    record: &LocalTrxEntity,
    by: EntityId,
    now: i64,
) -> Result<()> {
    let edit = Edited { edited: at(now), by: Some(principal_ref(by)) };
    match graph.component_of::<EditedView>(placement).await? {
        Some(_) => {
            let m = trx.edit_part::<Edited>(placement).await?;
            m.edited()?.set(&edit.edited)?;
            m.by()?.set(&edit.by)?;
        }
        None => trx.add(record, &edit).await?,
    }
    Ok(())
}

/// `text` trimmed, when it says anything.
fn given(text: Option<&str>) -> Option<&str> {
    text.map(str::trim).filter(|t| !t.is_empty())
}

/// The comment on the intention `intention` that says what `by` did, `said`, a paragraph each,
/// then `note`, read as a message's text is, so that what it names is named and told; joined to
/// the intention by a `concerns` relation, and naming the principals the act took the intention
/// off, `taken_off`. Prepared before the act's transaction, so that a note that names nothing
/// refuses the act before anything is written.
async fn prepare_comment(
    graph: &ProjectGraph,
    by: EntityId,
    intention: EntityId,
    said: &[String],
    note: Option<&str>,
    taken_off: &[EntityId],
) -> Result<Post> {
    let on = MessageContext { taken_off: taken_off.to_vec(), ..Default::default() };
    let added = Post::prepare(graph, by, given(note).unwrap_or_default(), MessagePriority::Next, on).await?;
    Ok(added.prefaced(&said.join("\n\n")).concerning(intention))
}
