//! What a session waits on the person for, as far as its active tasks say it: the unfinished tasks of a
//! person's that one of them depends on, and the proposed decisions that one cites, which wait for a
//! ruling. It goes one step from each task and no further: what the person's task itself depends on is
//! the person's to wait for.

use super::{ends_of_held, followed, principal_among, ActiveKind, ActiveWork, HowActive};
use crate::model::{DecisionStatus, DecisionView, PrincipalKind, RelationKind, RelationView, TaskView};
use crate::ops;
use crate::project_graph::ProjectGraph;
use crate::working_set::Known;
use ankurah::EntityId;
use anyhow::Result;

impl ActiveWork {
    /// Adds what the active tasks that agents hold wait on the person for, in whichever project it is.
    /// `relations` are theirs, their dependencies and their citations among them, and `known` says which
    /// principals are people.
    pub(super) async fn add_waited_for(
        &mut self,
        graph: &ProjectGraph,
        known: &Known,
        relations: &[RelationView],
    ) -> Result<()> {
        let of_kind = |kind: RelationKind| relations.iter().filter(move |r| r.kind().ok() == Some(kind));
        for target in ends_of_held(of_kind(RelationKind::DependsOn), RelationView::to_id, &mut self.unreadable) {
            let Some((id, found)) = followed::<TaskView>(graph, target, &mut self.unreadable).await? else { continue };
            // Nothing is read of the store here, so what fails is a value that does not read.
            let assignee = match assignee_of_unfinished(&found) {
                Ok(Some(assignee)) => assignee,
                Ok(None) => continue,
                Err(_) => {
                    self.unreadable.insert(id);
                    continue;
                }
            };
            match principal_among(known, assignee).map(|p| p.kind()) {
                Some(Ok(PrincipalKind::Human)) => self.add(id, ActiveKind::Task, &HowActive::WaitsOnThePerson),
                Some(Ok(PrincipalKind::Agent)) => {}
                Some(Err(_)) | None => {
                    self.unreadable.insert(assignee);
                }
            }
        }
        for target in ends_of_held(of_kind(RelationKind::Cites), RelationView::to_id, &mut self.unreadable) {
            let Some((id, found)) = followed::<DecisionView>(graph, target, &mut self.unreadable).await? else {
                continue;
            };
            match found.status() {
                Ok(DecisionStatus::Proposed) => self.add(id, ActiveKind::Decision, &HowActive::WaitsOnThePerson),
                Ok(_) => {}
                Err(_) => {
                    self.unreadable.insert(id);
                }
            }
        }
        Ok(())
    }
}

/// Whom `task` is assigned to, while it is not finished; none for one assigned to no one, and for one
/// that is done, cancelled or rejected. A task in the backlog or on hold is not finished.
fn assignee_of_unfinished(task: &TaskView) -> Result<Option<EntityId>> {
    match task.status()?.listed_as() {
        Some(_) => ops::assignee_of(task),
        None => Ok(None),
    }
}
