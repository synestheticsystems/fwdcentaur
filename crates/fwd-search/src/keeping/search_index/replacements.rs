//! Which decision replaced which: what a `supersedes` relation gives while it holds, from the newer
//! decision to the older.
//!
//! It is no tie. A replaced decision is no thing of the one that replaced it by that relation, so
//! it lends nothing to what a result shares with a searcher. It is held so that a search can give
//! a replaced decision's line to the decision in force.

use super::handed_in::relation::VersionedRelation;
use super::SearchIndex;
use crate::{SearchIndexError, SearchedKind};
use rusqlite::{params, OptionalExtension, Transaction};

/// The decision that replaced a decision. Two may have, and the one with the highest number was ruled
/// last. `?1` is the older decision, `?2` the word for the kind decision.
const REPLACEMENT_OF: &str = "
    SELECT newer.id
    FROM replacement
    CROSS JOIN record AS older ON older.id = replacement.older AND older.kind = ?2
    CROSS JOIN record AS newer ON newer.id = replacement.newer AND newer.kind = ?2
    WHERE replacement.older = ?1
    ORDER BY newer.number DESC, newer.id
    LIMIT 1";

impl SearchIndex {
    /// The decision that replaced `decision`: one with a `supersedes` relation that holds to it, and
    /// of several the one with the highest number.
    pub(crate) fn replacement_of(&self, decision: &str) -> Result<Option<String>, SearchIndexError> {
        self.reading(|conn| {
            conn.prepare_cached(REPLACEMENT_OF)?
                .query_row([decision, SearchedKind::Decision.word()], |row| row.get(0))
                .optional()
        })
    }
}

/// Writes that the record `relation` starts at replaced the one it ends at.
pub(super) fn write(tx: &Transaction<'_>, relation: &VersionedRelation<'_>) -> rusqlite::Result<()> {
    tx.prepare_cached("INSERT INTO replacement (newer, older, relation) VALUES (?1, ?2, ?3)")?.execute(params![
        relation.from,
        relation.to,
        relation.id
    ])?;
    Ok(())
}

/// Forgets the replacement that the relation `relation` gave.
pub(super) fn forget(tx: &Transaction<'_>, relation: &str) -> rusqlite::Result<()> {
    tx.prepare_cached("DELETE FROM replacement WHERE relation = ?1")?.execute([relation])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keeping::search_index::made_up::{self, Tested, PROJECT};
    use crate::keeping::search_index::ties::Tie;
    use crate::SearchReach;

    #[test]
    fn no_read_of_replacements_reads_a_whole_table() -> Tested {
        let scratch = made_up::search_index()?;
        made_up::assert_read_by_index(&scratch, REPLACEMENT_OF, &[], &["replacement_older"])?;
        Ok(())
    }

    #[test]
    fn a_decision_that_replaced_another_is_held_and_neither_is_a_thing_of_the_other() -> Tested {
        let mut scratch = made_up::search_index()?;
        scratch.hand_in(&made_up::decision("decision-7", 7, "Lanterns are counted at dusk"))?;
        scratch.hand_in(&made_up::decision("decision-8", 8, "Lanterns are counted at dawn"))?;
        scratch.hand_in(&made_up::task("task-old", "Count the lanterns"))?;
        scratch.hand_in(&made_up::task("task-new", "Count the lanterns again"))?;
        let supersedes = made_up::relation("relation-a", "supersedes", "decision-8", "decision-7");
        scratch.hand_in_relation(&supersedes)?;
        for (id, newer, older) in [
            ("relation-b", "task-new", "task-old"),
            ("relation-c", "decision-8", "task-old"),
            ("relation-d", "task-new", "decision-7"),
        ] {
            scratch.hand_in_relation(&made_up::relation(id, "supersedes", newer, older))?;
        }

        assert_eq!(scratch.replacement_of("decision-7")?.as_deref(), Some("decision-8"), "a task replaces no decision");
        assert_eq!(scratch.replacement_of("decision-8")?, None, "and the newer one is replaced by none");
        assert_eq!(scratch.replacement_of("task-old")?, None, "a decision replaces no task");
        for decision in ["decision-7", "decision-8"] {
            assert_eq!(made_up::ties_of(&scratch, decision)?, [] as [Tie; 0], "{decision}");
            assert_eq!(scratch.records_carrying(decision, SearchReach::of(PROJECT))?, 0, "{decision}");
        }

        scratch.hand_in_relation(&VersionedRelation { status: "retracted", version: b"2", ..supersedes })?;
        assert_eq!(scratch.replacement_of("decision-7")?, None, "one that no longer holds replaces nothing");
        Ok(())
    }

    #[test]
    fn a_replacement_that_two_relations_give_is_one_and_stays_while_one_of_them_holds() -> Tested {
        let mut scratch = made_up::search_index()?;
        scratch.hand_in(&made_up::decision("decision-7", 7, "Lanterns are counted at dusk"))?;
        scratch.hand_in(&made_up::decision("decision-8", 8, "Lanterns are counted at dawn"))?;
        let first = made_up::relation("relation-a", "supersedes", "decision-8", "decision-7");
        let second = VersionedRelation { id: "relation-b", ..first };
        scratch.hand_in_relation(&first)?;
        scratch.hand_in_relation(&second)?;
        assert_eq!(scratch.replacement_of("decision-7")?.as_deref(), Some("decision-8"));

        scratch.hand_in_relation(&VersionedRelation { status: "retracted", version: b"2", ..first })?;
        assert_eq!(scratch.replacement_of("decision-7")?.as_deref(), Some("decision-8"));
        scratch.hand_in_relation(&VersionedRelation { status: "retracted", version: b"2", ..second })?;
        assert_eq!(scratch.replacement_of("decision-7")?, None);
        Ok(())
    }

    #[test]
    fn of_several_that_replaced_a_decision_the_one_with_the_highest_number_is_taken() -> Tested {
        let mut scratch = made_up::search_index()?;
        for (id, number) in [("decision-7", 7), ("decision-a", 10), ("decision-b", 11), ("decision-c", 9)] {
            scratch.hand_in(&made_up::decision(id, number, "Lanterns are counted"))?;
        }
        for id in ["decision-a", "decision-b", "decision-c"] {
            scratch.hand_in_relation(&made_up::relation(id, "supersedes", id, "decision-7"))?;
        }
        assert_eq!(scratch.replacement_of("decision-7")?.as_deref(), Some("decision-b"));
        Ok(())
    }
}
