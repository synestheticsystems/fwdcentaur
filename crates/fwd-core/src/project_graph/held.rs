//! Whether the node holds any record of a component, which a read that selects by one of the
//! component's properties asks first where there may be none: made on such a store, it would load
//! every record the store holds. The store's engine reads a selection that names a property of a
//! component from the component's table where the table has a column for the property; where it has
//! none, it loads all the store's records in one statement and filters them itself
//! (ankurah-storage-sqlite, `Query::prepare` and `load_states`), which on a store of tens of
//! thousands of records costs the whole store at each read, and past SQLite's 32,766 values in one
//! statement fails outright. The table, with a column for each property a record holds, comes with
//! the component's first record. A selection that names no property tells whether there is one
//! without loading the store.

use ankurah::ankql::ast::{Parsed, Predicate, Selection};
use ankurah::component::Projection;
use ankurah::error::RetrievalError;
use ankurah::Context;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// Whether the node is known to hold a record of one component, in any project, shared by a graph
/// and every graph made from it ([`super::ProjectGraph::graph_of_project`], `graph_of`), so that the
/// store is asked only until it answers yes. A yes is kept, since a store that holds a record always
/// will: Ankurah keeps no way to delete one. A no is not, since the first record may be written at
/// any moment.
#[derive(Clone, Default)]
pub(super) struct KnownHeld(Arc<AtomicBool>);

impl KnownHeld {
    /// Whether the node holds a record of `C`, the component this knows of: yes without asking once
    /// the store has said so, and until then read by a selection that names no property, which the
    /// store's engine answers loading one record at most: at once where the component has no table,
    /// and where it has one by walking the store's index of ids to the first of the component's
    /// records. Askers that overlap before the first yes each ask: the question is small, and none
    /// waits for another's.
    pub(super) async fn ask<C: Projection>(&self, ctx: &Context) -> Result<bool, RetrievalError> {
        let KnownHeld(known) = self;
        if known.load(Ordering::Relaxed) {
            return Ok(true);
        }
        let any: Selection<Parsed> = Selection { predicate: Predicate::True, order_by: None, limit: Some(1) };
        let held = !ctx.fetch::<C>(any).await?.is_empty();
        if held {
            known.store(true, Ordering::Relaxed);
        }
        Ok(held)
    }
}
