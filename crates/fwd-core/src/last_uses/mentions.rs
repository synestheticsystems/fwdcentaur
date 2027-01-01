//! The last mention of each thing that a session holds: a `mention` relation to it, which says who named it
//! and when by itself, whether a message names it or the words of a touch do. What names many things lists
//! them, and mentions none (`fading::is_inventory`).

use super::{id_read, Found, Use, Users};
use crate::fading::{is_inventory, UseKind};
use crate::messages::MessageParts;
use crate::model::{MemoryView, PlacementView, RelationKind, RelationView, TaskView};
use crate::ops::MessageContext;
use crate::project_graph::ProjectGraph;
use crate::rules;
use ankurah::property::PropertyAccessError;
use ankurah::EntityId;
use ankurah_commons::cognition::IntentionView;
use anyhow::Result;
use std::collections::{BTreeMap, BTreeSet};

/// Adds the last mention of each thing of `found`.
pub(super) async fn add(graph: &ProjectGraph, users: &Users, found: &mut Found) -> Result<()> {
    let held = found.keys().copied().collect();
    let mut mentions = Vec::new();
    for r in graph.relations_to_any(&held, RelationKind::Mention).await? {
        let made = users.use_by(id_read(r.created_by().map(|by| by.id())), r.created().ok());
        let (Some(made), Some(stands)) = (made, standing(&r)) else { continue };
        let (from, made) = match (r.from_id(), stands) {
            (Ok(from), Ok(())) => (Some(from), made),
            (from, _) => (from.ok(), Use::NotRead),
        };
        mentions.push((from, r.to_id()?, made));
    }
    let naming = mentions.iter().filter_map(|(from, ..)| *from).collect();
    let named = named_by(graph, &naming, &held).await?;
    for (from, to, made) in mentions {
        let Some(thing) = found.get_mut(&to) else { continue };
        match from.and_then(|from| named.get(&from)).map_or(Some(false), Named::is_inventory) {
            Some(true) => {}
            Some(false) => thing.add(UseKind::Mention, Some(made)),
            None => thing.add(UseKind::Mention, Some(Use::NotRead)),
        }
    }
    Ok(())
}

/// Whether the text that the mention `r` was written for names its end still: none where it does not, and an
/// error where that does not read.
fn standing(r: &RelationView) -> Option<Result<(), PropertyAccessError>> {
    match r.status() {
        Ok(status) => rules::holds(RelationKind::Mention, status).then_some(Ok(())),
        Err(unread) => Some(Err(unread)),
    }
}

/// The distinct things that one message, or the words of one touch, names.
#[derive(Default)]
struct Named {
    /// Tasks, questions, intentions and memories.
    counted: BTreeSet<EntityId>,
    /// What may be one of them, where the mention or the thing does not say.
    unsure: BTreeSet<EntityId>,
}

impl Named {
    /// Whether they are an inventory; none where that rests on what is not sure.
    fn is_inventory(&self) -> Option<bool> {
        let at_most = is_inventory(self.counted.union(&self.unsure).count());
        (is_inventory(self.counted.len()) == at_most).then_some(at_most)
    }
}

/// What each of `naming` names. What a thing is is read only for those that name enough to be an inventory
/// whatever it is, and not for the things of `held`, which are known.
async fn named_by(
    graph: &ProjectGraph,
    naming: &BTreeSet<EntityId>,
    held: &BTreeSet<EntityId>,
) -> Result<BTreeMap<EntityId, Named>> {
    let mut named: BTreeMap<EntityId, Named> = BTreeMap::new();
    for r in graph.relations_from_any(naming, RelationKind::Mention).await? {
        let names = named.entry(r.from_id()?).or_default();
        match standing(&r) {
            Some(Ok(())) => drop(names.counted.insert(r.to_id()?)),
            Some(Err(_)) => drop(names.unsure.insert(r.to_id()?)),
            None => {}
        }
    }
    named.retain(|_, names| names.is_inventory() != Some(false));
    let every = named.values().flat_map(|names| names.counted.iter().chain(&names.unsure)).copied();
    let kinds = Kinds::of(graph, held, &every.filter(|id| !held.contains(id)).collect()).await?;
    for names in named.values_mut() {
        names.unsure.extend(names.counted.intersection(&kinds.unsure));
        names.unsure.retain(|id| kinds.counted.contains(id) || kinds.unsure.contains(id));
        names.counted.retain(|id| kinds.counted.contains(id));
    }
    Ok(named)
}

/// Which of several records are tasks, questions, intentions or memories, whichever project each is in. A
/// person, a ruling, a scope, a highlight and a message that asks nothing are none.
struct Kinds {
    counted: BTreeSet<EntityId>,
    /// The messages that do not say whether they ask anything.
    unsure: BTreeSet<EntityId>,
}

impl Kinds {
    /// Those among `held`, which are known to be, and `others`, read by their ids once for each kind.
    async fn of(graph: &ProjectGraph, held: &BTreeSet<EntityId>, others: &BTreeSet<EntityId>) -> Result<Kinds> {
        let (mut counted, mut unsure) = (held.clone(), BTreeSet::new());
        counted.extend(graph.records_with_ids::<TaskView>(others).await?.iter().map(|task| task.id()));
        let intentions = graph.records_with_ids::<(PlacementView, IntentionView)>(others).await?;
        counted.extend(intentions.iter().map(|(placement, _)| placement.id()));
        let memories = graph.records_with_ids::<(PlacementView, MemoryView)>(others).await?;
        counted.extend(memories.iter().map(|(placement, _)| placement.id()));
        for message in graph.records_with_ids::<(PlacementView, MessageParts)>(others).await? {
            match MessageContext::from_view(&message) {
                Ok(context) if context.asks_someone() => drop(counted.insert(message.0.id())),
                Ok(_) => {}
                Err(_) => drop(unsure.insert(message.0.id())),
            }
        }
        Ok(Kinds { counted, unsure })
    }
}
