//! Intention records: a statement of something wanted, a title and a description that belong to no
//! one (D229), built on the Commons' components. Each is one entity: `Intention`, which says that it
//! is one, with its `Title`, its `Description` and its `Created`, then `Edited` once reworded and
//! `Closed` once fulfilled or withdrawn, placed in a project by fwd's `Placement` (`project_graph`).
//! Whose words a description holds is a quotation beside it (`quotation`). A read hands out the views
//! of the components every intention carries with its placement, `(PlacementView, IntentionParts)`,
//! and the other components are read through `ProjectGraph::component_of`. An intention is assigned
//! to a principal, or to several, by an `assigned_to` relation for each, which lives with the
//! intention in its project (D218, D219). What is done to an intention that whoever works by it
//! must hear of, a response to it, its rewording, its end and its being taken off principals, is in
//! `acts`, each change written with a comment that says what it was.

mod acts;
mod quotation;

pub use acts::{fulfil, respond, reword, unassign_from, withdraw};
pub use quotation::{joined_to, quotation_of, speaker, whose_words, whose_words_among, Quoted};

use crate::model::{
    Placement, PlacementView, PrincipalKind, PrincipalView, RelationKind, RelationStatus, RelationView,
};
use crate::now_ms;
use crate::ops;
use crate::project_graph::{Followed, ProjectGraph};
use crate::rules;
use ankurah::component::Mutable;
use ankurah::property::{PropertyAccessError, PropertyError, Ref};
use ankurah::EntityId;
use ankurah_commons::cognition::{Intention, IntentionView};
use ankurah_commons::identity::Principal as CommonsPrincipal;
use ankurah_commons::property::Timestamp;
use ankurah_commons::records::{ClosedView, Created, CreatedView, Description, DescriptionView, Title, TitleView};
use anyhow::{bail, Result};
use serde_json::json;
use std::collections::HashSet;

/// The components every intention carries, which a read takes it by.
pub type IntentionParts = (IntentionView, TitleView, DescriptionView, CreatedView);

/// How an intention ended, as its `Closed.outcome` says. The Commons keep no status on an
/// intention: it is open until it is closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, strum::Display, strum::EnumString, strum::IntoStaticStr)]
#[strum(serialize_all = "snake_case")]
pub enum Outcome {
    Fulfilled,
    Withdrawn,
}

/// How the intention whose `Closed` is `closed` ended: none while it is open, which it is until a
/// closing gives `Closed` a time, and again once a reopening takes the time off. A closed intention
/// whose outcome is neither word cannot be read as one.
pub fn outcome(closed: Option<&ClosedView>) -> Result<Option<Outcome>, PropertyAccessError> {
    let Some(closed) = closed else { return Ok(None) };
    if closed.closed()?.is_none() {
        return Ok(None);
    }
    let word = closed.outcome()?.unwrap_or_default();
    match word.parse() {
        Ok(outcome) => Ok(Some(outcome)),
        Err(_) => Err(PropertyError::InvalidValue { value: word, ty: "an intention's outcome".into() }.into()),
    }
}

/// Where an intention stands, as fwd prints it: `open`, else how it ended.
pub fn status(outcome: Option<Outcome>) -> &'static str {
    outcome.map_or("open", Into::into)
}

/// The principal `id` as a component of the Commons refers to one (`Created.by`, `Edited.by`,
/// `Closed.by`, `Attribution.speaker`): the id names a fwd principal (`model::Principal`), which
/// does not carry the Commons' principal component yet.
pub(crate) fn principal_ref(id: EntityId) -> Ref<CommonsPrincipal> {
    Ref::new(id)
}

/// `millis` since the Unix epoch, as the Commons' components hold a moment.
fn at(millis: i64) -> Timestamp {
    Timestamp::from_unix_millis(millis)
}

/// The principal `said_by` names, with its kind, wherever in the node it is: whose words a write
/// records ([`rules::speaker_of`]).
async fn followed_principal(
    graph: &ProjectGraph,
    said_by: Option<EntityId>,
) -> Result<Option<(EntityId, PrincipalKind)>> {
    let Some(id) = said_by else { return Ok(None) };
    match graph.follow::<PrincipalView>(id).await? {
        Followed::Held { record, found, .. } => Ok(Some((record, found.kind()?))),
        Followed::NotHeld => bail!("--said-by names no principal the node holds: {}", id.to_base64()),
    }
}

/// Records an open intention titled `title` in the graph's project, written down by `by`, its
/// description `words` quoted as the words of the person `said_by` names, else as `by`'s own; the
/// views of the intention it made.
pub async fn create(
    graph: &ProjectGraph,
    by: EntityId,
    title: &str,
    words: String,
    said_by: Option<EntityId>,
) -> Result<(PlacementView, IntentionParts)> {
    let title = title.trim().to_string();
    if title.is_empty() {
        bail!("an intention's title cannot be blank");
    }
    let speaker = rules::speaker_of(by, followed_principal(graph, said_by).await?)?;
    let now = now_ms();
    let trx = graph.begin();
    let (placement, intention, title, description, created) = trx
        .create(&(
            Placement { project: trx.project() },
            Intention {},
            Title { title },
            Description { description: words.clone() },
            Created { created: at(now), by: principal_ref(by) },
        ))
        .await?;
    // Read through the transaction, the views follow the record once it is committed.
    let parts = (intention.read()?, title.read()?, description.read()?, created.read()?);
    let made = (placement.read()?, parts);
    quotation::quote_given(&trx, placement.id(), words, speaker, by, now).await?;
    trx.commit().await?;
    Ok(made)
}

