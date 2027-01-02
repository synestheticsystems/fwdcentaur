//! A relation as it is handed to the search index, and the comparison of versions that writes what
//! it gives only when it changed.
//!
//! In fwd a relation is an entity of its own, so a change to one does not change the record it
//! starts from. It is handed in by itself, with a version of its own, and compared as a record is.

use super::Handed;
use crate::keeping::search_index::replacements;
use crate::keeping::search_index::ties::TieKind;
use crate::{SearchIndex, SearchIndexError};
use fwd_core::model::RelationKind;
use rusqlite::{params, Connection, OptionalExtension, Transaction};

/// A relation as its caller read it from the store, at the version it had there.
#[derive(Debug, Clone, Copy)]
pub struct VersionedRelation<'a> {
    pub id: &'a str,
    /// fwd's word for its kind, as the store holds it. A relation of a kind that gives neither a
    /// tie nor a replacement is not held.
    pub kind: &'a str,
    /// The record it starts at.
    pub from: &'a str,
    /// The thing it ends at.
    pub to: &'a str,
    /// fwd's word for its status, as the store holds it.
    pub status: &'a str,
    /// Whatever its caller says the relation's version is, as for a record.
    pub version: &'a [u8],
}

/// The statuses a relation holds in, as fwd stores them (`fwd_core::model::RelationStatus`). A relation is
/// handed in with its kind and its status as texts, which may be of a build that has others.
const ACCEPTED: &str = "accepted";
const RESOLVED: &str = "resolved";

/// What a relation gives while it holds, by its kind.
enum Gives {
    /// A tie from the record it starts at to the thing it ends at.
    Tie(TieKind),
    /// That the record it starts at replaced the one it ends at.
    Replacement,
}

impl Gives {
    /// None for a kind that gives neither, one that only another build knows among them.
    fn of(kind: &str) -> Option<Gives> {
        let tie = match kind.parse().ok()? {
            RelationKind::Supersedes => return Some(Gives::Replacement),
            RelationKind::Cites => TieKind::Cites,
            RelationKind::Concerns => TieKind::Concerns,
            RelationKind::DependsOn => TieKind::DependsOn,
            RelationKind::DiscoveredFrom => TieKind::DiscoveredFrom,
            RelationKind::Mention => TieKind::Mention,
            RelationKind::MotivatedBy => TieKind::MotivatedBy,
            RelationKind::RelatesTo => TieKind::RelatesTo,
            RelationKind::StepOf => TieKind::StepOf,
            RelationKind::SubtaskOf => TieKind::SubtaskOf,
            RelationKind::WorkedIn => TieKind::WorkedIn,
            // The last three end at a principal, which no searcher stands on.
            RelationKind::Duplicates
            | RelationKind::AnchoredAt
            | RelationKind::AssignedTo
            | RelationKind::AttachedTo
            | RelationKind::TouchedBy => return None,
        };
        Some(Gives::Tie(tie))
    }

    /// Whether a relation in `status` holds: accepted, or, for a step, checked as well, since a
    /// checked step is still a step of its task (`fwd_core::rules::holds`).
    fn holds_in(&self, status: &str) -> bool {
        status == ACCEPTED || (matches!(self, Gives::Tie(TieKind::StepOf)) && status == RESOLVED)
    }
}

impl SearchIndex {
    /// Hands `relation` in as it stands in the store. With the version the search index holds for
    /// it, nothing is written. With another, one transaction writes what it gives while it holds,
    /// a tie or a replacement, and takes that away once it no longer holds.
    pub fn hand_in_relation(&mut self, relation: &VersionedRelation<'_>) -> Result<Handed, SearchIndexError> {
        if self.reading(|conn| is_level(conn, relation))? {
            return Ok(Handed::Unchanged);
        }
        self.writing(|tx| hand_in(tx, relation))
    }
}

/// Whether the search index holds `relation` as it is handed in: with its version, or not at all for
/// one of a kind that gives nothing.
fn is_level(conn: &Connection, relation: &VersionedRelation<'_>) -> rusqlite::Result<bool> {
    let seen: Option<Vec<u8>> = conn
        .prepare_cached("SELECT version FROM relation_seen WHERE relation = ?1")?
        .query_row([relation.id], |row| row.get(0))
        .optional()?;
    Ok(if Gives::of(relation.kind).is_none() { seen.is_none() } else { seen.as_deref() == Some(relation.version) })
}

fn hand_in(tx: &Transaction<'_>, relation: &VersionedRelation<'_>) -> rusqlite::Result<Handed> {
    if is_level(tx, relation)? {
        return Ok(Handed::Unchanged);
    }
    forget(tx, relation.id)?;
    let Some(gives) = Gives::of(relation.kind) else {
        // A kind is a field that can be set again: this one was seen under another.
        return Ok(Handed::TakenOut);
    };
    if gives.holds_in(relation.status) {
        match gives {
            Gives::Tie(kind) => {
                tx.prepare_cached("INSERT INTO tie (record, thing, kind, relation) VALUES (?1, ?2, ?3, ?4)")?
                    .execute(params![relation.from, relation.to, kind.word(), relation.id])?;
            }
            Gives::Replacement => replacements::write(tx, relation)?,
        }
    }
    tx.prepare_cached("INSERT INTO relation_seen (relation, version) VALUES (?1, ?2)")?
        .execute(params![relation.id, relation.version])?;
    Ok(Handed::Written)
}

