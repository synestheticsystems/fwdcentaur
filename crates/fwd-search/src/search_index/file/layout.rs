//! The search index's tables, and the version that says which build laid them out.
//!
//! The file is derived data, so a change of layout migrates nothing: a file laid out by an older
//! build is emptied and given this build's tables, and the next filling brings its rows back. One
//! laid out by a newer build is left as it is, or two builds in use on one machine would each empty
//! what the other filled.

use rusqlite::{Connection, Transaction};
use std::cmp::Ordering;

/// Marks a SQLite file as fwd's search index, in the header field SQLite keeps for an
/// application's mark (the bytes of `fwds`). Only a file that carries it is ever emptied, so
/// that a wrong path, the store's own among them, costs no one a file.
const APPLICATION_ID: i32 = 0x6677_6473;

/// This build's layout, kept in the header field SQLite leaves to an application for a version of
/// its own (`user_version`). The first is 1. A build counts it up when it changes a table below, and
/// when it changes what is written there for the same record or relation: what of a record is searched,
/// how a text is read for the decisions it names, what a kind of relation gives. Every version that is
/// held still matches then, so the rows would stand as the older build wrote them.
pub(super) const LAYOUT: i32 = 1;

/// How the full-text index cuts a text into words and a word to its stem. Whatever else reads a text for the
/// words of a query cuts it by the same rule, or it would not find what the search found.
pub(in crate::search_index) const TOKENIZER: &str = "porter unicode61";

fn tables() -> String {
    format!(
        "
-- A record that is searched: one row for each task, decision, question, comment, intention and
-- scope handed in. `n` is the row its words have in `words`. `version` is the one its caller
-- read it at, and `text_hash` the hash of the title and the body its words were made from: the
-- file keeps neither text.
CREATE TABLE record (
    n INTEGER PRIMARY KEY,
    id TEXT NOT NULL UNIQUE,
    kind TEXT NOT NULL,
    project TEXT NOT NULL,
    -- A decision's number in its project, by which a text names it; null for every other kind.
    number INTEGER,
    -- The record a message is on: its task, else its decision, else the message that opens its
    -- thread; null for a record that is on nothing.
    on_record TEXT,
    version BLOB NOT NULL,
    text_hash BLOB NOT NULL
);
CREATE INDEX record_project ON record (project);
CREATE INDEX record_on_record ON record (on_record) WHERE on_record IS NOT NULL;
CREATE INDEX record_decision_number ON record (project, number) WHERE number IS NOT NULL;

-- Which records hold which words: SQLite's full-text index over a title and a body, with English
-- stemming. It is contentless, so it gives back no text as it was written, and of the kind that lets
-- a row be replaced when a record's text changes. It does hold every word, by its stem and its
-- place, and those of a text that was replaced or taken out until SQLite merges them away.
CREATE VIRTUAL TABLE words USING fts5 (
    title, body, content = '', contentless_delete = 1, tokenize = '{TOKENIZER}'
);

-- One row: how many rows of `words` were rewritten or taken out since it was last filled, all of
-- which its own count of rows still holds.
CREATE TABLE words_drift (rows_gone INTEGER NOT NULL);
INSERT INTO words_drift (rows_gone) VALUES (0);

-- One row: whether a sweep has ended that handed in everything it read. Until one has, the file holds
-- what is there of a first filling, and no one can tell from it which records are missing.
CREATE TABLE first_filling (has_ended INTEGER NOT NULL);
INSERT INTO first_filling (has_ended) VALUES (0);

-- One row: which daemon keeps the file, by the id of its instance, and null until one has said so. How the
-- words stand is not written here: a row could go on saying that they are current when nobody can write it
-- any more. The daemon tells that itself.
CREATE TABLE keeper (instance_id TEXT);
INSERT INTO keeper (instance_id) VALUES (NULL);

-- What a record is attached to, one row for each field and each relation that says so. `relation`
-- is the relation that gives the tie, and null for a tie that a field of the record gives.
CREATE TABLE tie (
    record TEXT NOT NULL,
    thing TEXT NOT NULL,
    kind TEXT NOT NULL,
    relation TEXT
);
CREATE INDEX tie_record ON tie (record, thing, kind);
CREATE INDEX tie_thing ON tie (thing, record);
CREATE INDEX tie_relation ON tie (relation) WHERE relation IS NOT NULL;

-- The decisions a record's text names by their numbers. A number is a decision of the record's
-- own project, found when ties are read, so that the tie holds whichever of the two was handed in
-- first.
CREATE TABLE named_decision (
    record TEXT NOT NULL,
    number INTEGER NOT NULL,
    PRIMARY KEY (record, number)
) WITHOUT ROWID;
CREATE INDEX named_decision_number ON named_decision (number);

-- The records that replaced another: one row for each `supersedes` relation that holds, from the
-- newer to the older.
CREATE TABLE replacement (
    newer TEXT NOT NULL,
    older TEXT NOT NULL,
    relation TEXT PRIMARY KEY
) WITHOUT ROWID;
CREATE INDEX replacement_older ON replacement (older);

-- Each relation handed in of a kind that gives something, whether it holds or not, with the version
-- its caller read it at.
CREATE TABLE relation_seen (
    relation TEXT PRIMARY KEY,
    version BLOB NOT NULL
) WITHOUT ROWID;
"
    )
}

