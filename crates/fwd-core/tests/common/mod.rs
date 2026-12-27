//! What the suites that read a store too large to read whole share (session_key/,
//! session_view/, project_graph.rs): a store in memory whose cap on the values one statement takes
//! a test lowers below the records the store holds, so that a read that loads every record of the
//! store in one statement fails on a store of a few hundred records as it fails on one of tens of
//! thousands, which holds more than SQLite's 32,766.

use ankurah_storage_sqlite::{SqliteConnectionManager, SqliteStorageEngine};
use anyhow::Result;
use rusqlite::limits::Limit;

/// SQLite's cap on the values one statement takes, as [`Cap::lower`] lowers it: below the records
/// the catalog of the components alone puts in a store.
pub const VALUES_PER_STATEMENT: i32 = 64;

/// What lowers the cap on a store's one connection.
pub struct Cap {
    pool: bb8::Pool<SqliteConnectionManager>,
}

/// A store in memory, and what lowers its cap once the test has made what the store holds before
/// it: records of the components the test reads, except the one the store is to hold none of, so that
/// their tables have the columns their reads name, as in a store in use.
pub async fn store_to_cap() -> Result<(SqliteStorageEngine, Cap)> {
    let store = SqliteStorageEngine::open_in_memory().await?;
    let pool = store.pool().clone();
    Ok((store, Cap { pool }))
}

impl Cap {
    /// Lowers the cap to [`VALUES_PER_STATEMENT`], and fails the test unless the store holds more
    /// records than that.
    pub async fn lower(self) -> Result<()> {
        let held = self
            .pool
            .get()
            .await?
            .with_connection(|c| {
                c.set_limit(Limit::SQLITE_LIMIT_VARIABLE_NUMBER, VALUES_PER_STATEMENT);
                Ok(c.query_row(r#"SELECT count(*) FROM "_ankurah_entity""#, [], |row| row.get::<_, i32>(0))?)
            })
            .await?;
        assert!(held > VALUES_PER_STATEMENT, "the store holds {held} records");
        Ok(())
    }
}
