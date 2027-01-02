//! What the reads of a project's graph select: the predicates they are built from, and the whole
//! selections that a read and its live form share, so that the two cannot come apart. None names a
//! project: [`ProjectGraph`](super::ProjectGraph) adds its own to what is one project's.

use crate::model::*;
use crate::ops::{ASKS_KEY, ASKS_PROJECT};
use crate::query::{comparing, selecting, with_id, with_ids, with_string};
use ankurah::ankql::ast::{ComparisonOperator, Expr, Parsed, PathExpr, Predicate, Selection};
use ankurah::{EntityId, Value};
use std::collections::BTreeSet;

/// `<field> = <value>` ([`comparing`]).
pub(super) fn equals(field: &str, value: Value) -> Predicate<Parsed> {
    comparing(field, ComparisonOperator::Equal, value)
}

/// `<field> IN (<ids>)`, each id a typed literal, as [`comparing`] gives one; no id is among none,
/// since `IN ()` is no predicate the query language reads.
pub(super) fn among(field: &str, ids: &BTreeSet<EntityId>) -> Predicate<Parsed> {
    any_of(field, ids.iter().map(|id| Value::Ref(*id)))
}

/// `<field> IN (<texts>)`, as [`among`] gives it of ids.
pub(super) fn among_texts(field: &str, texts: impl IntoIterator<Item = String>) -> Predicate<Parsed> {
    any_of(field, texts.into_iter().map(Value::String))
}

fn any_of(field: &str, values: impl Iterator<Item = Value>) -> Predicate<Parsed> {
    let values: Vec<_> = values.map(Expr::Literal).collect();
    if values.is_empty() {
        return Predicate::False;
    }
    Predicate::Comparison {
        left: Box::new(Expr::Path(PathExpr::simple(field))),
        operator: ComparisonOperator::In,
        right: Box::new(Expr::ExprList(values)),
    }
}

/// The records whose id starts with `prefix`, the start of an id someone typed, read as one range
/// of ids ([`EntityId::base64_prefix_range`]), and the records `formerly`, which the former ids that
/// start with it name.
pub(super) fn named_by_start(prefix: &str, formerly: &[EntityId]) -> Selection<Parsed> {
    let started = match EntityId::base64_prefix_range(prefix) {
        Ok(ids) => Predicate::And(
            Box::new(comparing("id", ComparisonOperator::GreaterThanOrEqual, Value::Ref(*ids.start()))),
            Box::new(comparing("id", ComparisonOperator::LessThanOrEqual, Value::Ref(*ids.end()))),
        ),
        // A character outside an id's alphabet, more characters than an id has, or a 43rd character
        // no id ends in: no id starts so.
        Err(_) => Predicate::False,
    };
    let named = formerly
        .iter()
        .fold(started, |any, record| Predicate::Or(Box::new(any), Box::new(equals("id", Value::Ref(*record)))));
    selecting(named)
}

/// The relations whose `end` (`from_id` or `to_id`) is `id`, of `kind` when one is given.
pub(super) fn touching(end: &str, id: EntityId, kind: Option<RelationKind>) -> Selection<Parsed> {
    let at = equals(end, Value::Ref(id));
    selecting(match kind {
        Some(kind) => Predicate::And(Box::new(at), Box::new(equals("kind", Value::String(kind.to_string())))),
        None => at,
    })
}

/// The relations of `kind` whose `end` (`from_id` or `to_id`) is any of `ids`, whichever project made them;
/// none for no id: what [`ProjectGraph::relations_to_any`](super::ProjectGraph::relations_to_any) and the
/// reads beside it select (`by_ids`), and the live form. Every relation has both properties it compares, so
/// neither is guarded.
pub(super) fn relations_at_any(end: &str, ids: &BTreeSet<EntityId>, kind: RelationKind) -> Selection<Parsed> {
    let of_kind = equals("kind", Value::String(kind.to_string()));
    selecting(Predicate::And(Box::new(of_kind), Box::new(among(end, ids))))
}

