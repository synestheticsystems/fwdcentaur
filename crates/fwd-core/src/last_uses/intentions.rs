//! The last work on each intention assigned to a session's own thread, one that has ended among them.

use super::{id_read, of_a_migration, stands, Found, Thing, Use, Users};
use crate::fading::{HeldKind, UseKind};
use crate::intentions::{outcome, Outcome};
use crate::messages::{self, MessageParts};
use crate::model::{PlacementView, RelationKind};
use crate::ops::MessageContext;
use crate::project_graph::{Followed, ProjectGraph};
use crate::session_view::held_by_own_thread;
use crate::working_set::Holding;
use ankurah::property::{PropertyAccessError, PropertyError};
use ankurah::EntityId;
use ankurah_commons::records::{ClosedView, EditedView};
use anyhow::Result;
use std::collections::{BTreeMap, BTreeSet};

/// Adds the intentions assigned to the principals of the session's own thread among `holdings`. Work on one is
/// its assignment, a rewording, and a comment on it, but not the comment that says it was withdrawn or taken
/// off somebody, since letting go of a thing is no use of it.
pub(super) async fn add(graph: &ProjectGraph, users: &Users, holdings: &[Holding], found: &mut Found) -> Result<()> {
    let (mut intentions, mut withdrawn) = (BTreeSet::new(), BTreeMap::new());
    for held in held_by_own_thread(graph, holdings).await? {
        let id = held.record();
        found.insert(id, Thing::not_read(HeldKind::Intention));
        let Followed::Held { found: (placement, (_, title, ..)), .. } = &held.followed else { continue };
        let closed = graph.component_of::<ClosedView>(placement).await?;
        let Ok(title) = title.title() else { continue };
        let mut thing = Thing::read(HeldKind::Intention, title);
        thing.add(UseKind::Work, Some(held.assigned.map_or(Use::NotRead, Use::At)));
        match graph.component_of::<EditedView>(placement).await?.as_ref().map(messages::last_edit) {
            Some(Ok((at, Some(editor)))) => thing.add(UseKind::Work, users.use_by(Some(editor), Some(at))),
            Some(Err(_)) => thing.add(UseKind::Work, Some(Use::NotRead)),
            // An edit that names nobody is nobody's use: no editor is guessed.
            Some(Ok((_, None))) | None => {}
        }
        match withdrawal(closed.as_ref()) {
            Ok(ended) => withdrawn.extend(ended.map(|ended| (id, ended))),
            // Which of its comments, if any, says that it was withdrawn cannot be told, nor so which are uses.
            Err(_) => thing.add(UseKind::Work, Some(Use::NotRead)),
        }
        found.insert(id, thing);
        intentions.insert(id);
    }
    for (intention, comments) in comments_on(graph, users, &intentions, found).await? {
        let saying_so = withdrawn.get(&intention).and_then(|ended| ended.said_by(&comments));
        let Some(thing) = found.get_mut(&intention) else { continue };
        for (comment, (by, at)) in comments {
            if Some(comment) != saying_so {
                thing.add(UseKind::Work, users.use_by(Some(by), Some(at)));
            }
        }
    }
    Ok(())
}

/// Who withdrew an intention, and when.
struct Withdrawal {
    by: EntityId,
    at: i64,
}

/// The comments on one intention, each with who wrote it and when, by its id.
type Comments = BTreeMap<EntityId, (EntityId, i64)>;

impl Withdrawal {
    /// The comment among `comments` that says it, which is written with it and names nothing that tells it
    /// from another (`intentions::withdraw`): the first that its writer made from that moment on.
    fn said_by(&self, comments: &Comments) -> Option<EntityId> {
        let since = comments.iter().filter(|(_, (by, at))| *by == self.by && *at >= self.at);
        since.min_by_key(|(_, (_, at))| *at).map(|(comment, _)| *comment)
    }
}

/// The withdrawal that the `Closed` of an intention, `closed`, keeps, where it was withdrawn and is so still.
fn withdrawal(closed: Option<&ClosedView>) -> Result<Option<Withdrawal>, PropertyAccessError> {
    let (Some(closed), Some(Outcome::Withdrawn)) = (closed, outcome(closed)?) else { return Ok(None) };
    let by = closed.by()?.map(|by| by.id().map_err(PropertyError::from)).transpose()?;
    Ok(by.zip(closed.closed()?).map(|(by, at)| Withdrawal { by, at: at.unix_millis() }))
}

/// The comments on each of `intentions` that may be a use in the session, but for those that say whom it was
/// taken off. An intention in `found` is marked as not read where one of them does not read, or what ties it
/// to the intention.
async fn comments_on(
    graph: &ProjectGraph,
    users: &Users,
    intentions: &BTreeSet<EntityId>,
    found: &mut Found,
) -> Result<BTreeMap<EntityId, Comments>> {
    let mut on: Vec<(EntityId, EntityId)> = Vec::new();
    for r in graph.relations_to_any(intentions, RelationKind::Concerns).await? {
        let stands = stands(&r, RelationKind::Concerns);
        if stands == Some(false) || !users.may_use(id_read(r.created_by().map(|by| by.id()))) {
            continue;
        }
        let intention = r.to_id()?;
        match (stands, r.from_id()) {
            (Some(true), Ok(comment)) => on.push((comment, intention)),
            _ => may_be_used(found, intention),
        }
    }
    let mut read = BTreeMap::new();
    let ids = on.iter().map(|(comment, _)| *comment).collect();
    for comment in graph.records_with_ids::<(PlacementView, MessageParts)>(&ids).await? {
        read.insert(comment.0.id(), comment);
    }
    let mut comments: BTreeMap<EntityId, Comments> = BTreeMap::new();
    for (id, intention) in on {
        let said = match read.get(&id) {
            Some(comment) if of_a_migration(graph, &comment.0).await? => continue,
            Some(comment) => said(comment).ok(),
            None => None,
        };
        match said {
            Some(Said { taking_off: true, .. }) => {}
            Some(Said { by, at, .. }) => drop(comments.entry(intention).or_default().insert(id, (by, at))),
            None => may_be_used(found, intention),
        }
    }
    Ok(comments)
}

/// Marks `intention` in `found` as one with a comment that may be a use of it and does not say so.
fn may_be_used(found: &mut Found, intention: EntityId) {
    if let Some(thing) = found.get_mut(&intention) {
        thing.add(UseKind::Work, Some(Use::NotRead));
    }
}

/// What a comment says of itself.
struct Said {
    by: EntityId,
    at: i64,
    /// Whether it says that the intention was taken off somebody.
    taking_off: bool,
}

fn said(comment: &(PlacementView, MessageParts)) -> Result<Said> {
    let (_, (_, written, _)) = comment;
    let taking_off = !MessageContext::from_view(comment)?.taken_off.is_empty();
    Ok(Said { by: written.by()?.id()?, at: messages::written_at(written)?, taking_off })
}
