//! A record as it is handed to the search index, what of it is searched, and the comparison of
//! versions that writes it only when it changed.

mod searched;

pub(in crate::keeping::search_index) use searched::Searched;

use super::Handed;
use crate::keeping::search_index::ties::from_record;
use crate::keeping::search_index::words;
use crate::{SearchIndex, SearchIndexError, SearchReach, SearchedKind};
use rusqlite::types::{FromSql, FromSqlError, FromSqlResult, ValueRef};
use rusqlite::{params, Connection, OptionalExtension, Transaction};

/// A record as its caller read it from the store, at the version it had there.
#[derive(Debug, Clone, Copy)]
pub struct VersionedRecord<'a> {
    pub id: &'a str,
    /// The project the record belongs to, by its id.
    pub project: &'a str,
    /// Whatever its caller says the record's version is: bytes that are compared and never read.
    /// A record handed in again with the version the search index holds for it writes nothing.
    pub version: &'a [u8],
    pub fields: RecordFields<'a>,
}

/// What a record of each kind is handed in with. What of it is searched is the search index's to
/// say, so that every caller's records are found by the same words.
#[derive(Debug, Clone, Copy)]
pub enum RecordFields<'a> {
    Task {
        title: &'a str,
        what: &'a str,
        why: &'a str,
        done_when: &'a str,
        labels: &'a [String],
    },
    Decision {
        /// Its number in its project, which people cite as `D<number>`.
        number: i64,
        title: &'a str,
        /// The ruling.
        decision: &'a str,
        context: &'a str,
        consequences: &'a str,
        /// The scope it governs, and none for a decision that governs the whole project.
        scope: Option<&'a str>,
    },
    /// A message, which is searched as a question when it asks someone and as a comment
    /// otherwise. Its caller says which, since what tells them apart is in the message's context,
    /// which is not handed in. What it is about comes with it: from that the search index works
    /// out its ties and the record it is on.
    Message {
        asks: bool,
        text: &'a str,
        task: Option<&'a str>,
        decision: Option<&'a str>,
        scope: Option<&'a str>,
        /// The message that opens its thread, for a reply.
        thread: Option<&'a str>,
        /// Whether it was deleted: fwd keeps a deleted message, and no search finds it.
        deleted: bool,
    },
    Intention {
        title: &'a str,
        description: &'a str,
    },
    Scope {
        title: &'a str,
        /// What the scope is for, which fwd's model calls the scope's `intention`.
        purpose: &'a str,
    },
}

impl RecordFields<'_> {
    pub(crate) fn kind(&self) -> SearchedKind {
        match self {
            RecordFields::Task { .. } => SearchedKind::Task,
            RecordFields::Decision { .. } => SearchedKind::Decision,
            RecordFields::Message { asks: true, .. } => SearchedKind::Question,
            RecordFields::Message { asks: false, .. } => SearchedKind::Comment,
            RecordFields::Intention { .. } => SearchedKind::Intention,
            RecordFields::Scope { .. } => SearchedKind::Scope,
        }
    }

    /// A decision's number in its project.
    pub(in crate::keeping::search_index) fn number(&self) -> Option<i64> {
        match self {
            RecordFields::Decision { number, .. } => Some(*number),
            _ => None,
        }
    }
}

impl VersionedRecord<'_> {
    pub(crate) fn is_a_deleted_message(&self) -> bool {
        matches!(self.fields, RecordFields::Message { deleted: true, .. })
    }
}

/// A record as the search index has it, beside its words and its ties.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct IndexedRecord {
    pub(crate) kind: SearchedKind,
    pub(crate) project: String,
    /// The record a message is on, and none for a record that is on nothing.
    pub(crate) on_record: Option<String>,
}

