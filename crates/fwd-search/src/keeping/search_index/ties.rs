//! What a record is tied to: where its ties come from, the things of a record, and how many
//! records carry a thing.
//!
//! A tie says that a record is attached to a thing: the scope a task is worked in, the task a
//! comment is on, a decision a task cites. Ties come from three places:
//!
//! - a field of the record: its project, which is read where the record's row holds it, and a
//!   message's task, decision, scope and thread, and the scope a decision governs
//!   (`ties/from_record.rs`);
//! - a relation that holds and starts at the record (`handed_in/relation.rs`);
//! - the record's text (`ties/from_record.rs` too): a decision that its title or body names by its
//!   number, `D` and digits as a word (`word.rs`), counts as a decision cited. The number is what is
//!   kept, and the decision of that number in the record's own project is found when ties are read,
//!   so that the tie holds whichever of the two was handed in first.
//!
//! A record's things are its own ties and those of the record it is on, so that a comment on a
//! task worked in a scope carries the scope. They are worked out when they are asked for:
//! nothing inherited is stored, so nothing inherited goes stale.
//!
//! The reads below join with `CROSS JOIN`, which SQLite never reorders: each goes from the one
//! record or thing it is asked about to the rows an index finds for it. Left to order the joins
//! itself, in a file without statistics, SQLite scans every record to read the ties of one.

pub(super) mod from_record;
mod kind;

pub use kind::TieKind;

use super::SearchIndex;
use crate::{SearchIndexError, SearchReach};
use rusqlite::params;

/// A thing a record is attached to, and how.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tie {
    /// The id of what the field or the relation points at: a scope, a task, a decision, a message,
    /// an intention, a principal.
    pub thing: String,
    pub kind: TieKind,
}

/// A record's things: its project, its own ties and those of the record it is on, and the decisions
/// that the text of either names. What the record it is on is tied to may be the record itself, which is
/// left out. A decision named by its number never is: no decision is on anything, and its own number is not
/// among those its text names. `?1` is the record, `?2` the word for a decision cited, `?3` the word for a
/// project. With `?4` false it is the record's own ties alone, and the decisions its own text names.
const THINGS_OF: &str = "
    WITH source (record) AS (
        SELECT ?1
        UNION
        SELECT on_record FROM record WHERE id = ?1 AND on_record IS NOT NULL AND ?4
    )
    SELECT tie.thing, tie.kind
    FROM source CROSS JOIN tie ON tie.record = source.record
    WHERE tie.thing != ?1
    UNION
    SELECT decision.id, ?2
    FROM source
    CROSS JOIN named_decision ON named_decision.record = source.record
    CROSS JOIN record AS naming ON naming.id = named_decision.record
    CROSS JOIN record AS decision
        ON decision.project = naming.project AND decision.number = named_decision.number
    UNION
    SELECT project, ?3 FROM record WHERE id = ?1 AND ?4
    ORDER BY 1, 2";

/// How many records carry a thing: those tied to it, naming it or of it when it is a project, and
/// those that are on one of them. `?1` is the thing, `?2` the one project in reach or null for every project.
const RECORDS_CARRYING: &str = "
    WITH tied (record) AS (
        SELECT record FROM tie WHERE thing = ?1
        UNION
        SELECT naming.id
        FROM record AS decision
        CROSS JOIN named_decision ON named_decision.number = decision.number
        CROSS JOIN record AS naming ON naming.id = named_decision.record AND naming.project = decision.project
        WHERE decision.id = ?1
        UNION
        SELECT id FROM record WHERE project = ?1
    )
    SELECT count(*) FROM (
        SELECT record.id FROM tied CROSS JOIN record ON record.id = tied.record
        WHERE record.id != ?1 AND (?2 IS NULL OR record.project = ?2)
        UNION
        SELECT record.id FROM tied CROSS JOIN record ON record.on_record = tied.record
        WHERE record.id != ?1 AND (?2 IS NULL OR record.project = ?2)
    )";

/// The messages that are on a thing, by any of the ties that say so. `?1` is the thing, `?2` to `?5` the
/// words for those ties.
const MESSAGES_ON: &str = "SELECT DISTINCT record FROM tie WHERE thing = ?1 AND kind IN (?2, ?3, ?4, ?5)";

