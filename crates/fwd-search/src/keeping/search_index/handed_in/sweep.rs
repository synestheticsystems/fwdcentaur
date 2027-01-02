//! A sweep: everything the store holds is handed in once, and what the search index then holds
//! that the sweep did not meet is removed.
//!
//! The comparison of versions brings the search index level with the store whatever made them
//! differ: a first filling, a write that was lost, a file left from another store. What is gone
//! from the store is never handed in, though, so only a caller that has read everything can tell
//! what to remove. What is there and could not be read it names by its id, or that would be removed too.

use super::record::{self, Searched, VersionedRecord};
use super::relation::{self, VersionedRelation};
use super::Handed;
use crate::keeping::search_index::words;
use crate::keeping::search_index::FailedFor;
use crate::{SearchIndex, SearchIndexError};
use rusqlite::Transaction;
use std::collections::{HashMap, HashSet};

/// How many rows of the full-text index may be rewritten or taken out before a sweep fills the words again,
/// as a share of the records held, unless its caller has reason to choose another: a twentieth. A record
/// that was edited five times counts five. The rows that are gone skew the ranking by words
/// (`keeping/search_index/words.rs`), so a smaller share keeps it nearer to that of a fresh file, and a larger one has
/// fewer sweeps hold every text in memory and write every word again. A twentieth is a starting value.
pub const DRIFT_ALLOWED: f64 = 0.05;

/// How many rows were rewritten or taken out at the least before the words have drifted, whatever share of the
/// records that is. Where there are few records each edit alone passes the share, and would bring a sweep over them
/// all.
pub const LEAST_DRIFT: u32 = 20;

/// A sweep under way. While it lasts everything is handed in through it, so that a record or a
/// relation written while the sweep reads is met too. A sweep that is dropped without being
/// ended removes nothing for not having met it: one that was cut short has not read everything.
/// What was handed in through it stands, a deleted message that was taken out among it.
///
/// One that the file failed at a hand-in ([`FailedFor::TheFile`]) can only be dropped: nobody knows then what the
/// file has of what was handed in.
pub struct Sweep<'index> {
    index: &'index mut SearchIndex,
    records_met: HashSet<String>,
    relations_met: HashSet<String>,
    /// What each record that was met and is held is searched by, while the words are to be filled again when the
    /// sweep ends, and none while they are not.
    texts: Option<HashMap<String, Searched>>,
    /// Whether the file failed a hand-in, after which the sweep is not ended. A record that was refused for itself
    /// alone would be refused each time, and keeps none from ending.
    failed: bool,
}

/// What a sweep removed when it ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Swept {
    /// How many records the search index held that the sweep did not meet.
    pub records: usize,
    /// How many relations.
    pub relations: usize,
}

impl SearchIndex {
    /// Begins a sweep. When more rows of the full-text index than `drift_allowed`, a share of the
    /// records held, were rewritten or taken out since it was last filled, and no fewer than
    /// [`LEAST_DRIFT`], the sweep keeps the text of what it meets in memory and fills the words again
    /// as it ends (`keeping/search_index/words.rs`): [`DRIFT_ALLOWED`] is the share to begin with.
    pub fn sweep(&mut self, drift_allowed: f64) -> Result<Sweep<'_>, SearchIndexError> {
        let texts = self.words_have_drifted(drift_allowed)?.then(HashMap::new);
        Ok(Sweep { index: self, records_met: HashSet::new(), relations_met: HashSet::new(), texts, failed: false })
    }

    /// Whether more rows of the full-text index than `allowed`, a share of the records held, and no
    /// fewer than [`LEAST_DRIFT`] were rewritten or taken out since it was last filled, so that the
    /// next sweep fills it again.
    pub(crate) fn words_have_drifted(&self, allowed: f64) -> Result<bool, SearchIndexError> {
        self.reading(|conn| words::have_drifted(conn, allowed))
    }

    /// Whether a sweep has ever ended. Until one has, the first filling is under way or was cut off, and
    /// a search finds only what is there so far.
    pub fn was_filled_whole(&self) -> Result<bool, SearchIndexError> {
        self.reading(|conn| conn.query_row("SELECT has_ended FROM first_filling", [], |row| row.get(0)))
    }
}

