//! Every record of a store, by which a test holds that what it ran changed none: what the suites on what a
//! session holds (fading.rs) and on the tools an MCP endpoint marks read-only (mcp.rs, src/mcp/person.rs)
//! share.

// A suite reads the store with its active hours or without them.
#![allow(dead_code)]

use rusqlite::{Connection, Result};
use std::collections::BTreeMap;

/// Records by their ids, each with its head, the ids of the last events it came from, and its state, so that a
/// change of any component of any record shows.
pub type Records = BTreeMap<String, (String, Vec<u8>)>;

/// Every record of `store` but those by which it knows its components: Ankurah writes them where a component is
/// first named in the store, by a read too, and they hold nothing of a project.
pub fn records(store: &Connection) -> Result<Records> {
    records_but(store, "")
}

/// What [`records`] gives but for the active hours, in a store where a session has had one.
pub fn records_but_active_hours(store: &Connection) -> Result<Records> {
    records_but(store, r#"UNION SELECT "id" FROM "activehour""#)
}

fn records_but(store: &Connection, and_these: &str) -> Result<Records> {
    let mut read = store.prepare(&format!(
        r#"SELECT "id", "head", "state_buffer" FROM "_ankurah_entity" WHERE "id" NOT IN (
            SELECT "id" FROM "_ankurah_model" UNION SELECT "id" FROM "_ankurah_property"
            UNION SELECT "id" FROM "_ankurah_model_property" {and_these})"#
    ))?;
    let rows = read.query_map([], |row| Ok((row.get(0)?, (row.get(1)?, row.get(2)?))))?;
    rows.collect()
}

/// The ids of the records that were changed, taken away or made between `before` and `after`.
pub fn differing<'a>(before: &'a Records, after: &'a Records) -> Vec<&'a str> {
    let changed = before.iter().filter(|(id, was)| after.get(*id) != Some(was)).map(|(id, _)| id);
    let made = after.keys().filter(|id| !before.contains_key(*id));
    changed.chain(made).map(String::as_str).collect()
}
