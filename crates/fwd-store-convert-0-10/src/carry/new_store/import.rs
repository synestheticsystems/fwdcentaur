//! The writing itself, through Ankurah's node.

use std::path::Path;
use std::sync::Arc;

use ankurah::policy::DEFAULT_CONTEXT;
use ankurah::proto::{Attested, Event, Membership};
use ankurah::{ComponentId, Node, PermissiveAgent};
use ankurah_storage_sqlite::SqliteStorageEngine;

use super::row_order::RowOrder;
use super::{open, MintedComponent, NewStoreError};
use crate::carry::translation::{CarriedRecord, Translation};

/// The definitions come before every other record, those of `components` first of all: the engine names a
/// component's table and its columns by what the catalog holds at their first use, and by an id for good where
/// that is nothing.
pub(super) async fn import(
    path: &Path,
    components: &[MintedComponent],
    translation: &Translation,
    row_order: &RowOrder,
) -> Result<(), NewStoreError> {
    let node = Node::new_durable(Arc::new(open(path).await?), PermissiveAgent::new());
    let context = node.context_async(DEFAULT_CONTEXT).await?;
    for component in components {
        component.install(&context).await?;
    }

    let (definitions, others): (Vec<_>, Vec<_>) = translation.records.iter().partition(|record| is_definition(record));
    for record in definitions.into_iter().chain(others) {
        write(&node, record, record.events.iter().map(|event| &event.new)).await?;
    }
    // An event that the store holds already changes nothing, and the record's rows are written anew.
    for nth in &row_order.records {
        let record = &translation.records[*nth];
        write(&node, record, [creation(record)]).await?;
    }
    Ok(())
}

/// Writes events of one record, parents before children, in a transaction of their own: the records of one
/// transaction are written in the order of their ids.
async fn write(
    node: &Node<SqliteStorageEngine, PermissiveAgent>,
    record: &CarriedRecord,
    events: impl IntoIterator<Item = &Event>,
) -> Result<(), NewStoreError> {
    let events: Vec<Attested<Event>> = events.into_iter().map(|event| Attested::opt(event.clone(), None)).collect();
    node.import_events(&events)
        .await
        .map_err(|error| NewStoreError::Import { record: record.old, error: Box::new(error) })
}

fn creation(record: &CarriedRecord) -> &Event {
    &record.events[0].new
}

/// Whether the record is one of the catalog's.
fn is_definition(record: &CarriedRecord) -> bool {
    let mut components = creation(record).operations().memberships();
    components.any(|Membership::Add(component)| matches!(component, ComponentId::System(_)))
}