impl Sweep<'_> {
    /// Hands `record` in, as [`SearchIndex::hand_in`] does, and counts it as met. One that is refused for itself
    /// alone counts as one that could not be read ([`Self::could_not_be_read`]).
    pub fn hand_in(&mut self, record: &VersionedRecord<'_>) -> Result<Handed, SearchIndexError> {
        let handed = self.index.hand_in(record);
        match handed.as_ref().map_err(SearchIndexError::failed_for) {
            Ok(_) => {
                self.records_met.insert(record.id.to_owned());
                match &mut self.texts {
                    Some(texts) if record.is_a_deleted_message() => {
                        texts.remove(record.id);
                    }
                    Some(texts) => {
                        texts.insert(record.id.to_owned(), Searched::of(&record.fields));
                    }
                    None => {}
                }
            }
            Err(FailedFor::OneRecord) => self.could_not_be_read(record.id),
            Err(FailedFor::TheFile) => self.failed = true,
        }
        handed
    }

    /// Hands `relation` in, as [`SearchIndex::hand_in_relation`] does, and counts it as met, also when it is
    /// refused for itself alone.
    pub fn hand_in_relation(&mut self, relation: &VersionedRelation<'_>) -> Result<Handed, SearchIndexError> {
        self.relations_met.insert(relation.id.to_owned());
        let handed = self.index.hand_in_relation(relation);
        self.failed |= matches!(&handed, Err(failed) if failed.failed_for() == FailedFor::TheFile);
        handed
    }

    /// Whether the sweep has met `record`, one that could not be read among them.
    pub(crate) fn has_met(&self, record: &str) -> bool {
        self.records_met.contains(record)
    }

    /// Counts the record with the id `record` as met, though it could not be read. What the search index holds of
    /// it stands, and a first filling can end without it.
    ///
    /// The words are then not filled again as the sweep ends, unless it was handed this record before. The file
    /// keeps no text, so the words of a record without one would be lost. They stay as they have drifted until a
    /// sweep has read everything.
    pub fn could_not_be_read(&mut self, record: &str) {
        let is_first_met = self.records_met.insert(record.to_owned());
        if is_first_met {
            self.texts = None;
        }
    }

    /// Counts the relation with the id `relation` as met, though it could not be read. The tie it gave stands.
    pub fn relation_could_not_be_read(&mut self, relation: &str) {
        self.relations_met.insert(relation.to_owned());
    }

    /// Ends the sweep: every record and every relation it did not meet is taken out, and the words
    /// are filled again if that is due and the text of each is known, in one transaction. It is an error
    /// for a sweep that the file failed, and nothing is written then.
    pub fn end(self) -> Result<Swept, SearchIndexError> {
        let Sweep { index, records_met, relations_met, texts, failed } = self;
        if failed {
            return Err(SearchIndexError::SweepFailed { path: index.path.clone() });
        }
        index.writing(|tx| {
            let records = unmet(tx, "SELECT id FROM record", &records_met)?;
            for id in &records {
                record::take_out(tx, id)?;
            }
            let relations = unmet(tx, "SELECT relation FROM relation_seen", &relations_met)?;
            for id in &relations {
                relation::forget(tx, id)?;
            }
            if let Some(texts) = &texts {
                words::fill_again(tx, texts)?;
            }
            tx.execute("UPDATE first_filling SET has_ended = 1", [])?;
            Ok(Swept { records: records.len(), relations: relations.len() })
        })
    }
}