impl SearchIndex {
    /// `record` as the search index has it, and none for one that it does not have.
    pub(crate) fn indexed_record(&self, record: &str) -> Result<Option<IndexedRecord>, SearchIndexError> {
        self.reading(|conn| {
            conn.prepare_cached("SELECT kind, project, on_record FROM record WHERE id = ?1")?
                .query_row([record], |row| {
                    Ok(IndexedRecord {
                        kind: row.get::<_, IndexedKind>(0)?.0,
                        project: row.get(1)?,
                        on_record: row.get(2)?,
                    })
                })
                .optional()
        })
    }

    /// How many records are in `reach`.
    pub(crate) fn records_in(&self, reach: SearchReach<'_>) -> Result<usize, SearchIndexError> {
        self.reading(|conn| match reach.only_project() {
            Some(project) => conn
                .prepare_cached("SELECT count(*) FROM record WHERE project = ?1")?
                .query_row([project], |row| row.get(0)),
            None => conn.query_row("SELECT count(*) FROM record", [], |row| row.get(0)),
        })
    }

    /// Hands `record` in as it stands in the store. With the version the search index holds for it,
    /// nothing is written. With another, one transaction writes its row, its words if the hash
    /// of its title and body changed, and the ties its fields and its text give it. A message
    /// handed in as deleted is taken out.
    pub fn hand_in(&mut self, record: &VersionedRecord<'_>) -> Result<Handed, SearchIndexError> {
        // Most records are handed in unchanged, and those take no turn at writing.
        if self.reading(|conn| is_level(conn, record))? {
            return Ok(Handed::Unchanged);
        }
        self.writing(|tx| hand_in(tx, record))
    }
}

/// A kind as the file holds it, by fwd's word for it.
struct IndexedKind(SearchedKind);

impl FromSql for IndexedKind {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        let word = value.as_str()?;
        let kind = SearchedKind::of_word(word).map(IndexedKind);
        kind.ok_or_else(|| FromSqlError::Other(format!("`{word}` is no kind of record this build holds").into()))
    }
}

/// Whether the search index holds `record` as it is handed in: with its version, or not at all for a
/// deleted message.
fn is_level(conn: &Connection, record: &VersionedRecord<'_>) -> rusqlite::Result<bool> {
    let held: Option<Vec<u8>> = conn
        .prepare_cached("SELECT version FROM record WHERE id = ?1")?
        .query_row([record.id], |row| row.get(0))
        .optional()?;
    Ok(if record.is_a_deleted_message() { held.is_none() } else { held.as_deref() == Some(record.version) })
}

fn hand_in(tx: &Transaction<'_>, record: &VersionedRecord<'_>) -> rusqlite::Result<Handed> {
    if is_level(tx, record)? {
        return Ok(Handed::Unchanged);
    }
    if record.is_a_deleted_message() {
        take_out(tx, record.id)?;
        return Ok(Handed::TakenOut);
    }

    let searched = Searched::of(&record.fields);
    let hash = searched.hash();
    let held_hash: Option<Vec<u8>> = tx
        .prepare_cached("SELECT text_hash FROM record WHERE id = ?1")?
        .query_row([record.id], |row| row.get(0))
        .optional()?;
    let n: i64 = tx
        .prepare_cached(
            "INSERT INTO record (id, kind, project, number, on_record, version, text_hash)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT (id) DO UPDATE SET
                 kind = excluded.kind, project = excluded.project, number = excluded.number,
                 on_record = excluded.on_record, version = excluded.version, text_hash = excluded.text_hash
             RETURNING n",
        )?
        .query_row(
            params![
                record.id,
                record.fields.kind().word(),
                record.project,
                record.fields.number(),
                from_record::record_it_is_on(record),
                record.version,
                hash.as_slice()
            ],
            |row| row.get(0),
        )?;
    // What follows from the text is written when the text changed, and a field with every version.
    if held_hash.as_deref() != Some(hash.as_slice()) {
        words::write(tx, n, &searched, held_hash.is_some())?;
        from_record::write_named(tx, record, &searched.title, &searched.body)?;
    }
    from_record::write_from_fields(tx, record)?;
    Ok(Handed::Written)
}

