//! Records a test makes up, and a search index in a folder of its own to hand them to.

mod another_process;
mod statements;

pub(crate) use another_process::{another_connection, as_it_waits_at_a_lock, it_happened, just_before};
pub(crate) use statements::statements_of;

use super::handed_in::record::{RecordFields, VersionedRecord};
use super::handed_in::relation::VersionedRelation;
use super::ties::{Tie, TieKind};
use super::{Keeper, SearchIndex, SearchIndexError};
use std::ops::{Deref, DerefMut};
use std::path::Path;
use std::time::Duration;

pub(crate) type Tested = Result<(), Box<dyn std::error::Error>>;

/// The project a made-up record is of unless its test says another.
pub(crate) const PROJECT: &str = "project-a";

/// A search index in a folder that goes when the test ends.
pub(crate) struct Scratch {
    index: SearchIndex,
    _folder: tempfile::TempDir,
}

impl Deref for Scratch {
    type Target = SearchIndex;

    fn deref(&self) -> &SearchIndex {
        &self.index
    }
}

impl DerefMut for Scratch {
    fn deref_mut(&mut self) -> &mut SearchIndex {
        &mut self.index
    }
}

impl Scratch {
    /// Says that a relation of the kind `kind` from one record to another holds.
    pub(crate) fn relate(&mut self, kind: &str, from: &str, to: &str) -> Tested {
        self.index.hand_in_relation(&relation(&format!("{kind} {from} {to}"), kind, from, to))?;
        Ok(())
    }
}

/// The daemon that keeps every search index a test makes up.
pub(crate) fn keeper() -> Keeper {
    Keeper { instance_id: "daemon-a".to_owned() }
}

/// An empty search index that [`keeper`] keeps.
pub(crate) fn search_index() -> Result<Scratch, Box<dyn std::error::Error>> {
    let folder = tempfile::tempdir()?;
    let mut index = SearchIndex::open(&folder.path().join("search.sqlite"))?;
    index.name_keeper(&keeper())?;
    Ok(Scratch { index, _folder: folder })
}

/// The search index at `path`, opened as a search opens it by one that waits a second at a lock.
pub(crate) fn opened_to_search(path: &Path) -> Result<SearchIndex, SearchIndexError> {
    SearchIndex::open_read_only(path, Duration::from_secs(1))
}

/// A task with a title and no other text, at its first version.
pub(crate) fn task<'a>(id: &'a str, title: &'a str) -> VersionedRecord<'a> {
    let fields = RecordFields::Task { title, what: "", why: "", done_when: "", labels: &[] };
    VersionedRecord { id, project: PROJECT, version: b"1", fields }
}

/// Hands the task `id`, which `index` holds, in with one title after the other, each of which has its words written
/// again, `times` times.
pub(crate) fn rewrite(index: &mut SearchIndex, id: &str, times: u32) -> Tested {
    for n in 0..times {
        let title = format!("Title {n}");
        index.hand_in(&VersionedRecord { version: title.as_bytes(), ..task(id, &title) })?;
    }
    Ok(())
}

/// A decision of the whole project with a number and a title and no other text, at its first version.
pub(crate) fn decision<'a>(id: &'a str, number: i64, title: &'a str) -> VersionedRecord<'a> {
    let fields = RecordFields::Decision { number, title, decision: "", context: "", consequences: "", scope: None };
    VersionedRecord { id, project: PROJECT, version: b"1", fields }
}

/// The decision `decision` as one that governs `scope`.
pub(crate) fn governing<'a>(decision: VersionedRecord<'a>, scope: &'a str) -> VersionedRecord<'a> {
    let RecordFields::Decision { number, title, decision: ruling, context, consequences, .. } = decision.fields else {
        panic!("only a decision governs a scope: {decision:?}")
    };
    let scope = Some(scope);
    let fields = RecordFields::Decision { number, title, decision: ruling, context, consequences, scope };
    VersionedRecord { fields, ..decision }
}

/// A scope with a title and no purpose, at its first version.
pub(crate) fn scope<'a>(id: &'a str, title: &'a str) -> VersionedRecord<'a> {
    VersionedRecord { fields: RecordFields::Scope { title, purpose: "" }, ..task(id, title) }
}

/// An intention with a title and no description, at its first version.
pub(crate) fn intention<'a>(id: &'a str, title: &'a str) -> VersionedRecord<'a> {
    VersionedRecord { fields: RecordFields::Intention { title, description: "" }, ..task(id, title) }
}

/// A message with its text, about nothing.
pub(crate) fn message(asks: bool, text: &str) -> RecordFields<'_> {
    RecordFields::Message { asks, text, task: None, decision: None, scope: None, thread: None, deleted: false }
}

