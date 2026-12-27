//! The events of a store given to a new node in the order in which Ankurah's own tool replays them, for the states
//! that they give.

use std::borrow::Borrow;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, BinaryHeap};
use std::sync::Arc;

use ankurah::core::error::MutationError;
use ankurah::core::storage::StorageEngine;
use ankurah::proto::{Attested, EntityState, Event, EventId};
use ankurah::{EntityId, Node, PermissiveAgent};
use ankurah_storage_sqlite::SqliteStorageEngine;

use super::{is_definition, NewStoreError};
use crate::stop::Stop;

pub(super) struct Replay {
    engine: Arc<SqliteStorageEngine>,
    node: Node<SqliteStorageEngine, PermissiveAgent>,
}

impl Replay {
    /// In memory, so that no second copy of what the records hold comes to be on the disk.
    pub async fn new() -> Result<Self, NewStoreError> {
        let engine = SqliteStorageEngine::open_in_memory().await;
        let engine = Arc::new(engine.map_err(|error| NewStoreError::Replay(error.into()))?);
        let node = Node::new_durable(engine.clone(), PermissiveAgent::new());
        node.wait_ready().await.map_err(|error| NewStoreError::Replay(error.into()))?;
        Ok(Self { engine, node })
    }

    /// Gives the node `events`, which are all of those of `record`, and answers with the state that it then has.
    pub async fn state_after(
        &self,
        record: EntityId,
        events: &BTreeMap<EventId, impl Borrow<Event>>,
    ) -> Result<Attested<EntityState>, Box<MutationError>> {
        let events: Vec<_> =
            in_replay_order(events).into_iter().map(|event| Attested::opt(event.clone(), None)).collect();
        self.node.import_events(&events).await?;
        Ok(self.engine.get_state(record).await.map_err(MutationError::from)?)
    }
}

pub(super) fn by_id<'a>(events: &[&'a Event]) -> BTreeMap<EventId, &'a Event> {
    events.iter().map(|event| (event.id(), *event)).collect()
}

/// What a replay gives for each record whose events `of_each_record`, which has those of definitions first, has in
/// another order than the replay.
pub(super) async fn states_where_the_order_is_another(
    of_each_record: &[Vec<&Event>],
    stop: Stop<'_>,
) -> Result<BTreeMap<EntityId, Attested<EntityState>>, NewStoreError> {
    let is_in_another = |events: &&Vec<&Event>| in_replay_order(&by_id(events)) != **events;
    let in_another: BTreeSet<EntityId> =
        of_each_record.iter().filter(is_in_another).map(|events| events[0].entity_id).collect();
    let mut states = BTreeMap::new();
    if in_another.is_empty() {
        return Ok(states);
    }
    let replay = Replay::new().await?;
    for events in of_each_record {
        let record = events[0].entity_id;
        let is_asked_for = in_another.contains(&record);
        // The engine waits a while for the name of a table or a column whose definition it was not given yet.
        if is_asked_for || is_definition(events[0]) {
            stop.look()?;
            let state = replay.state_after(record, &by_id(events)).await;
            let state = state.map_err(|error| NewStoreError::NotReplayed { record, error })?;
            if is_asked_for {
                states.insert(record, state);
            }
        }
    }
    Ok(states)
}

/// Each event after its parents, and of several that can come next the one of the least id. Ankurah's own tool
/// replays a store in this order. In another one a text can come out in other bytes, where two events that do not
/// know of each other changed it.
fn in_replay_order<E: Borrow<Event>>(events: &BTreeMap<EventId, E>) -> Vec<&Event> {
    let mut children: BTreeMap<&EventId, Vec<&EventId>> = BTreeMap::new();
    let mut waits_for: BTreeMap<&EventId, usize> = BTreeMap::new();
    for (id, event) in events {
        let event = event.borrow();
        waits_for.insert(id, event.parent.len());
        event.parent.ids().for_each(|parent| children.entry(parent).or_default().push(id));
    }
    let mut free: BinaryHeap<_> =
        waits_for.iter().filter(|(_, parents)| **parents == 0).map(|(id, _)| Reverse(*id)).collect();
    let mut order = Vec::with_capacity(events.len());
    while let Some(Reverse(next)) = free.pop() {
        order.push(events[next].borrow());
        for child in children.remove(next).into_iter().flatten() {
            let parents = waits_for.get_mut(child).expect("each event has its count");
            *parents -= 1;
            if *parents == 0 {
                free.push(Reverse(child));
            }
        }
    }
    order
}

#[cfg(test)]
mod tests {
    use ankurah::proto::{AuthorId, Clock, EventBody, OperationSet};

    use super::*;

    /// Two branches of a record that neither knows of, each a chain, and an event that joins them.
    #[test]
    fn each_event_comes_after_its_parents_and_the_least_id_first_of_those_that_can() {
        let nothing = || OperationSet(vec![]);
        let creation = Event::genesis_from_parts([0; 32], 1, AuthorId::Unknown, nothing());
        let after = |parents: &[&Event], nonce: u8| Event {
            entity_id: creation.entity_id,
            parent: Clock::from_events(parents.iter().copied()),
            body: EventBody::Update {
                nonce: [nonce; 32],
                timestamp: 1,
                author: AuthorId::Unknown,
                operations: nothing(),
            },
        };
        let chain = |first: u8| {
            let mut chain = vec![after(&[&creation], first)];
            (first + 1..first + 8).for_each(|nonce| chain.push(after(&[&chain[chain.len() - 1]], nonce)));
            chain
        };
        let branches = [chain(1), chain(11)];
        let joining = after(&branches.each_ref().map(|chain| &chain[7]), 21);
        let events = branches.concat().into_iter().chain([creation.clone(), joining]);
        let events: BTreeMap<EventId, Event> = events.map(|event| (event.id(), event)).collect();

        let mut left = events.clone();
        for event in in_replay_order(&events) {
            let can_come = |event: &Event| event.parent.ids().all(|parent| !left.contains_key(parent));
            let least = left.iter().find(|(_, event)| can_come(event)).map(|(id, _)| id.clone());
            assert_eq!(Some(event.id()), least);
            left.remove(&event.id());
        }
        assert!(left.is_empty());
        let generations = in_replay_order(&events).into_iter().map(Event::generation);
        assert!(!generations.is_sorted(), "the order of the generations is not the one asked for");
    }
}