/// What a file holds when it is opened.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Found {
    /// Nothing: a new file.
    Nothing,
    /// A search index of this build's layout.
    ThisBuilds,
    /// A search index of an older layout, by its version.
    OlderBuilds(i32),
    /// A search index of a newer layout, by its version.
    NewerBuilds(i32),
    /// Tables that no build of fwd laid out as a search index.
    NotASearchIndex,
}

/// What the file holds. It is read in several steps, so its caller runs it in a transaction: another
/// process may be laying the file out meanwhile.
pub(super) fn found(conn: &Connection) -> rusqlite::Result<Found> {
    let application: i32 = conn.pragma_query_value(None, "application_id", |row| row.get(0))?;
    if application == APPLICATION_ID {
        let version: i32 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
        return Ok(match version.cmp(&LAYOUT) {
            Ordering::Less => Found::OlderBuilds(version),
            Ordering::Equal => Found::ThisBuilds,
            Ordering::Greater => Found::NewerBuilds(version),
        });
    }
    let holds_something: bool = conn.query_row("SELECT EXISTS (SELECT 1 FROM sqlite_schema)", [], |row| row.get(0))?;
    Ok(if application == 0 && !holds_something { Found::Nothing } else { Found::NotASearchIndex })
}

/// Gives a new file, or one of an older layout, this build's tables, and leaves any other as it is.
/// It says what the file held, which it asks for itself: what was found before this transaction
/// began may have been laid out and filled since.
pub(super) fn lay_out(tx: &Transaction<'_>) -> rusqlite::Result<Found> {
    let found = found(tx)?;
    if matches!(found, Found::Nothing | Found::OlderBuilds(_)) {
        empty(tx)?;
        tx.execute_batch(&tables())?;
        tx.pragma_update(None, "application_id", APPLICATION_ID)?;
        tx.pragma_update(None, "user_version", LAYOUT)?;
    }
    Ok(found)
}