/// A comment with its text, about nothing, at its first version.
pub(crate) fn comment<'a>(id: &'a str, text: &'a str) -> VersionedRecord<'a> {
    VersionedRecord { id, project: PROJECT, version: b"1", fields: message(false, text) }
}

/// A message that asks someone, about nothing, at its first version.
pub(crate) fn question<'a>(id: &'a str, text: &'a str) -> VersionedRecord<'a> {
    VersionedRecord { fields: message(true, text), ..comment(id, text) }
}

/// What a message is about and whose thread it is in.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct About<'a> {
    pub(crate) task: Option<&'a str>,
    pub(crate) decision: Option<&'a str>,
    pub(crate) scope: Option<&'a str>,
    pub(crate) thread: Option<&'a str>,
}

/// The message `message` as one about what `about` names.
pub(crate) fn about<'a>(message: VersionedRecord<'a>, about: About<'a>) -> VersionedRecord<'a> {
    let RecordFields::Message { asks, text, deleted, .. } = message.fields else {
        panic!("only a message is about something: {message:?}")
    };
    let About { task, decision, scope, thread } = about;
    VersionedRecord { fields: RecordFields::Message { asks, text, task, decision, scope, thread, deleted }, ..message }
}

/// A comment on a task, at its first version.
pub(crate) fn comment_on_task<'a>(id: &'a str, text: &'a str, task: &'a str) -> VersionedRecord<'a> {
    about(comment(id, text), About { task: Some(task), ..About::default() })
}

/// The message `message` once it was deleted, at its second version.
pub(crate) fn deleted(message: VersionedRecord<'_>) -> VersionedRecord<'_> {
    let RecordFields::Message { asks, text, task, decision, scope, thread, .. } = message.fields else {
        panic!("only a message is deleted: {message:?}")
    };
    let fields = RecordFields::Message { asks, text, task, decision, scope, thread, deleted: true };
    VersionedRecord { version: b"2", fields, ..message }
}

/// An accepted relation of the kind fwd calls `kind`, at its first version.
pub(crate) fn relation<'a>(id: &'a str, kind: &'a str, from: &'a str, to: &'a str) -> VersionedRelation<'a> {
    VersionedRelation { id, kind, from, to, status: "accepted", version: b"1" }
}

/// The record `record` is on.
pub(crate) fn on(index: &SearchIndex, record: &str) -> Result<Option<String>, crate::SearchIndexError> {
    Ok(index.indexed_record(record)?.and_then(|indexed| indexed.on_record))
}

/// What `record` is tied to beside its project, which every record is.
pub(crate) fn ties_of(index: &SearchIndex, record: &str) -> Result<Vec<Tie>, crate::SearchIndexError> {
    let things = index.things_of(record)?;
    Ok(things.into_iter().filter(|tie| tie.kind != TieKind::Project).collect())
}

/// Fails when `statement` reads a whole table, which it does when a step scans one and when SQLite
/// makes an index of its own for a step, and when it does not read by each of the indexes `by`: with one of
/// them gone, SQLite may take another that leads it past every record of a project. The one or two rows a
/// statement gathers for itself, by the names in `own`, it may scan.
pub(crate) fn assert_read_by_index(
    index: &SearchIndex,
    statement: &str,
    own: &[&str],
    by: &[&str],
) -> rusqlite::Result<()> {
    let mut plan = index.conn.prepare(&format!("EXPLAIN QUERY PLAN {statement}"))?;
    let any = vec!["any"; plan.parameter_count()];
    let steps: Vec<String> =
        plan.query_map(rusqlite::params_from_iter(any), |row| row.get(3))?.collect::<rusqlite::Result<_>>()?;
    let reads_a_table = |step: &&String| {
        let scans = step.strip_prefix("SCAN ").is_some_and(|scanned| !own.iter().any(|own| scanned.starts_with(own)));
        scans || step.contains("AUTOMATIC")
    };
    let whole: Vec<&String> = steps.iter().filter(reads_a_table).collect();
    assert!(whole.is_empty(), "{whole:?} in the plan of {statement}");
    for by in by {
        let reads_by_it = |step: &String| step.starts_with("SEARCH") && step.contains(&format!(" INDEX {by} "));
        assert!(steps.iter().any(reads_by_it), "{by} is not in the plan of {statement}: {steps:#?}");
    }
    Ok(())
}

/// The records whose title or body holds `word`, by id. Words that no record's row stands behind
/// are told too, so that a record taken out without its words shows.
pub(crate) fn holding(index: &SearchIndex, word: &str) -> rusqlite::Result<Vec<String>> {
    index
        .conn
        .prepare(
            "SELECT coalesce(record.id, 'words of no record') FROM words LEFT JOIN record ON record.n = words.rowid
             WHERE words MATCH ?1 ORDER BY 1",
        )?
        .query_map([format!("\"{word}\"")], |row| row.get(0))?
        .collect()
}
