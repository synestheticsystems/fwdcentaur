//! A view with the version its record had before any of its fields was read.

use crate::search_records::not_read::{value_of, NotRead};
use ankurah::View;
use fwd_core::project_graph::{NodeGraph, ProjectGraph, RecordViews};

/// A view of a record or of a relation, with the version it had when this was made, which is the one way to
/// read a version. What reads the fields for the search index takes one of these and no bare view, so the
/// version is always read first.
///
/// A view is live: a change that is committed while its fields are read shows in those read after it. With the
/// version read first, newer fields then stand under an older version, and handing the record in again after
/// that change writes them under their own. Read the other way round, an older text could stand under the
/// newer version for good, since a record handed in with the version that is held writes nothing.
#[derive(Debug)]
pub(crate) struct AtVersion<V> {
    view: V,
    version: Vec<u8>,
}

impl<V: RecordViews> AtVersion<V> {
    /// `view` at the version its record has now: the entity's head, one clock for all the components of the
    /// record, as the bytes of its text. The entries of a clock stand by the ids of their events, so equal
    /// heads give equal bytes.
    pub(crate) fn of(view: V) -> AtVersion<V> {
        let version = view.own().entity().head().to_string().into_bytes();
        AtVersion { view, version }
    }

    /// The graph of the project that the record names, through which its other components are read.
    pub(crate) fn graph(&self, node: &NodeGraph) -> Result<ProjectGraph, NotRead> {
        let own = self.view.own();
        value_of(own.id(), "the project", node.graph_of(own))
    }

    /// The view, for its fields to be read, and the version they go under.
    pub(super) fn into_parts(self) -> (V, Vec<u8>) {
        (self.view, self.version)
    }
}

#[cfg(test)]
mod tests {
    use crate::search_records::made_up::two::two;
    use crate::search_records::made_up::{as_it_stands, retitle, ScratchIndex};
    use crate::search_records::to_index::record::StoredRecord;
    use ankurah::EntityId;
    use anyhow::Result;
    use fwd_core::ops::{self, CreateTask};
    use fwd_core::project_graph::ProjectGraph;
    use fwd_search::keeping::search_index::handed_in::record::RecordFields;
    use fwd_search::keeping::search_index::handed_in::Handed;

    async fn read(graph: &ProjectGraph, task: EntityId) -> Result<StoredRecord> {
        Ok(StoredRecord::task(graph, as_it_stands(graph, task).await?).await?)
    }

    fn title(record: &StoredRecord) -> &str {
        match record.versioned().fields {
            RecordFields::Task { title, .. } => title,
            other => panic!("a task: {other:?}"),
        }
    }

    #[tokio::test]
    async fn a_record_of_which_only_the_title_changed_has_another_version() -> Result<()> {
        let w = two().await?;
        let spec = CreateTask { title: "Count the lanterns".into(), ..Default::default() };
        let task = ops::create_task(&w.alpha, w.ines, spec).await?;
        let (before, again) = (read(&w.alpha, task).await?, read(&w.alpha, task).await?);
        assert_eq!(before.versioned().version, again.versioned().version, "nothing changed between the two");

        retitle(&w.alpha, task, "Count the lamps").await?;
        let after = read(&w.alpha, task).await?;
        assert_eq!((title(&before), title(&after)), ("Count the lanterns", "Count the lamps"));
        assert_ne!(before.versioned().version, after.versioned().version);
        Ok(())
    }

    /// A change that is committed after the version was read and before the fields were: the new title goes in
    /// under the old version, so the record is written again when that change has it handed in.
    #[tokio::test]
    async fn a_change_between_the_version_and_the_fields_is_written_when_the_record_is_handed_in_again() -> Result<()> {
        let w = two().await?;
        let spec = CreateTask { title: "Count the lanterns".into(), ..Default::default() };
        let task = ops::create_task(&w.alpha, w.ines, spec).await?;
        let before = read(&w.alpha, task).await?;
        let version_read = as_it_stands(&w.alpha, task).await?;
        retitle(&w.alpha, task, "Count the lamps").await?;
        let between = StoredRecord::task(&w.alpha, version_read).await?;
        assert_eq!(title(&between), "Count the lamps");
        assert_eq!(between.versioned().version, before.versioned().version);

        let mut scratch = ScratchIndex::new()?;
        assert_eq!(scratch.index.hand_in(&between.versioned())?, Handed::Written);
        let after = read(&w.alpha, task).await?;
        assert_eq!(scratch.index.hand_in(&after.versioned())?, Handed::Written);
        assert_eq!(scratch.index.hand_in(&after.versioned())?, Handed::Unchanged);
        Ok(())
    }
}