/// Drops every table and view of the file. A virtual table goes first: it keeps its rows in
/// tables of its own, which go with it and cannot be dropped before it.
fn empty(conn: &Connection) -> rusqlite::Result<()> {
    for (kind, drop) in [("virtual", "TABLE"), ("view", "VIEW"), ("table", "TABLE")] {
        let names: Vec<String> = conn
            .prepare("SELECT name FROM pragma_table_list WHERE schema = 'main' AND type = ?1 AND name NOT LIKE 'sqlite~_%' ESCAPE '~'")?
            .query_map([kind], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        for name in names {
            conn.execute_batch(&format!("DROP {drop} \"{}\"", name.replace('"', "\"\"")))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::search_index::made_up::{self, Tested};
    use crate::search_index::{Keeper, SearchIndex};
    use crate::SearchIndexError;

    fn tables(conn: &Connection) -> rusqlite::Result<Vec<String>> {
        conn.prepare(
            "SELECT name FROM pragma_table_list WHERE schema = 'main' AND type IN ('table', 'virtual') AND name NOT LIKE 'sqlite~_%' ESCAPE '~' ORDER BY name",
        )?
        .query_map([], |row| row.get(0))?
        .collect()
    }

    #[test]
    fn a_new_file_gets_its_tables_and_its_layout_version() -> Tested {
        let folder = tempfile::tempdir()?;
        let index = SearchIndex::open(&folder.path().join("search.sqlite"))?;
        assert_eq!(
            tables(&index.conn)?,
            [
                "first_filling",
                "keeper",
                "named_decision",
                "record",
                "relation_seen",
                "replacement",
                "tie",
                "words",
                "words_drift"
            ]
        );
        assert_eq!(found(&index.conn)?, Found::ThisBuilds);
        let version: i32 = index.conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
        assert_eq!(version, LAYOUT);
        Ok(())
    }

    /// A search index over a new file, opened and not laid out.
    fn not_laid_out(folder: &tempfile::TempDir) -> rusqlite::Result<SearchIndex> {
        let path = folder.path().join("search.sqlite");
        Ok(SearchIndex { conn: Connection::open(&path)?, path, _only_filler: None })
    }

    #[test]
    fn a_file_that_is_laid_out_as_it_is_looked_at_is_not_taken_for_someone_elses() -> Tested {
        let folder = tempfile::tempdir()?;
        let mut index = not_laid_out(&folder)?;
        let mut another = made_up::another_connection(&index)?;
        // SQLite may refuse it while the file is read, which is as well, and the test does not wait
        // for that.
        another.busy_timeout(std::time::Duration::ZERO)?;
        made_up::just_before("sqlite_schema", &mut index, move || {
            let laid_out = another.transaction().and_then(|tx| lay_out(&tx).and_then(|_| tx.commit()));
            laid_out.or(Ok(()))
        });
        assert_eq!(index.reading(found)?, Found::Nothing);
        made_up::it_happened()?;
        Ok(())
    }

    #[test]
    fn a_file_that_another_process_has_laid_out_and_filled_first_is_not_emptied() -> Tested {
        let folder = tempfile::tempdir()?;
        let mut index = not_laid_out(&folder)?;
        assert_eq!(index.reading(found)?, Found::Nothing);
        let mut another = made_up::another_connection(&index)?;
        made_up::just_before("BEGIN IMMEDIATE", &mut index, move || {
            let tx = another.transaction()?;
            lay_out(&tx)?;
            tx.execute("INSERT INTO relation_seen (relation, version) VALUES ('a relation', x'01')", [])?;
            tx.commit()
        });
        assert_eq!(index.writing(lay_out)?, Found::ThisBuilds);
        made_up::it_happened()?;
        let kept: i64 = index.conn.query_row("SELECT count(*) FROM relation_seen", [], |row| row.get(0))?;
        assert_eq!(kept, 1);
        Ok(())
    }

    #[test]
    fn a_file_of_a_newer_layout_is_refused_and_left_as_it_is() -> Tested {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("search.sqlite");
        {
            let mut index = SearchIndex::open(&path)?;
            index.hand_in(&made_up::task("task-a", "Count the lanterns"))?;
            index.conn.pragma_update(None, "user_version", LAYOUT + 1)?;
        }
        for opened in [SearchIndex::open(&path), SearchIndex::open_read_only(&path)] {
            match opened {
                Err(SearchIndexError::NewerLayout { found, built, .. }) => {
                    assert_eq!((found, built), (LAYOUT + 1, LAYOUT))
                }
                other => panic!("a newer build's file is refused: {:?}", other.map(|_| ())),
            }
        }
        let held: i64 = Connection::open(&path)?.query_row("SELECT count(*) FROM record", [], |row| row.get(0))?;
        assert_eq!(held, 1);
        Ok(())
    }

    #[test]
    fn a_file_that_a_newer_build_lays_out_after_it_was_looked_at_is_not_emptied() -> Tested {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("search.sqlite");
        let mut index = SearchIndex::open(&path)?;
        index.hand_in(&made_up::task("task-a", "Count the lanterns"))?;
        made_up::another_connection(&index)?.pragma_update(None, "user_version", LAYOUT + 1)?;
        assert_eq!(index.writing(lay_out)?, Found::NewerBuilds(LAYOUT + 1));
        assert_eq!(made_up::holding(&index, "lanterns")?, ["task-a"]);
        assert_eq!(index.reading(found)?, Found::NewerBuilds(LAYOUT + 1), "and its version stands");
        Ok(())
    }

    #[test]
    fn a_file_of_an_older_layout_is_emptied() -> Tested {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("search.sqlite");
        {
            let mut index = SearchIndex::open(&path)?;
            index.name_keeper(&Keeper { instance_id: "the older build's".to_owned() })?;
            // What an older build would leave: a row in a table this build has too, tables it has
            // not, one of them virtual, and that build's version.
            index.conn.execute_batch(
                "INSERT INTO relation_seen (relation, version) VALUES ('a relation', x'01');
                 INSERT INTO words (rowid, title, body) VALUES (1, 'a title', 'a body');
                 CREATE TABLE left_over (anything);
                 CREATE VIRTUAL TABLE other_words USING fts5 (text);
                 CREATE VIEW seen AS SELECT relation FROM relation_seen;",
            )?;
            index.conn.pragma_update(None, "user_version", LAYOUT - 1)?;
            assert_eq!(found(&index.conn)?, Found::OlderBuilds(LAYOUT - 1));
        }

        let index = SearchIndex::open(&path)?;
        assert_eq!(found(&index.conn)?, Found::ThisBuilds);
        assert_eq!(
            tables(&index.conn)?,
            [
                "first_filling",
                "keeper",
                "named_decision",
                "record",
                "relation_seen",
                "replacement",
                "tie",
                "words",
                "words_drift"
            ]
        );
        let views: i64 =
            index.conn.query_row("SELECT count(*) FROM sqlite_schema WHERE type = 'view'", [], |row| row.get(0))?;
        assert_eq!(views, 0, "the older build's view is gone");
        let relations: i64 = index.conn.query_row("SELECT count(*) FROM relation_seen", [], |row| row.get(0))?;
        let with_the_word: i64 =
            index.conn.query_row("SELECT count(*) FROM words WHERE words MATCH 'title'", [], |row| row.get(0))?;
        assert_eq!((relations, with_the_word), (0, 0), "no row of the older build's is left");
        assert_eq!(index.keeper()?, None);
        Ok(())
    }
}
