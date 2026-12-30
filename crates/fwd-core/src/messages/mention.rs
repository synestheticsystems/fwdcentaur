//! The `mention` relations of a message: one to each thing its text names, written with the text. The
//! words a memory is touched for name what it bore on as a message's text does, so a touch has them too
//! (`crate::memories::touch`).

use crate::model::*;
use crate::project_graph::ProjectTransaction;
use ankurah::property::{Json, Ref};
use ankurah::EntityId;
use anyhow::Result;
use serde_json::{json, Value};

/// The key in a `mention` relation's `via` that says an edit of the message wrote it, rather than
/// the post: routing tells the person or agent such a relation names that the message names them
/// now (`routing::plan_for_relation`), while those a post names are told with the post.
pub const EDITED_KEY: &str = "edited";

/// Why an edit retracts a `mention` relation, kept on the relation, whose `closed_by` says who
/// made the edit: the author, or an agent that succeeded the author.
const NO_LONGER_NAMED: &str = "the message's text no longer names it: an edit of the text removed the reference";

/// What wrote the text, which [`write_mentions`] marks on each `mention` relation it adds,
/// since routing tells whom a post names with the post, and whom an edit names anew from the
/// relation the edit wrote ([`EDITED_KEY`]).
pub(super) enum WrittenBy {
    /// The making of what holds the text, which has no relations yet ([`write_mentions_of_new`]).
    New,
    /// An edit of the message's text; `before` is the message's `mention` relations as the edit
    /// found them, retracted ones among them.
    Edit { before: Vec<RelationView> },
}

/// Writes, in the transaction `trx` that makes it, the `mention` relations from the record `new` to each
/// of `named`, what its text names, in the order the text places them, as `by` at `t`: the relations of a
/// message as it is posted, and those of a touch of a memory, a `touched_by` relation, from the words it
/// was made for, so that what they name leads to it as to a message. Routing tells no one of these: it
/// hears of whom a post names with the post, and a touch tells no one.
pub(crate) async fn write_mentions_of_new(
    trx: &ProjectTransaction,
    by: EntityId,
    new: EntityId,
    named: &[EntityId],
    t: i64,
) -> Result<()> {
    write_mentions(trx, by, new, named, WrittenBy::New, t).await?;
    Ok(())
}