/// The ids `held` gives that are not among `met`.
fn unmet(tx: &Transaction<'_>, held: &str, met: &HashSet<String>) -> rusqlite::Result<Vec<String>> {
    let mut unmet = Vec::new();
    let mut held = tx.prepare(held)?;
    let mut rows = held.query([])?;
    while let Some(row) = rows.next()? {
        let id = row.get_ref(0)?.as_str()?;
        if !met.contains(id) {
            unmet.push(id.to_owned());
        }
    }
    Ok(unmet)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keeping::search_index::made_up::{self, Tested};
    use crate::keeping::search_index::ties::{Tie, TieKind};
    use std::time::Duration;

    #[test]
    fn a_sweep_removes_what_it_did_not_meet() -> Tested {
        let mut scratch = made_up::search_index()?;
        let kept = made_up::task("task-kept", "Count the lanterns");
        let changed = made_up::task("task-changed", "Trim the lanterns");
        let kept_tie = made_up::relation("relation-kept", "worked_in", "task-kept", "scope-quay");
        scratch.hand_in(&kept)?;
        scratch.hand_in(&changed)?;
        scratch.hand_in(&made_up::task("task-gone", "Sell the lanterns as D7 allows"))?;
        scratch.hand_in(&made_up::decision("decision-7", 7, "Lanterns may be sold"))?;
        scratch.hand_in(&made_up::comment("comment-gone", "Seven of the lanterns were dark"))?;
        scratch.hand_in_relation(&kept_tie)?;
        scratch.hand_in_relation(&made_up::relation("relation-gone", "worked_in", "task-kept", "scope-mole"))?;
        let changed_tie = made_up::relation("relation-changed", "worked_in", "task-changed", "scope-quay");
        scratch.hand_in_relation(&changed_tie)?;

        let mut sweep = scratch.sweep(DRIFT_ALLOWED)?;
        assert_eq!(sweep.hand_in(&kept)?, Handed::Unchanged);
        assert_eq!(sweep.hand_in(&VersionedRecord { version: b"2", ..changed })?, Handed::Written);
        assert_eq!(sweep.hand_in(&made_up::task("task-new", "Light the lanterns"))?, Handed::Written);
        assert_eq!(sweep.hand_in(&made_up::decision("decision-7", 7, "Lanterns may be sold"))?, Handed::Unchanged);
        assert_eq!(sweep.hand_in_relation(&kept_tie)?, Handed::Unchanged);
        let retracted = VersionedRelation { status: "retracted", version: b"2", ..changed_tie };
        assert_eq!(sweep.hand_in_relation(&retracted)?, Handed::Written);
        let new_tie = made_up::relation("relation-new", "worked_in", "task-new", "scope-quay");
        assert_eq!(sweep.hand_in_relation(&new_tie)?, Handed::Written);
        assert_eq!(sweep.end()?, Swept { records: 2, relations: 1 });

        assert_eq!(made_up::holding(&scratch, "lanterns")?, ["decision-7", "task-changed", "task-kept", "task-new"]);
        assert_eq!(made_up::holding(&scratch, "sell")?, [] as [&str; 0], "its words went with it");
        let named: i64 = scratch.conn.query_row("SELECT count(*) FROM named_decision", [], |row| row.get(0))?;
        assert_eq!(named, 0, "and the decision its text named is no longer kept for it");
        assert_eq!(
            made_up::ties_of(&scratch, "task-kept")?,
            [Tie { thing: "scope-quay".into(), kind: TieKind::WorkedIn }],
            "the relation that was not met took its tie with it"
        );
        assert_eq!(made_up::ties_of(&scratch, "task-changed")?, [], "one that changed was written as it is now");
        assert_eq!(
            made_up::ties_of(&scratch, "task-new")?,
            [Tie { thing: "scope-quay".into(), kind: TieKind::WorkedIn }]
        );
        Ok(())
    }

    #[test]
    fn a_sweep_that_ends_while_another_process_writes_waits_its_turn() -> Tested {
        let mut scratch = made_up::search_index()?;
        scratch.hand_in(&made_up::task("task-gone", "Sell the lanterns"))?;
        let another = made_up::another_connection(&scratch)?;
        another.execute_batch("BEGIN IMMEDIATE; UPDATE words_drift SET rows_gone = 0;")?;
        made_up::as_it_waits_at_a_lock(&scratch, move || another.execute_batch("COMMIT"))?;

        assert_eq!(scratch.sweep(DRIFT_ALLOWED)?.end()?, Swept { records: 1, relations: 0 });
        made_up::it_happened()?;
        assert_eq!(made_up::holding(&scratch, "lanterns")?, [] as [&str; 0]);
        Ok(())
    }

    #[test]
    fn the_file_says_until_the_first_sweep_has_ended_that_it_was_never_filled_whole() -> Tested {
        let mut scratch = made_up::search_index()?;
        let task = made_up::task("task-a", "Count the lanterns");
        scratch.hand_in(&task)?;
        scratch.sweep(DRIFT_ALLOWED)?.hand_in(&task)?;
        assert!(!scratch.was_filled_whole()?, "a sweep that was cut short fills nothing whole");

        let mut sweep = scratch.sweep(DRIFT_ALLOWED)?;
        sweep.hand_in(&task)?;
        sweep.end()?;
        assert!(scratch.was_filled_whole()?);
        Ok(())
    }

    #[test]
    fn a_sweep_that_fills_the_words_again_keeps_no_text_of_a_deleted_message() -> Tested {
        let mut scratch = made_up::search_index()?;
        let task = made_up::task("task-a", "Count the lanterns");
        scratch.hand_in(&task)?;
        made_up::rewrite(&mut scratch, "task-a", LEAST_DRIFT)?;

        let mut sweep = scratch.sweep(0.0)?;
        sweep.hand_in(&task)?;
        let deleted_meanwhile = made_up::comment("comment-a", "Seven lanterns were dark");
        sweep.hand_in(&deleted_meanwhile)?;
        sweep.hand_in(&made_up::deleted(deleted_meanwhile))?;
        sweep.hand_in(&made_up::deleted(made_up::comment("comment-b", "Eight lanterns were lit")))?;
        let kept: Vec<&String> = sweep.texts.iter().flat_map(HashMap::keys).collect();
        assert_eq!(kept, ["task-a"]);
        sweep.end()?;
        assert_eq!(made_up::holding(&scratch, "lanterns")?, ["task-a"]);
        Ok(())
    }

    /// Another process writes at the one hand-in of each sweep that fails.
    #[test]
    fn a_sweep_that_the_file_failed_is_not_ended_and_takes_nothing_out() -> Tested {
        let mut scratch = made_up::search_index()?;
        let task = made_up::task("task-a", "Count the lanterns");
        let relation = made_up::relation("relation-a", "worked_in", "task-a", "scope-quay");
        scratch.hand_in(&task)?;
        scratch.hand_in_relation(&relation)?;
        scratch.hand_in(&made_up::task("task-not-met", "Sell the lanterns"))?;
        scratch.conn.busy_timeout(Duration::ZERO)?;
        let another = made_up::another_connection(&scratch)?;

        let mut of_a_record = scratch.sweep(DRIFT_ALLOWED)?;
        another.execute_batch("BEGIN IMMEDIATE")?;
        assert!(of_a_record.hand_in(&VersionedRecord { version: b"2", ..task }).is_err());
        another.execute_batch("ROLLBACK")?;
        assert!(matches!(of_a_record.end(), Err(SearchIndexError::SweepFailed { .. })));

        let mut of_a_relation = scratch.sweep(DRIFT_ALLOWED)?;
        of_a_relation.hand_in(&task)?;
        another.execute_batch("BEGIN IMMEDIATE")?;
        assert!(of_a_relation.hand_in_relation(&VersionedRelation { version: b"2", ..relation }).is_err());
        another.execute_batch("ROLLBACK")?;
        assert!(matches!(of_a_relation.end(), Err(SearchIndexError::SweepFailed { .. })));

        assert_eq!(made_up::holding(&scratch, "lanterns")?, ["task-a", "task-not-met"]);
        assert_eq!(made_up::ties_of(&scratch, "task-a")?.len(), 1);
        assert!(!scratch.was_filled_whole()?, "and the first filling is still under way");
        Ok(())
    }

    #[test]
    fn what_could_not_be_read_keeps_its_words_and_its_ties_and_a_first_filling_ends_without_it() -> Tested {
        let mut scratch = made_up::search_index()?;
        let task = made_up::task("task-a", "Count the lanterns");
        scratch.hand_in(&made_up::comment_on_task("comment-unread", "Seven lanterns were dark", "task-a"))?;
        scratch.hand_in(&made_up::task("task-gone", "Sell the lanterns"))?;
        scratch.hand_in_relation(&made_up::relation("relation-unread", "worked_in", "task-a", "scope-quay"))?;
        scratch.hand_in_relation(&made_up::relation("relation-gone", "worked_in", "task-a", "scope-mole"))?;

        let mut sweep = scratch.sweep(DRIFT_ALLOWED)?;
        sweep.hand_in(&task)?;
        sweep.could_not_be_read("comment-unread");
        sweep.could_not_be_read("comment-that-is-not-held");
        sweep.relation_could_not_be_read("relation-unread");
        assert_eq!(sweep.end()?, Swept { records: 1, relations: 1 }, "what is gone goes all the same");

        assert_eq!(made_up::holding(&scratch, "lanterns")?, ["comment-unread", "task-a"]);
        let ties = [
            Tie { thing: "scope-quay".into(), kind: TieKind::WorkedIn },
            Tie { thing: "task-a".into(), kind: TieKind::Task },
        ];
        assert_eq!(made_up::ties_of(&scratch, "task-a")?, ties[..1]);
        assert_eq!(made_up::ties_of(&scratch, "comment-unread")?, ties, "its own, and that of its task");
        assert!(scratch.was_filled_whole()?);
        Ok(())
    }

    /// What is refused each time holds up neither the end of the sweep nor that of a first filling. What the file
    /// held of it stands: the words of the record, and the tie of the relation.
    #[test]
    fn a_first_filling_ends_though_a_record_and_a_relation_are_refused_and_what_was_held_of_them_stands() -> Tested {
        let mut scratch = made_up::search_index()?;
        let task = made_up::task("task-a", "Count the lanterns");
        let relation = made_up::relation("relation-a", "worked_in", "task-a", "scope-quay");
        scratch.hand_in(&task)?;
        scratch.hand_in_relation(&relation)?;
        scratch.conn.execute_batch(
            "CREATE TRIGGER no_record BEFORE INSERT ON record WHEN NEW.id = 'task-a'
             BEGIN SELECT RAISE(ABORT, 'refused by a test'); END;
             CREATE TRIGGER no_relation BEFORE INSERT ON relation_seen BEGIN SELECT RAISE(ABORT, 'refused by a test'); END;",
        )?;
        let mut sweep = scratch.sweep(DRIFT_ALLOWED)?;
        let fields = made_up::task("task-a", "Count the sails").fields;
        assert!(sweep.hand_in(&VersionedRecord { version: b"2", fields, ..task }).is_err());
        assert!(sweep.hand_in_relation(&VersionedRelation { status: "retracted", version: b"2", ..relation }).is_err());
        sweep.hand_in(&made_up::task("task-b", "Trim the lanterns"))?;
        assert_eq!(sweep.end()?, Swept { records: 0, relations: 0 });

        assert!(scratch.was_filled_whole()?);
        assert_eq!(made_up::holding(&scratch, "lanterns")?, ["task-a", "task-b"]);
        let on_the_quay = Tie { thing: "scope-quay".into(), kind: TieKind::WorkedIn };
        assert_eq!(made_up::ties_of(&scratch, "task-a")?, [on_the_quay]);
        Ok(())
    }

    #[test]
    fn a_relation_that_is_refused_is_in_the_store_all_the_same_and_keeps_its_tie() -> Tested {
        let mut scratch = made_up::search_index()?;
        let relation = made_up::relation("relation-a", "worked_in", "task-a", "scope-quay");
        scratch.hand_in_relation(&relation)?;
        scratch.conn.execute_batch(
            "CREATE TRIGGER refuses BEFORE INSERT ON relation_seen BEGIN SELECT RAISE(ABORT, 'refused by a test'); END",
        )?;
        let mut sweep = scratch.sweep(DRIFT_ALLOWED)?;
        assert!(sweep.hand_in_relation(&VersionedRelation { version: b"2", ..relation }).is_err());
        assert_eq!(sweep.end()?, Swept { records: 0, relations: 0 });
        assert_eq!(made_up::ties_of(&scratch, "task-a")?.len(), 1);
        Ok(())
    }

    #[test]
    fn a_sweep_that_is_never_ended_removes_nothing() -> Tested {
        let mut scratch = made_up::search_index()?;
        let met = made_up::task("task-met", "Count the lanterns");
        scratch.hand_in(&met)?;
        scratch.hand_in(&made_up::task("task-not-met", "Sell the lanterns"))?;
        scratch.hand_in_relation(&made_up::relation("relation-not-met", "worked_in", "task-met", "scope-quay"))?;

        let mut sweep = scratch.sweep(DRIFT_ALLOWED)?;
        sweep.hand_in(&met)?;
        drop(sweep);

        assert_eq!(made_up::holding(&scratch, "lanterns")?, ["task-met", "task-not-met"]);
        assert_eq!(made_up::ties_of(&scratch, "task-met")?.len(), 1);
        Ok(())
    }
}
