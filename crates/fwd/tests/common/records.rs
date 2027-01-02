//! Every record of a store, by which a test holds which of them what it ran wrote: what the suites on what a
//! session holds (fading.rs) and on the tools an MCP endpoint marks read-only (mcp.rs,
//! src/mcp/assistant/tests/marked_read_only.rs) share.

// A suite reads the store with its active hours or without them.
#![allow(dead_code)]

use rusqlite::{Connection, Result};
use std::collections::BTreeMap;

/// A record as the store holds it, so that a change of any component of it shows.
#[derive(Debug, PartialEq)]
pub struct Stored {
    /// The ids of the last events it came from.
    head: String,
    state: Vec<u8>,
    /// Whether it is one of the database's own: the definition of a component, of a property, or of the two
    /// together. Ankurah writes these where a component is first named in the store, by a read too.
    definition: bool,
}

/// Records by their ids.
pub type Records = BTreeMap<String, Stored>;

/// Every record of `store`, the database's own definitions among them.
pub fn records(store: &Connection) -> Result<Records> {
    let mut read = store.prepare(
        r#"SELECT "id", "head", "state_buffer",
            EXISTS (SELECT 1 FROM "_ankurah_model" AS "of" WHERE "of"."id" = "entity"."id")
            OR EXISTS (SELECT 1 FROM "_ankurah_property" AS "of" WHERE "of"."id" = "entity"."id")
            OR EXISTS (SELECT 1 FROM "_ankurah_model_property" AS "of" WHERE "of"."id" = "entity"."id")
        FROM "_ankurah_entity" AS "entity""#,
    )?;
    let rows = read.query_map([], |row| {
        Ok((row.get(0)?, Stored { head: row.get(1)?, state: row.get(2)?, definition: row.get(3)? }))
    })?;
    rows.collect()
}

/// What [`records`] gives but for the active hours, in a store where a session has had one.
pub fn records_but_active_hours(store: &Connection) -> Result<Records> {
    let mut all = records(store)?;
    let mut hours = store.prepare(r#"SELECT "id" FROM "activehour""#)?;
    for hour in hours.query_map([], |row| row.get::<_, String>(0))? {
        all.remove(&hour?);
    }
    Ok(all)
}

/// The ids of the records that were changed, taken away or made between `before` and `after`, but for a
/// definition of the database's own that was made between them: a change to one that stood before is among them.
pub fn differing<'a>(before: &'a Records, after: &'a Records) -> Vec<&'a str> {
    let changed = before.iter().filter(|(id, was)| after.get(*id) != Some(was)).map(|(id, _)| id);
    let made = after.iter().filter(|(id, is)| !is.definition && !before.contains_key(*id)).map(|(id, _)| id);
    changed.chain(made).map(String::as_str).collect()
}