impl SearchIndex {
    /// The messages that are on `thing`: the comments on a task or an intention, the replies in a
    /// question's thread, whatever else they are on. A deleted comment is among them while its relation to what
    /// it concerns stands, which does no harm where these are left out of an answer: none has a deleted comment.
    pub(crate) fn messages_on(&self, thing: &str) -> Result<Vec<String>, SearchIndexError> {
        let [task, decision, thread, concerns] = TieKind::OF_A_MESSAGE_ON_A_THING.map(TieKind::word);
        self.reading(|conn| {
            conn.prepare_cached(MESSAGES_ON)?
                .query_map([thing, task, decision, thread, concerns], |row| row.get(0))?
                .collect()
        })
    }

    /// The things of `record`: its project, its own ties and those of the record it is on, each once for
    /// each way it is attached, by thing. A record is not one of its own things.
    pub fn things_of(&self, record: &str) -> Result<Vec<Tie>, SearchIndexError> {
        self.ties(record, true)
    }

    /// The ties of `record` itself: neither its project nor what it carries of the record it is on.
    pub(crate) fn own_ties_of(&self, record: &str) -> Result<Vec<Tie>, SearchIndexError> {
        self.ties(record, false)
    }

    fn ties(&self, record: &str, with_what_it_carries: bool) -> Result<Vec<Tie>, SearchIndexError> {
        let (cites, project) = (TieKind::Cites.word(), TieKind::Project.word());
        self.reading(|conn| {
            conn.prepare_cached(THINGS_OF)?
                .query_map(params![record, cites, project, with_what_it_carries], |row| {
                    Ok(Tie { thing: row.get(0)?, kind: row.get(1)? })
                })?
                .collect()
        })
    }