/// The relations of any of `kinds` from any of `records`, whichever project made them; none for no record.
/// Every relation has both properties it compares, so neither is guarded.
pub(super) fn relations_of_kinds_from_any(records: &BTreeSet<EntityId>, kinds: &[RelationKind]) -> Selection<Parsed> {
    let of_kind = kinds.iter().map(|kind| equals("kind", Value::String(kind.to_string())));
    let of_any_kind = of_kind.reduce(|any, kind| Predicate::Or(Box::new(any), Box::new(kind)));
    selecting(Predicate::And(Box::new(of_any_kind.unwrap_or(Predicate::False)), Box::new(among("from_id", records))))
}

/// The tasks assigned to `principal` that are not done, cancelled or rejected, of every project: what
/// [`ProjectGraph::unfinished_tasks_assigned_to`](super::ProjectGraph::unfinished_tasks_assigned_to)
/// reads, and its live form.
pub(super) fn unfinished_tasks_assigned_to(principal: EntityId) -> anyhow::Result<Selection<Parsed>> {
    with_id("assignee = ? AND status != 'done' AND status != 'cancelled' AND status != 'rejected'", principal)
}

/// The tasks assigned to any of `principals` that are not done, cancelled or rejected, of every
/// project: what
/// [`ProjectGraph::unfinished_tasks_assigned_to_any`](super::ProjectGraph::unfinished_tasks_assigned_to_any)
/// reads, and its live form.
pub(super) fn unfinished_tasks_assigned_to_any(principals: &BTreeSet<EntityId>) -> anyhow::Result<Selection<Parsed>> {
    // `IN` is no range of an index, so an engine that evaluates a predicate row by row, as the
    // browser's does, weighs every task it holds, and a task assigned to no one lacks `assignee`:
    // guarded by IS NOT NULL for Ankurah task g5M3ZVqe, as `open_questions_by` is.
    let unfinished = "status != 'done' AND status != 'cancelled' AND status != 'rejected' AND assignee IS NOT NULL";
    let assigned =
        Predicate::And(Box::new(with_ids(unfinished, &[])?.predicate), Box::new(among("assignee", principals)));
    Ok(selecting(assigned))
}

/// The open messages `principal` wrote that ask someone, or no one in particular, of every project.
pub(super) fn open_questions_by(principal: EntityId) -> anyhow::Result<Selection<Parsed>> {
    // The browser's IndexedDB engine fails a whole read, a live query as a fetch, on a row that
    // lacks a property or a JSON path the predicate compares, where SQLite skips the row (Ankurah
    // task g5M3ZVqe, seen in Ankurah 0.10.2), so each comparison of one a row may lack is guarded by
    // IS NOT NULL, which selects the same rows. Several of the Commons' components name a principal as
    // `by`, so whose this one is, is written out.
    let asking = format!(
        "Created::by = ? AND status = '{}' AND (context.to IS NOT NULL OR (context.{ASKS_KEY} IS NOT NULL AND context.{ASKS_KEY} = '{ASKS_PROJECT}'))",
        MessageStatus::Active
    );
    with_id(&asking, principal)
}

/// The open messages that ask `principal` by its id, of every project.
pub(super) fn open_questions_to(principal: EntityId) -> anyhow::Result<Selection<Parsed>> {
    // Guarded by IS NOT NULL for Ankurah task g5M3ZVqe, as `open_questions_by` is.
    let asking = format!("status = '{}' AND context.to IS NOT NULL AND context.to = ?", MessageStatus::Active);
    with_string(&asking, &principal.to_base64())
}

/// The messages that reply to any of `messages` or are of the thread one of them opens, of every
/// project; none for no message: what
/// [`ProjectGraph::answers_to_any`](super::ProjectGraph::answers_to_any) reads, and its live form.
pub(super) fn answers_to_any(messages: &BTreeSet<EntityId>) -> anyhow::Result<Selection<Parsed>> {
    // Guarded by IS NOT NULL for Ankurah task g5M3ZVqe, as `open_questions_by` is: a message that
    // opens a thread has neither.
    let naming_one = |field: &str| -> anyhow::Result<Box<Predicate<Parsed>>> {
        let given = with_ids(&format!("{field} IS NOT NULL"), &[])?.predicate;
        Ok(Box::new(Predicate::And(Box::new(given), Box::new(among(field, messages)))))
    };
    Ok(selecting(Predicate::Or(naming_one("reply_to")?, naming_one("thread")?)))
}