/// `?1` is the relation. It is run for every relation that is written, so it must find its row by
/// an index.
const FORGET_TIE: &str = "DELETE FROM tie WHERE relation = ?1";

/// Forgets a relation: what it gave, and that it was seen.
pub(super) fn forget(tx: &Transaction<'_>, relation: &str) -> rusqlite::Result<()> {
    tx.prepare_cached(FORGET_TIE)?.execute([relation])?;
    replacements::forget(tx, relation)?;
    tx.prepare_cached("DELETE FROM relation_seen WHERE relation = ?1")?.execute([relation])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keeping::search_index::made_up::{self, Tested};
    use crate::keeping::search_index::ties::Tie;
    use fwd_core::model::RelationStatus;
    use fwd_core::rules;

    fn worked_in(thing: &str) -> Tie {
        Tie { thing: thing.to_owned(), kind: TieKind::WorkedIn }
    }

    #[test]
    fn a_relation_handed_in_twice_with_one_version_is_written_once() -> Tested {
        let mut scratch = made_up::search_index()?;
        let relation = made_up::relation("relation-a", "worked_in", "task-a", "scope-quay");
        assert_eq!(scratch.hand_in_relation(&relation)?, Handed::Written);
        let written = scratch.conn.total_changes();

        assert_eq!(scratch.hand_in_relation(&relation)?, Handed::Unchanged);
        assert_eq!(scratch.conn.total_changes(), written, "the second time changes no row of any table");
        assert_eq!(made_up::ties_of(&scratch, "task-a")?, [worked_in("scope-quay")]);
        Ok(())
    }

    #[test]
    fn the_tie_of_a_relation_is_found_by_an_index() -> Tested {
        let scratch = made_up::search_index()?;
        made_up::assert_read_by_index(&scratch, FORGET_TIE, &[], &["tie_relation"])?;
        Ok(())
    }

    #[test]
    fn a_relation_that_another_process_writes_first_is_written_once() -> Tested {
        let mut scratch = made_up::search_index()?;
        let another = made_up::another_connection(&scratch)?;
        made_up::just_before("BEGIN IMMEDIATE", &mut scratch, move || {
            another.execute_batch(
                "INSERT INTO tie (record, thing, kind, relation) VALUES ('task-a', 'scope-quay', 'worked_in', 'relation-a');
                 INSERT INTO relation_seen (relation, version) VALUES ('relation-a', x'31');",
            )
        });
        let relation = made_up::relation("relation-a", "worked_in", "task-a", "scope-quay");
        assert_eq!(scratch.hand_in_relation(&relation)?, Handed::Unchanged);
        made_up::it_happened()?;
        assert_eq!(made_up::ties_of(&scratch, "task-a")?, [worked_in("scope-quay")]);
        Ok(())
    }

    #[test]
    fn a_relation_that_no_longer_holds_takes_its_tie_away() -> Tested {
        let mut scratch = made_up::search_index()?;
        let relation = made_up::relation("relation-a", "worked_in", "task-a", "scope-quay");
        scratch.hand_in_relation(&relation)?;
        scratch.hand_in_relation(&made_up::relation("relation-b", "worked_in", "task-a", "scope-mole"))?;

        let retracted = VersionedRelation { status: "retracted", version: b"2", ..relation };
        assert_eq!(scratch.hand_in_relation(&retracted)?, Handed::Written);
        assert_eq!(made_up::ties_of(&scratch, "task-a")?, [worked_in("scope-mole")], "its tie is gone, and no other");
        assert_eq!(scratch.hand_in_relation(&retracted)?, Handed::Unchanged, "and it is still compared by its version");

        let accepted_again = VersionedRelation { version: b"3", ..relation };
        scratch.hand_in_relation(&accepted_again)?;
        assert_eq!(made_up::ties_of(&scratch, "task-a")?, [worked_in("scope-mole"), worked_in("scope-quay")]);
        Ok(())
    }

    #[test]
    fn a_tie_that_two_relations_give_stays_while_one_of_them_holds() -> Tested {
        let mut scratch = made_up::search_index()?;
        let first = made_up::relation("relation-a", "worked_in", "task-a", "scope-quay");
        scratch.hand_in_relation(&first)?;
        scratch.hand_in_relation(&made_up::relation("relation-b", "worked_in", "task-a", "scope-quay"))?;
        assert_eq!(made_up::ties_of(&scratch, "task-a")?, [worked_in("scope-quay")], "one thing, tied once");

        scratch.hand_in_relation(&VersionedRelation { status: "retracted", version: b"2", ..first })?;
        assert_eq!(made_up::ties_of(&scratch, "task-a")?, [worked_in("scope-quay")]);
        Ok(())
    }

    #[test]
    fn a_relation_of_each_kind_that_ties_is_a_tie_of_that_kind() -> Tested {
        let mut scratch = made_up::search_index()?;
        let kinds = [
            ("cites", TieKind::Cites),
            ("concerns", TieKind::Concerns),
            ("depends_on", TieKind::DependsOn),
            ("discovered_from", TieKind::DiscoveredFrom),
            ("mention", TieKind::Mention),
            ("motivated_by", TieKind::MotivatedBy),
            ("relates_to", TieKind::RelatesTo),
            ("step_of", TieKind::StepOf),
            ("subtask_of", TieKind::SubtaskOf),
            ("worked_in", TieKind::WorkedIn),
        ];
        for (word, _) in kinds {
            let (id, thing) = (format!("relation-{word}"), format!("thing-{word}"));
            scratch.hand_in_relation(&made_up::relation(&id, word, "record-a", &thing))?;
        }
        let expected: Vec<Tie> =
            kinds.iter().map(|(word, kind)| Tie { thing: format!("thing-{word}"), kind: *kind }).collect();
        assert_eq!(made_up::ties_of(&scratch, "record-a")?, expected);

        // A field's word is no relation's, no other kind of relation ties anything, and another build may have kinds
        // that this one does not know.
        let no_ties = [
            "task",
            "decision",
            "scope",
            "thread",
            "duplicates",
            "anchored_at",
            "assigned_to",
            "attached_to",
            "touched_by",
            "moored_at",
        ];
        for word in no_ties {
            let id = format!("relation-{word}");
            scratch.hand_in_relation(&made_up::relation(&id, word, "record-b", "thing-b"))?;
        }
        assert_eq!(made_up::ties_of(&scratch, "record-b")?, [] as [Tie; 0]);
        Ok(())
    }

    #[test]
    fn a_checked_step_is_still_a_tie() -> Tested {
        let mut scratch = made_up::search_index()?;
        let step = made_up::relation("relation-a", "step_of", "comment-a", "task-a");
        scratch.hand_in_relation(&VersionedRelation { status: "resolved", ..step })?;
        assert_eq!(made_up::ties_of(&scratch, "comment-a")?, [Tie { thing: "task-a".into(), kind: TieKind::StepOf }]);

        // Checked is a step's status alone, and a step that is neither accepted nor checked is none.
        let cites = made_up::relation("relation-b", "cites", "task-a", "decision-7");
        scratch.hand_in_relation(&VersionedRelation { status: "resolved", ..cites })?;
        assert_eq!(made_up::ties_of(&scratch, "task-a")?, [] as [Tie; 0]);
        for (version, status) in [(b"2", "proposed"), (b"3", "rejected"), (b"4", "retracted")] {
            scratch.hand_in_relation(&VersionedRelation { status, version, ..step })?;
            assert_eq!(made_up::ties_of(&scratch, "comment-a")?, [] as [Tie; 0], "{status}");
        }
        Ok(())
    }

    #[test]
    fn a_relation_that_gives_something_holds_here_where_it_holds_by_the_cores_rule() {
        for kind in [
            RelationKind::Cites,
            RelationKind::Concerns,
            RelationKind::DependsOn,
            RelationKind::DiscoveredFrom,
            RelationKind::Mention,
            RelationKind::MotivatedBy,
            RelationKind::RelatesTo,
            RelationKind::StepOf,
            RelationKind::SubtaskOf,
            RelationKind::Supersedes,
            RelationKind::WorkedIn,
        ] {
            let gives = Gives::of(&kind.to_string()).unwrap_or_else(|| panic!("{kind} gives nothing"));
            for status in [
                RelationStatus::Proposed,
                RelationStatus::Accepted,
                RelationStatus::Retracted,
                RelationStatus::Rejected,
                RelationStatus::Resolved,
            ] {
                assert_eq!(gives.holds_in(&status.to_string()), rules::holds(kind, status), "{kind}, {status}");
            }
        }
    }

    #[test]
    fn a_relation_of_a_kind_that_gives_nothing_is_not_held() -> Tested {
        let mut scratch = made_up::search_index()?;
        let duplicates = made_up::relation("relation-a", "duplicates", "task-a", "task-b");
        let before = scratch.conn.total_changes();
        assert_eq!(scratch.hand_in_relation(&duplicates)?, Handed::Unchanged);
        assert_eq!(scratch.conn.total_changes(), before, "nothing of it is written");

        let depends = VersionedRelation { kind: "depends_on", version: b"2", ..duplicates };
        scratch.hand_in_relation(&depends)?;
        assert_eq!(made_up::ties_of(&scratch, "task-a")?.len(), 1);
        let duplicates_again = VersionedRelation { version: b"3", ..duplicates };
        assert_eq!(
            scratch.hand_in_relation(&duplicates_again)?,
            Handed::TakenOut,
            "its kind was set to one that gives nothing"
        );
        assert_eq!(made_up::ties_of(&scratch, "task-a")?, [] as [Tie; 0]);
        assert_eq!(scratch.hand_in_relation(&duplicates_again)?, Handed::Unchanged);
        Ok(())
    }
}