    /// How many records in `reach` carry `thing`, counted as [`Self::things_of`] gives a record
    /// its things: the records tied to it, and the records that are on one of those.
    pub fn records_carrying(&self, thing: &str, reach: SearchReach<'_>) -> Result<usize, SearchIndexError> {
        self.reading(|conn| {
            conn.prepare_cached(RECORDS_CARRYING)?.query_row(params![thing, reach.only_project()], |row| row.get(0))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keeping::search_index::handed_in::record::VersionedRecord;
    use crate::keeping::search_index::handed_in::relation::VersionedRelation;
    use crate::keeping::search_index::made_up::{self, About, Tested, PROJECT};

    #[test]
    fn no_read_of_ties_reads_a_whole_table() -> Tested {
        let scratch = made_up::search_index()?;
        made_up::assert_read_by_index(
            &scratch,
            THINGS_OF,
            &["source", "CONSTANT ROW"],
            &["tie_record", "record_decision_number"],
        )?;
        let by = ["tie_thing", "named_decision_number", "record_project", "record_on_record"];
        made_up::assert_read_by_index(&scratch, RECORDS_CARRYING, &["tied", "(subquery"], &by)?;
        made_up::assert_read_by_index(&scratch, MESSAGES_ON, &[], &["tie_thing"])?;
        Ok(())
    }

    fn tie(thing: &str, kind: TieKind) -> Tie {
        Tie { thing: thing.to_owned(), kind }
    }

    #[test]
    fn a_tie_of_a_kind_that_this_build_does_not_know_is_an_error() -> Tested {
        let mut scratch = made_up::search_index()?;
        scratch.hand_in(&made_up::task("task-a", "Count the lanterns"))?;
        made_up::another_connection(&scratch)?
            .execute("INSERT INTO tie (record, thing, kind) VALUES ('task-a', 'task-b', 'moored_to')", [])?;
        let ties = scratch.things_of("task-a");
        assert!(matches!(&ties, Err(error) if error.to_string().contains("`moored_to` is no kind of tie")), "{ties:?}");
        Ok(())
    }

    #[test]
    fn a_comment_carries_the_ties_of_the_task_it_is_on() -> Tested {
        let mut scratch = made_up::search_index()?;
        scratch.hand_in(&made_up::decision("decision-7", 7, "Lanterns are counted at dusk"))?;
        scratch.hand_in(&made_up::task("task-a", "Count the lanterns as D7 says"))?;
        scratch.hand_in_relation(&made_up::relation("relation-a", "worked_in", "task-a", "scope-quay"))?;
        scratch.hand_in(&made_up::comment_on_task("comment-a", "Seven were dark", "task-a"))?;

        assert_eq!(
            made_up::ties_of(&scratch, "comment-a")?,
            [tie("decision-7", TieKind::Cites), tie("scope-quay", TieKind::WorkedIn), tie("task-a", TieKind::Task)]
        );
        assert_eq!(
            made_up::ties_of(&scratch, "task-a")?,
            [tie("decision-7", TieKind::Cites), tie("scope-quay", TieKind::WorkedIn)],
            "the task has its own ties, and none of its comment's"
        );
        Ok(())
    }

    #[test]
    fn a_decision_cited_and_named_by_one_record_is_one_tie() -> Tested {
        let mut scratch = made_up::search_index()?;
        scratch.hand_in(&made_up::decision("decision-7", 7, "Lanterns are counted at dusk"))?;
        scratch.hand_in(&made_up::task("task-a", "Count the lanterns as D7 says"))?;
        let cites = made_up::relation("relation-a", "cites", "task-a", "decision-7");
        scratch.hand_in_relation(&cites)?;

        assert_eq!(made_up::ties_of(&scratch, "task-a")?, [tie("decision-7", TieKind::Cites)]);
        assert_eq!(scratch.records_carrying("decision-7", SearchReach::of(PROJECT))?, 1);

        scratch.hand_in_relation(&VersionedRelation { status: "retracted", version: b"2", ..cites })?;
        assert_eq!(
            made_up::ties_of(&scratch, "task-a")?,
            [tie("decision-7", TieKind::Cites)],
            "the text names it still"
        );
        Ok(())
    }

    #[test]
    fn a_number_names_a_decision_of_the_records_own_project_only() -> Tested {
        let mut scratch = made_up::search_index()?;
        scratch.hand_in(&made_up::decision("decision-7-here", 7, "Lanterns are counted at dusk"))?;
        let elsewhere = VersionedRecord {
            project: "project-b",
            ..made_up::decision("decision-7-elsewhere", 7, "Sails are mended")
        };
        scratch.hand_in(&elsewhere)?;
        scratch.hand_in(&made_up::task("task-a", "Count the lanterns as D7 says"))?;

        assert_eq!(made_up::ties_of(&scratch, "task-a")?, [tie("decision-7-here", TieKind::Cites)]);
        assert_eq!(scratch.records_carrying("decision-7-elsewhere", SearchReach::of(PROJECT).widened())?, 0);
        Ok(())
    }

    #[test]
    fn the_count_of_a_thing_includes_the_comments_on_what_is_tied_to_it() -> Tested {
        let mut scratch = made_up::search_index()?;
        scratch.hand_in(&made_up::task("task-here", "Count the lanterns"))?;
        scratch
            .hand_in(&VersionedRecord { project: "project-b", ..made_up::task("task-elsewhere", "Mend the sails") })?;
        scratch.hand_in(&made_up::task("task-in-no-scope", "Sweep the quay"))?;
        scratch.hand_in_relation(&made_up::relation("relation-a", "worked_in", "task-here", "scope-quay"))?;
        scratch.hand_in_relation(&made_up::relation("relation-b", "worked_in", "task-elsewhere", "scope-quay"))?;
        scratch.hand_in(&made_up::comment_on_task("comment-a", "Seven were dark", "task-here"))?;
        let the_scope_too = About { task: Some("task-here"), scope: Some("scope-quay"), ..About::default() };
        scratch.hand_in(&made_up::about(made_up::comment("comment-b", "Eight are lit"), the_scope_too))?;
        let elsewhere = made_up::comment_on_task("comment-c", "Two are torn", "task-elsewhere");
        scratch.hand_in(&VersionedRecord { project: "project-b", ..elsewhere })?;
        scratch.hand_in(&made_up::comment_on_task("comment-d", "It is swept", "task-in-no-scope"))?;

        let here = SearchReach::of(PROJECT);
        assert_eq!(scratch.records_carrying("scope-quay", here)?, 3, "the task and its two comments, each once");
        assert_eq!(scratch.records_carrying("scope-quay", here.widened())?, 5, "and those of the other project");
        assert_eq!(scratch.records_carrying("task-here", here)?, 2, "its comments carry the task, and it does not");
        for record in ["task-here", "comment-a", "comment-b"] {
            let things = made_up::ties_of(&scratch, record)?;
            assert!(
                things.iter().any(|tie| tie.thing == "scope-quay"),
                "{record} is counted as it carries: {things:?}"
            );
        }
        Ok(())
    }

    #[test]
    fn a_message_is_on_the_question_whose_thread_it_is_in_and_on_the_intention_it_concerns() -> Tested {
        let mut scratch = made_up::search_index()?;
        let message = |id: &'static str, task, decision, thread| {
            let about = About { task, decision, scope: Some("scope-quay"), thread };
            made_up::about(made_up::comment(id, "Seven were dark"), about)
        };
        // fwd gives a reply its question's task and decision.
        scratch.hand_in(&message("reply", Some("task-a"), Some("decision-a"), Some("question-a")))?;
        scratch.hand_in(&message("on-an-intention", None, None, None))?;
        scratch.hand_in_relation(&made_up::relation("relation-a", "concerns", "on-an-intention", "intention-a"))?;
        scratch.hand_in_relation(&made_up::relation("relation-b", "mention", "on-an-intention", "task-a"))?;
        for (thing, messages) in [
            ("task-a", &["reply"][..]),
            ("decision-a", &["reply"]),
            ("question-a", &["reply"]),
            ("intention-a", &["on-an-intention"]),
            ("scope-quay", &[]),
        ] {
            assert_eq!(scratch.messages_on(thing)?, messages, "{thing}");
        }
        Ok(())
    }

    #[test]
    fn a_records_project_is_one_of_its_things_and_is_carried_by_every_record_of_it() -> Tested {
        let mut scratch = made_up::search_index()?;
        scratch.hand_in(&made_up::task("task-a", "Count the lanterns"))?;
        scratch.hand_in(&made_up::comment_on_task("comment-a", "Seven were dark", "task-a"))?;
        scratch.hand_in(&VersionedRecord { project: "project-b", ..made_up::task("task-b", "Mend the sails") })?;

        assert_eq!(
            scratch.things_of("comment-a")?,
            [tie(PROJECT, TieKind::Project), tie("task-a", TieKind::Task)],
            "once, though the task it is on is of the project too"
        );
        assert_eq!(scratch.things_of("task-b")?, [tie("project-b", TieKind::Project)]);
        let here = SearchReach::of(PROJECT);
        assert_eq!(scratch.records_carrying(PROJECT, here)?, 2);
        assert_eq!(scratch.records_carrying("project-b", here)?, 0);
        assert_eq!(scratch.records_carrying("project-b", here.widened())?, 1);
        Ok(())
    }

    #[test]
    fn a_record_is_not_one_of_its_own_things() -> Tested {
        let mut scratch = made_up::search_index()?;
        // A question about a decision that was ruled in that question's own context: the
        // question is on the decision, and the decision cites the question.
        scratch.hand_in(&made_up::decision("decision-7", 7, "Lanterns are counted at dusk"))?;
        let on_it = About { decision: Some("decision-7"), thread: Some("question-a"), ..About::default() };
        scratch.hand_in(&made_up::about(made_up::question("question-a", "When are the lanterns counted?"), on_it))?;
        scratch.hand_in_relation(&made_up::relation("relation-a", "cites", "decision-7", "question-a"))?;

        assert_eq!(made_up::ties_of(&scratch, "question-a")?, [tie("decision-7", TieKind::Decision)]);
        assert_eq!(made_up::ties_of(&scratch, "decision-7")?, [tie("question-a", TieKind::Cites)]);
        assert_eq!(scratch.records_carrying("question-a", SearchReach::of(PROJECT))?, 1, "the decision alone");
        assert_eq!(made_up::on(&scratch, "question-a")?.as_deref(), Some("decision-7"));
        Ok(())
    }

    #[test]
    fn a_relation_counts_once_its_record_is_there_whichever_was_handed_in_first() -> Tested {
        let mut scratch = made_up::search_index()?;
        let here = SearchReach::of(PROJECT);
        scratch.hand_in_relation(&made_up::relation("relation-a", "worked_in", "task-after", "scope-quay"))?;
        assert_eq!(scratch.records_carrying("scope-quay", here)?, 0, "no record is there to carry it");
        scratch.hand_in(&made_up::task("task-after", "Count the lanterns"))?;
        assert_eq!(scratch.records_carrying("scope-quay", here)?, 1);

        scratch.hand_in(&made_up::task("task-before", "Sweep the quay"))?;
        scratch.hand_in_relation(&made_up::relation("relation-b", "worked_in", "task-before", "scope-quay"))?;
        assert_eq!(scratch.records_carrying("scope-quay", here)?, 2);
        for task in ["task-after", "task-before"] {
            assert_eq!(made_up::ties_of(&scratch, task)?, [tie("scope-quay", TieKind::WorkedIn)], "{task}");
        }
        Ok(())
    }
}