#[cfg(test)]
mod tests {
    use super::{answers_to_any, open_questions_by, open_questions_to, unfinished_tasks_assigned_to_any};
    use crate::query::evaluate;
    use ankurah::{EntityId, Value};
    use std::collections::BTreeSet;

    /// The questions a principal asked, and those asked of it by its id, skip a message that lacks
    /// the paths they compare, as SQL skips it, where the browser's engine would fail the whole fetch
    /// (Ankurah task g5M3ZVqe); they keep one that asks someone or no one in particular.
    #[test]
    fn the_questions_by_and_to_a_principal_skip_a_message_without_the_paths_they_compare() {
        let principal = EntityId::from_bytes([1; 32]);
        let mine = || [("Created::by", Value::Ref(principal)), ("status", Value::String("active".into()))];
        let reply = mine();
        let [author, status] = mine();
        let asking = [author.clone(), status.clone(), ("context.to", Value::String(principal.to_base64()))];
        let of_no_one = [author, status, ("context.asks", Value::String("project".into()))];
        let (by, to) =
            (open_questions_by(principal).expect("a selection"), open_questions_to(principal).expect("a selection"));
        assert_eq!((evaluate(&by, &reply), evaluate(&to, &reply)), (Ok(false), Ok(false)));
        assert_eq!((evaluate(&by, &asking), evaluate(&to, &asking)), (Ok(true), Ok(true)));
        assert_eq!((evaluate(&by, &of_no_one), evaluate(&to, &of_no_one)), (Ok(true), Ok(false)));
    }

    /// The unfinished tasks assigned to any of several principals skip a task assigned to no one,
    /// which lacks the property they compare, as SQL skips it, where the browser's engine would
    /// fail the whole fetch (Ankurah task g5M3ZVqe); they keep a task of any of the principals
    /// until it is finished, and none of another principal's.
    #[test]
    fn the_tasks_assigned_to_any_of_several_principals_skip_a_task_assigned_to_no_one() {
        let id = |n: u8| EntityId::from_bytes([n; 32]);
        let assigned = unfinished_tasks_assigned_to_any(&BTreeSet::from([id(1), id(2)])).expect("a selection");
        let status = |status: &str| ("status", Value::String(status.into()));
        assert_eq!(evaluate(&assigned, &[status("open")]), Ok(false), "assigned to no one");
        for principal in [id(1), id(2)] {
            let theirs = |at: &str| [status(at), ("assignee", Value::Ref(principal))];
            assert_eq!(evaluate(&assigned, &theirs("in_progress")), Ok(true));
            for finished in ["done", "cancelled", "rejected"] {
                assert_eq!(evaluate(&assigned, &theirs(finished)), Ok(false), "{finished}");
            }
        }
        assert_eq!(evaluate(&assigned, &[status("open"), ("assignee", Value::Ref(id(3)))]), Ok(false));
    }

    /// The answers in the threads of several questions skip a message that opens a thread, which has
    /// no `reply_to` and no `thread`, and keep a reply to any of the questions and a later message of
    /// its thread (Ankurah task g5M3ZVqe), and none of another thread.
    #[test]
    fn the_answers_to_any_of_several_questions_skip_a_message_that_opens_a_thread() {
        let id = |n: u8| Value::Ref(EntityId::from_bytes([n; 32]));
        let questions = [2, 3].map(|n| EntityId::from_bytes([n; 32])).into();
        let answers = answers_to_any(&questions).expect("a selection");
        let status = || ("status", Value::String("active".into()));
        assert_eq!(evaluate(&answers, &[status()]), Ok(false));
        for question in [2, 3] {
            assert_eq!(evaluate(&answers, &[status(), ("reply_to", id(question))]), Ok(true));
            assert_eq!(evaluate(&answers, &[status(), ("thread", id(question))]), Ok(true));
        }
        assert_eq!(evaluate(&answers, &[status(), ("reply_to", id(4)), ("thread", id(4))]), Ok(false));
    }
}