/// Takes the record `id` out of the search index: its words, its row, and the ties its fields and
/// its text gave it.
pub(super) fn take_out(tx: &Transaction<'_>, id: &str) -> rusqlite::Result<()> {
    words::take_out(tx, id)?;
    tx.prepare_cached("DELETE FROM record WHERE id = ?1")?.execute([id])?;
    from_record::forget_own(tx, id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keeping::search_index::made_up::{self, Tested, PROJECT};
    use fwd_core::search_contract::bounds::CandidateBounds;

    /// Every row the full-text index keeps its words in, which changes whenever words are written.
    fn word_rows(index: &SearchIndex) -> rusqlite::Result<Vec<(i64, Vec<u8>)>> {
        index
            .conn
            .prepare("SELECT id, block FROM words_data ORDER BY id")?
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect()
    }

    #[test]
    fn a_record_of_a_kind_that_this_build_does_not_know_is_an_error() -> Tested {
        let mut scratch = made_up::search_index()?;
        scratch.hand_in(&made_up::task("task-a", "Count the lanterns"))?;
        made_up::another_connection(&scratch)?.execute("UPDATE record SET kind = 'ledger'", [])?;
        let indexed = scratch.indexed_record("task-a");
        let says_so = |error: &SearchIndexError| error.to_string().contains("`ledger` is no kind of record");
        assert!(matches!(&indexed, Err(error) if says_so(error)), "{indexed:?}");
        Ok(())
    }

    #[test]
    fn a_record_handed_in_twice_with_one_version_is_written_once() -> Tested {
        let mut scratch = made_up::search_index()?;
        let task = made_up::task("task-a", "Count the lanterns on the quay");
        assert_eq!(scratch.hand_in(&task)?, Handed::Written);
        let written = scratch.conn.total_changes();

        assert_eq!(scratch.hand_in(&task)?, Handed::Unchanged);
        assert_eq!(scratch.conn.total_changes(), written, "the second time changes no row of any table");
        assert_eq!(made_up::holding(&scratch, "lanterns")?, ["task-a"]);
        Ok(())
    }

    #[test]
    fn a_new_version_with_the_same_text_rewrites_the_row_and_leaves_the_words() -> Tested {
        let mut scratch = made_up::search_index()?;
        let task = made_up::task("task-a", "Count the lanterns on the quay");
        scratch.hand_in(&task)?;
        let words = word_rows(&scratch)?;

        // As when a task is checked off, which changes nothing it is searched by.
        assert_eq!(scratch.hand_in(&VersionedRecord { version: b"2", ..task })?, Handed::Written);
        let version: Vec<u8> =
            scratch.conn.query_row("SELECT version FROM record WHERE id = 'task-a'", [], |row| row.get(0))?;
        assert_eq!(version, b"2");
        assert_eq!(word_rows(&scratch)?, words, "the words were not written again");

        let retitled = VersionedRecord { version: b"3", ..made_up::task("task-a", "Count the lamps on the quay") };
        scratch.hand_in(&retitled)?;
        assert_ne!(word_rows(&scratch)?, words, "a changed title writes the words");
        Ok(())
    }

    /// The records of `project` that the word "lanterns" brings forward, by id.
    fn found_in(scratch: &made_up::Scratch, project: &str) -> Result<Vec<String>, SearchIndexError> {
        let candidates =
            scratch.candidates_by_words("lanterns", &[], CandidateBounds::of(SearchReach::of(project)))?.candidates;
        Ok(candidates.into_iter().map(|candidate| candidate.record).collect())
    }

    #[test]
    fn a_record_that_moves_to_another_project_is_found_there_and_not_where_it_was() -> Tested {
        let mut scratch = made_up::search_index()?;
        let task = made_up::task("task-a", "Count the lanterns");
        scratch.hand_in(&task)?;
        assert_eq!(found_in(&scratch, PROJECT)?, ["task-a"]);

        scratch.hand_in(&VersionedRecord { project: "project-b", version: b"2", ..task })?;
        assert_eq!(found_in(&scratch, PROJECT)?, [] as [&str; 0]);
        assert_eq!(found_in(&scratch, "project-b")?, ["task-a"]);
        Ok(())
    }

    #[test]
    fn a_question_that_becomes_a_comment_is_found_as_a_comment() -> Tested {
        let mut scratch = made_up::search_index()?;
        let comment = made_up::comment("message-a", "Who counts the lanterns?");
        let question = VersionedRecord { fields: made_up::message(true, "Who counts the lanterns?"), ..comment };
        scratch.hand_in(&question)?;
        scratch.hand_in(&VersionedRecord { version: b"2", ..comment })?;
        for (kind, found) in [(SearchedKind::Question, 0), (SearchedKind::Comment, 1)] {
            let bounds = CandidateBounds { kinds: &[kind], ..CandidateBounds::of(SearchReach::of(PROJECT)) };
            assert_eq!(scratch.candidates_by_words("lanterns", &[], bounds)?.candidates.len(), found, "{kind:?}");
        }
        Ok(())
    }

    #[test]
    fn a_decision_that_gets_another_number_is_looked_up_by_that_one() -> Tested {
        let mut scratch = made_up::search_index()?;
        scratch.hand_in(&made_up::decision("decision-a", 7, "Lanterns are counted"))?;
        scratch.hand_in(&VersionedRecord {
            version: b"2",
            ..made_up::decision("decision-a", 8, "Lanterns are counted")
        })?;
        let looked_up = |query| -> Result<Vec<String>, SearchIndexError> {
            let found = scratch.candidates_by_words(query, &[], CandidateBounds::of(SearchReach::of(PROJECT)))?;
            Ok(found.looked_up.into_iter().map(|up| up.record).collect())
        };
        assert_eq!(looked_up("D7")?, [] as [&str; 0]);
        assert_eq!(looked_up("D8")?, ["decision-a"]);
        Ok(())
    }

    #[test]
    fn an_edit_of_a_title_or_of_a_body_alone_writes_the_words_though_its_length_is_the_same() -> Tested {
        let mut scratch = made_up::search_index()?;
        let task = |version, title, what| VersionedRecord {
            version,
            fields: RecordFields::Task { title, what, why: "", done_when: "", labels: &[] },
            ..made_up::task("task-a", "")
        };
        scratch.hand_in(&task(b"1", "Count the lamps", "at dusk"))?;
        scratch.hand_in(&task(b"2", "Count the ropes", "at dusk"))?;
        assert_eq!(made_up::holding(&scratch, "lamps")?, [] as [&str; 0]);
        assert_eq!(made_up::holding(&scratch, "ropes")?, ["task-a"]);
        scratch.hand_in(&task(b"3", "Count the ropes", "at dawn"))?;
        assert_eq!(made_up::holding(&scratch, "dusk")?, [] as [&str; 0]);
        assert_eq!(made_up::holding(&scratch, "dawn")?, ["task-a"]);
        Ok(())
    }

    #[test]
    fn a_record_that_another_process_takes_out_as_it_is_handed_in_is_written_with_its_words() -> Tested {
        let mut scratch = made_up::search_index()?;
        let comment = made_up::comment("comment-a", "The lanterns were counted, against D7");
        scratch.hand_in(&comment)?;
        let another = made_up::another_connection(&scratch)?;
        made_up::just_before("BEGIN IMMEDIATE", &mut scratch, move || {
            another.execute_batch("DELETE FROM words; DELETE FROM record; DELETE FROM named_decision;")
        });

        // It is held with the same text until that moment, so its words are written only by one who
        // looks at what is held after it.
        assert_eq!(scratch.hand_in(&VersionedRecord { version: b"2", ..comment })?, Handed::Written);
        made_up::it_happened()?;
        assert_eq!(made_up::holding(&scratch, "lanterns")?, ["comment-a"]);
        let named: i64 = scratch.conn.query_row("SELECT count(*) FROM named_decision", [], |row| row.get(0))?;
        assert_eq!(named, 1, "and with the decision its text names");
        Ok(())
    }

    #[test]
    fn a_deleted_message_that_another_process_takes_out_first_is_taken_out_once() -> Tested {
        let mut scratch = made_up::search_index()?;
        let comment = made_up::comment("comment-a", "Seven were dark");
        scratch.hand_in(&comment)?;
        let another = made_up::another_connection(&scratch)?;
        made_up::just_before("BEGIN IMMEDIATE", &mut scratch, move || {
            another.execute_batch("DELETE FROM words; DELETE FROM record;")
        });
        assert_eq!(scratch.hand_in(&made_up::deleted(comment))?, Handed::Unchanged);
        made_up::it_happened()?;
        Ok(())
    }

    #[test]
    fn a_message_handed_in_as_deleted_is_taken_out() -> Tested {
        let mut scratch = made_up::search_index()?;
        let comment = made_up::comment_on_task("comment-a", "The lanterns were counted twice, against D7", "task-a");
        scratch.hand_in(&comment)?;
        scratch.hand_in(&made_up::task("task-a", "Count the lanterns"))?;
        let rows_of_the_comment = |scratch: &made_up::Scratch| -> rusqlite::Result<Vec<(&str, i64)>> {
            let counted = [
                ("record", "SELECT count(*) FROM record WHERE id = 'comment-a'"),
                ("tie", "SELECT count(*) FROM tie WHERE record = 'comment-a'"),
                ("named_decision", "SELECT count(*) FROM named_decision WHERE record = 'comment-a'"),
            ];
            counted
                .into_iter()
                .map(|(table, count)| Ok((table, scratch.conn.query_row(count, [], |row| row.get(0))?)))
                .collect()
        };
        assert_eq!(rows_of_the_comment(&scratch)?, [("record", 1), ("tie", 1), ("named_decision", 1)]);

        let deleted = made_up::deleted(comment);
        assert_eq!(scratch.hand_in(&deleted)?, Handed::TakenOut);
        assert_eq!(made_up::holding(&scratch, "lanterns")?, ["task-a"], "its words are gone, and no one else's");
        assert_eq!(rows_of_the_comment(&scratch)?, [("record", 0), ("tie", 0), ("named_decision", 0)]);

        assert_eq!(scratch.hand_in(&deleted)?, Handed::Unchanged, "one that is not held stays out");
        Ok(())
    }

    #[test]
    fn no_table_of_the_file_gives_back_a_records_text() -> Tested {
        let mut scratch = made_up::search_index()?;
        let title = "Count the lanterns on the quay";
        let what = "Walk the quay at dusk and write the number down";
        let said = "Seven of the lanterns were dark last night";
        let task = VersionedRecord {
            fields: RecordFields::Task { title, what, why: "", done_when: "", labels: &[] },
            ..made_up::task("task-a", "")
        };
        scratch.hand_in(&task)?;
        scratch.hand_in(&made_up::comment("comment-a", said))?;

        let tables: Vec<String> = scratch
            .conn
            .prepare("SELECT name FROM pragma_table_list WHERE schema = 'main'")?
            .query_map([], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        assert!(tables.iter().any(|table| table == "words_data"), "the full-text index's own tables are read too");
        let mut values = 0;
        for table in &tables {
            let mut rows = scratch.conn.prepare(&format!("SELECT * FROM \"{table}\""))?;
            let columns = rows.column_count();
            let mut rows = rows.query([])?;
            while let Some(row) = rows.next()? {
                for column in 0..columns {
                    let bytes = match row.get_ref(column)? {
                        ValueRef::Text(bytes) | ValueRef::Blob(bytes) => bytes,
                        _ => continue,
                    };
                    values += 1;
                    for text in [title, what, said] {
                        let held = bytes.windows(text.len()).any(|window| window.eq_ignore_ascii_case(text.as_bytes()));
                        assert!(!held, "{table} holds {text:?}");
                    }
                }
            }
        }
        assert!(values > 0, "the tables were read");
        Ok(())
    }
}
