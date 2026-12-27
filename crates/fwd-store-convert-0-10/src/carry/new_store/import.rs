//! The writing itself, through Ankurah's node and, for the order of the rows, through its storage engine.

use std::path::Path;
use std::sync::Arc;

use ankurah::core::error::MutationError;
use ankurah::core::storage::{StorageEngine, StorageTransaction};
use ankurah::policy::DEFAULT_CONTEXT;
use ankurah::proto::{Attested, Event, Membership};
use ankurah::{ComponentId, Node, PermissiveAgent};
use ankurah_storage_sqlite::SqliteStorageEngine;

use super::{open, Contents, NewStoreError};
use crate::carry::translation::CarriedRecord;
use crate::stop::Stop;

/// How many records whose order is nobody's concern are written in one transaction.
const AT_A_TIME: usize = 500;

/// The definitions come before every other record, those of `components` first of all: the engine names a
/// component's table and its columns by what the catalog holds at their first use, and by an id for good where
/// that is nothing.
pub(super) async fn import(path: &Path, contents: &Contents<'_>, stop: Stop<'_>) -> Result<(), NewStoreError> {
    let Contents { components, translation, added, row_order, .. } = contents;
    let engine = Arc::new(open(path).await?);
    let node = Node::new_durable(engine.clone(), PermissiveAgent::new());
    let context = node.context_async(DEFAULT_CONTEXT).await?;
    let writer = Writer { engine, node, stop };
    for component in *components {
        component.install(&context).await?;
    }

    let (definitions, others): (Vec<_>, Vec<_>) = translation.records.iter().partition(|record| is_definition(record));
    for record in definitions {
        writer.carried(record, added.events_of(record)).await?;
    }
    for creation in &added.definitions {
        writer.added(std::slice::from_ref(creation)).await?;
    }
    for record in others {
        writer.carried(record, added.events_of(record)).await?;
    }
    for nth in &row_order.records {
        writer.rows_anew(&translation.records[*nth]).await?;
    }
    for creation in &added.in_order {
        writer.added(std::slice::from_ref(creation)).await?;
    }
    for creations in added.in_any_order.chunks(AT_A_TIME) {
        writer.added(creations).await?;
    }
    Ok(())
}

struct Writer<'a> {
    engine: Arc<SqliteStorageEngine>,
    node: Node<SqliteStorageEngine, PermissiveAgent>,
    stop: Stop<'a>,
}

impl Writer<'_> {
    /// Writes events of one record, parents before children.
    async fn carried(
        &self,
        record: &CarriedRecord,
        events: impl IntoIterator<Item = &Event>,
    ) -> Result<(), NewStoreError> {
        self.stop.look()?;
        let imported = self.in_one_transaction(events).await;
        imported.map_err(|error| NewStoreError::Import { record: record.old, error })
    }

    /// Writes the rows of `record` anew, so that they come to stand after all others, and its state as the
    /// store holds it. An event that is imported a second time writes them too, but has the node decode the
    /// state and encode it: that gives the same texts and not always the same bytes, since yrs lists the
    /// writers of what is deleted in the order in which it met them.
    async fn rows_anew(&self, record: &CarriedRecord) -> Result<(), NewStoreError> {
        self.stop.look()?;
        let written = async {
            let state = self.engine.get_state(record.new).await?;
            let mut transaction = self.engine.transaction();
            transaction.set_state(&state.payload.state.head, &state).await?;
            transaction.commit().await?.committed()
        };
        let written = written.await.map_err(Box::new);
        written.map(|_| ()).map_err(|error| NewStoreError::Rows { record: record.old, error })
    }

    /// Writes records that have a creation event and no other.
    async fn added(&self, creations: &[Event]) -> Result<(), NewStoreError> {
        self.stop.look()?;
        self.in_one_transaction(creations).await.map_err(|error| NewStoreError::ImportAdded {
            first: creations[0].entity_id,
            records: creations.len(),
            error,
        })
    }

    /// The records of one transaction are written in the order of their ids.
    async fn in_one_transaction(&self, events: impl IntoIterator<Item = &Event>) -> Result<(), Box<MutationError>> {
        let events: Vec<Attested<Event>> = events.into_iter().map(|event| Attested::opt(event.clone(), None)).collect();
        self.node.import_events(&events).await.map_err(Box::new)
    }
}

/// Whether the record is one of the catalog's.
fn is_definition(record: &CarriedRecord) -> bool {
    let mut components = record.events[0].new.operations().memberships();
    components.any(|Membership::Add(component)| matches!(component, ComponentId::System(_)))
}
