//! The writing itself, through Ankurah's node.

use std::path::Path;
use std::sync::Arc;

use ankurah::core::error::MutationError;
use ankurah::policy::DEFAULT_CONTEXT;
use ankurah::proto::{Attested, Event, Membership};
use ankurah::{ComponentId, Node, PermissiveAgent};
use ankurah_storage_sqlite::SqliteStorageEngine;

use super::{open, Contents, NewStoreError};
use crate::carry::translation::CarriedRecord;

/// How many records whose order is nobody's concern are written in one transaction.
const AT_A_TIME: usize = 500;

/// The definitions come before every other record, those of `components` first of all: the engine names a
/// component's table and its columns by what the catalog holds at their first use, and by an id for good where
/// that is nothing.
pub(super) async fn import(path: &Path, contents: &Contents<'_>) -> Result<(), NewStoreError> {
    let Contents { components, translation, added, row_order, .. } = contents;
    let node = Node::new_durable(Arc::new(open(path).await?), PermissiveAgent::new());
    let context = node.context_async(DEFAULT_CONTEXT).await?;
    for component in *components {
        component.install(&context).await?;
    }

    let (definitions, others): (Vec<_>, Vec<_>) = translation.records.iter().partition(|record| is_definition(record));
    for record in definitions {
        write_carried(&node, record, added.events_of(record)).await?;
    }
    for creation in &added.definitions {
        write_added(&node, std::slice::from_ref(creation)).await?;
    }
    for record in others {
        write_carried(&node, record, added.events_of(record)).await?;
    }
    // An event that the store holds already changes nothing, and the record's rows are written anew.
    for nth in &row_order.records {
        let record = &translation.records[*nth];
        write_carried(&node, record, [creation(record)]).await?;
    }
    for creation in &added.in_order {
        write_added(&node, std::slice::from_ref(creation)).await?;
    }
    for creations in added.in_any_order.chunks(AT_A_TIME) {
        write_added(&node, creations).await?;
    }
    Ok(())
}

type DurableNode = Node<SqliteStorageEngine, PermissiveAgent>;

/// Writes events of one record, parents before children.
async fn write_carried(
    node: &DurableNode,
    record: &CarriedRecord,
    events: impl IntoIterator<Item = &Event>,
) -> Result<(), NewStoreError> {
    in_one_transaction(node, events).await.map_err(|error| NewStoreError::Import { record: record.old, error })
}

/// Writes records that have a creation event and no other.
async fn write_added(node: &DurableNode, creations: &[Event]) -> Result<(), NewStoreError> {
    in_one_transaction(node, creations).await.map_err(|error| NewStoreError::ImportAdded {
        first: creations[0].entity_id,
        records: creations.len(),
        error,
    })
}

/// The records of one transaction are written in the order of their ids.
async fn in_one_transaction(
    node: &DurableNode,
    events: impl IntoIterator<Item = &Event>,
) -> Result<(), Box<MutationError>> {
    let events: Vec<Attested<Event>> = events.into_iter().map(|event| Attested::opt(event.clone(), None)).collect();
    node.import_events(&events).await.map_err(Box::new)
}

fn creation(record: &CarriedRecord) -> &Event {
    &record.events[0].new
}

/// Whether the record is one of the catalog's.
fn is_definition(record: &CarriedRecord) -> bool {
    let mut components = creation(record).operations().memberships();
    components.any(|Membership::Add(component)| matches!(component, ComponentId::System(_)))
}