/// Assigns the intention to the principal `to`, as `by` does: an accepted `assigned_to` relation
/// from the intention to the principal, made in the intention's project, where it lives,
/// whichever project the command runs in. One that holds already is the answer, so that assigning
/// twice keeps one. A principal assigns an intention to itself alone: nothing yet tells another
/// that an intention was assigned to it, as a task's assignee is told.
pub async fn assign(
    graph: &ProjectGraph,
    by: EntityId,
    (placement, _): &(PlacementView, IntentionParts),
    to: EntityId,
) -> Result<RelationView> {
    if to != by {
        bail!(
            "refused: an intention is assigned to whoever assigns it, since nothing yet tells another principal that one was assigned to them; leave out --to"
        );
    }
    let intention = placement.id();
    if let Some(holding) = assignments(graph, intention, to).await?.into_iter().next() {
        return Ok(holding);
    }
    let trx = graph.graph_of(placement)?.begin();
    let via = json!({"actor_id": by.to_base64()});
    let ends = (intention, to);
    let relation =
        ops::new_relation(trx.project(), by, RelationKind::AssignedTo, ends, RelationStatus::Accepted, via, None, None);
    // Read through the transaction, the view follows the relation once it is committed.
    let made = trx.create(&relation).await?.read()?;
    trx.commit().await?;
    Ok(made)
}

/// The accepted `assigned_to` relations from the intention `intention` to the principal `to`.
async fn assignments(graph: &ProjectGraph, intention: EntityId, to: EntityId) -> Result<Vec<RelationView>> {
    let mut holding = Vec::new();
    for r in graph.relations_from(intention, Some(RelationKind::AssignedTo)).await? {
        if r.to_id()? == to && rules::holds(RelationKind::AssignedTo, r.status()?) {
            holding.push(r);
        }
    }
    Ok(holding)
}

/// The principals the intention `intention` is assigned to, by its accepted `assigned_to`
/// relations, each once: those a comment on it reaches.
pub async fn holders(graph: &ProjectGraph, intention: EntityId) -> Result<Vec<EntityId>> {
    let mut holders = Vec::new();
    for r in graph.relations_from(intention, Some(RelationKind::AssignedTo)).await? {
        let holder = r.to_id()?;
        if rules::holds(RelationKind::AssignedTo, r.status()?) && !holders.contains(&holder) {
            holders.push(holder);
        }
    }
    Ok(holders)
}

/// An intention assigned to a principal: the id its `assigned_to` relation names, when it was
/// assigned, in milliseconds since the epoch, which is when the first such relation that holds was
/// made, and the intention followed wherever it is. For a relation that cannot be read, the
/// relation's own id, no time, and nothing followed.
#[derive(Debug)]
pub struct Assigned {
    pub id: EntityId,
    pub at: Option<i64>,
    pub intention: Followed<(PlacementView, IntentionParts)>,
}

/// The intentions assigned to `principal`, of any project: the intention each of its accepted
/// `assigned_to` relations names, by that id, followed wherever it is, the first assigned first,
/// and each once however many relations assign it. Those since fulfilled or withdrawn are among
/// them, so that whoever holds them can take them off. A relation whose status, time or
/// intention cannot be read comes after them, by its own id, as one that cannot be followed, so
/// that one unreadable value leaves the rest of the read standing.
pub async fn assigned_to(graph: &ProjectGraph, principal: EntityId) -> Result<Vec<Assigned>> {
    let (mut holding, mut unreadable) = (Vec::new(), Vec::new());
    for r in graph.relations_to(principal, Some(RelationKind::AssignedTo)).await? {
        let assignment = || -> Result<Option<(i64, EntityId)>, PropertyAccessError> {
            if !rules::holds(RelationKind::AssignedTo, r.status()?) {
                return Ok(None);
            }
            Ok(Some((r.created()?, r.from_id()?)))
        };
        match assignment() {
            Ok(Some((created, intention))) => holding.push((created, r.id(), intention)),
            Ok(None) => {}
            Err(_) => unreadable.push(r.id()),
        }
    }
    holding.sort();
    let mut listed = HashSet::new();
    let mut assigned = Vec::new();
    for (at, _, id) in holding {
        if listed.insert(id) {
            let intention = graph.follow::<(PlacementView, IntentionParts)>(id).await?;
            assigned.push(Assigned { id, at: Some(at), intention });
        }
    }
    let unread = |relation| Assigned { id: relation, at: None, intention: Followed::NotHeld };
    assigned.extend(unreadable.into_iter().map(unread));
    Ok(assigned)
}