/// So that routing, which reads a message's `mention` relations and never its text
/// (docs/design/agents-and-inbox.md, rule 13), tells each person or agent the text names, and the
/// page lists the message as "mentioned in" on each thing it names: brings the relations from
/// `naming` to what its text names, in the transaction `trx` that writes the text. Every
/// `mention` relation is written here. `named` is what the text's references name, in the order the
/// text places them; `by` writes the relations at `t`. A reference keeps a standing relation to what
/// it names, which moves to the reference's place among the references (the first is 1) and keeps the
/// rest of its `via`; a reference that keeps none gets a new relation, whose `via` records that it
/// was written inline, its place and, for an edit, that the edit wrote it; and a relation that no
/// reference keeps is retracted with the reason, which tells no one. Whether anything was to be
/// written.
pub(super) async fn write_mentions(
    trx: &ProjectTransaction,
    by: EntityId,
    naming: EntityId,
    named: &[EntityId],
    written_by: WrittenBy,
    t: i64,
) -> Result<bool> {
    let (before, edited) = match written_by {
        WrittenBy::New => (Vec::new(), false),
        WrittenBy::Edit { before } => (before, true),
    };
    // Each reference keeps the first standing relation to what it names, in the order the text
    // placed them; the relations no reference keeps are what the text no longer names. The order ends on
    // the id, so that where two edits made at once each wrote one for the same reference, both keep the
    // same one.
    let mut unkept: Vec<RelationView> =
        before.into_iter().filter(|r| r.status().ok() == Some(RelationStatus::Accepted)).collect();
    unkept.sort_by_key(|r| {
        let ordinal = mention_ordinal(r);
        (ordinal.is_none(), ordinal, r.created().unwrap_or(0), r.id())
    });
    let mut wrote = false;
    for (n, to) in named.iter().enumerate() {
        let ordinal = n as u64 + 1;
        match unkept.iter().position(|r| r.to_id().ok() == Some(*to)) {
            Some(i) => {
                let kept = unkept.remove(i);
                if mention_ordinal(&kept) != Some(ordinal) {
                    let mut via: Value = kept.via()?.into();
                    if !via.is_object() {
                        via = json!({"inline": true});
                    }
                    via["ordinal"] = json!(ordinal);
                    trx.edit(&kept)?.via()?.set(&Json::new(via))?;
                    wrote = true;
                }
            }
            None => {
                let via = if edited {
                    json!({"inline": true, "ordinal": ordinal, EDITED_KEY: true})
                } else {
                    json!({"inline": true, "ordinal": ordinal})
                };
                trx.create(&Relation {
                    project: trx.project(),
                    kind: RelationKind::Mention,
                    from_id: naming,
                    to_id: *to,
                    status: RelationStatus::Accepted,
                    created_by: Ref::new(by),
                    created: t,
                    via: Json::new(via),
                    note: None,
                    position: None,
                    closed_by: None,
                    closed: None,
                    closed_reason: None,
                    last_used: None,
                })
                .await?;
                wrote = true;
            }
        }
    }
    wrote |= !unkept.is_empty();
    for gone in &unkept {
        let r = trx.edit(gone)?;
        r.status()?.set(&RelationStatus::Retracted)?;
        r.closed_by()?.set(&Some(Ref::new(by)))?;
        r.closed()?.set(&Some(t))?;
        r.closed_reason()?.set(&Some(NO_LONGER_NAMED.to_string()))?;
    }
    Ok(wrote)
}

/// A `mention` relation's place among its message's references (the first is 1), as its `via`
/// records it.
pub fn mention_ordinal(r: &RelationView) -> Option<u64> {
    let via: Value = r.via().ok()?.into();
    via.get("ordinal").and_then(Value::as_u64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::durable;
    use crate::project_graph::ProjectGraph;
    use ankurah::{policy::DEFAULT_CONTEXT, View};
    use ankurah_storage_sqlite::SqliteStorageEngine;

    /// Edits made at once can each write a mention for one reference, alike in its place and its time. Every
    /// edit then keeps the same one of them, whatever order it finds them in.
    #[tokio::test]
    async fn of_mentions_alike_in_place_and_time_every_edit_keeps_the_same_one() -> Result<()> {
        let node = durable::open(SqliteStorageEngine::open_in_memory().await?).await?;
        let ctx = node.context_async(DEFAULT_CONTEXT).await?;
        let graph = ProjectGraph::ensure(ctx, uuid::Uuid::new_v4(), "test").await?;
        let (by, named) = (EntityId::random(), EntityId::random());
        for reversed in [false, true] {
            let message = EntityId::random();
            for _ in 0..2 {
                let trx = graph.begin();
                write_mentions(&trx, by, message, &[named], WrittenBy::New, 1).await?;
                trx.commit().await?;
            }
            let mut before = graph.relations_from(message, Some(RelationKind::Mention)).await?;
            before.sort_by_key(View::id);
            let first = before[0].id();
            if reversed {
                before.reverse();
            }
            let trx = graph.begin();
            assert!(write_mentions(&trx, by, message, &[named], WrittenBy::Edit { before }, 2).await?);
            trx.commit().await?;
            let mut standing = graph.relations_from(message, Some(RelationKind::Mention)).await?;
            standing.retain(|r| r.status().ok() == Some(RelationStatus::Accepted));
            assert_eq!(standing.iter().map(View::id).collect::<Vec<_>>(), [first], "found in reverse: {reversed}");
        }
        Ok(())
    }
}
