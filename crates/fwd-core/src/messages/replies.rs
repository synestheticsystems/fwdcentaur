//! The replies to several messages as a reader of when each was last answered, and by whom, takes them.

use crate::model::MigratedView;
use crate::project_graph::ProjectGraph;
use ankurah::EntityId;
use anyhow::Result;
use std::collections::BTreeSet;

/// A message that answers some of those it was read for.
#[derive(Debug)]
pub(crate) struct Reply {
    /// Those it answers: the one it replies to, and the one that opens its thread.
    pub(crate) to: BTreeSet<EntityId>,
    /// Who wrote it, as it says; none where that cannot be read.
    pub(crate) by: Option<EntityId>,
    /// When it was written, in milliseconds since the epoch; none where that cannot be read.
    pub(crate) at: Option<i64>,
    /// Whether a migration made it, which names a writer it guessed (`super::migrated`).
    pub(crate) of_a_migration: bool,
}

/// The replies to any of `messages`, whichever project they were written in, in no order
/// ([`ProjectGraph::answers_to_any`]).
pub(crate) async fn replies_to_any(graph: &ProjectGraph, messages: &BTreeSet<EntityId>) -> Result<Vec<Reply>> {
    let mut replies = Vec::new();
    for (placement, (said, written, _)) in graph.answers_to_any(messages).await? {
        let answered = [said.reply_to(), said.thread()].into_iter().filter_map(|to| to.ok()??.id().ok());
        replies.push(Reply {
            to: answered.filter(|id| messages.contains(id)).collect(),
            by: written.by().ok().and_then(|by| by.id().ok()),
            at: written.created().ok().map(|at| at.unix_millis()),
            of_a_migration: graph.component_of::<MigratedView>(&placement).await?.is_some(),
        });
    }
    Ok(replies)
}
