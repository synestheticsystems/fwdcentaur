//! The course of a record that fwd's `Placement` puts in its project, an intention, a memory, a
//! quotation or a message, as the Commons say it: who made it and when (`Created`), who last edited its
//! words (`Edited`), and who ended it, when and how (`Closed`). A record carries the last two only from
//! the first edit and the first ending on, and each later one sets them. No component can be taken off
//! a record, so one that is open again keeps its `Closed`, with every field none.

use crate::model::PlacementView;
use crate::project_graph::{ProjectGraph, ProjectGraphError, ProjectTransaction};
use ankurah::property::Ref;
use ankurah::EntityId;
use ankurah_commons::identity::Principal as CommonsPrincipal;
use ankurah_commons::property::Timestamp;
use ankurah_commons::records::{Closed, ClosedView, Created, Edited, EditedView};

/// The principal `id` as a component of the Commons refers to one (`Created.by`, `Edited.by`,
/// `Closed.by`, `Attribution.speaker`): the id names a fwd principal (`model::Principal`), which
/// does not carry the Commons' principal component yet.
pub(crate) fn principal_ref(id: EntityId) -> Ref<CommonsPrincipal> {
    Ref::new(id)
}

/// `millis` since the Unix epoch, as the Commons' components hold a moment.
pub(crate) fn at(millis: i64) -> Timestamp {
    Timestamp::from_unix_millis(millis)
}

/// That `by` made a record at `now`.
pub(crate) fn created(by: EntityId, now: i64) -> Created {
    Created { created: at(now), by: principal_ref(by) }
}

/// That `by` ended a record at `now`, how it ended in one word, `outcome`, and why when a reason is
/// given.
pub(crate) fn closed(by: EntityId, now: i64, outcome: String, reason: Option<String>) -> Closed {
    Closed { closed: Some(at(now)), by: Some(principal_ref(by)), outcome: Some(outcome), reason }
}

/// Records in `trx` that `by` changed the words of the record `placement` places at `now`: its
/// `Edited`, added at its first edit.
pub(crate) async fn record_edit(
    graph: &ProjectGraph,
    trx: &ProjectTransaction,
    placement: &PlacementView,
    by: EntityId,
    now: i64,
) -> Result<(), ProjectGraphError> {
    let edit = Edited { edited: at(now), by: Some(principal_ref(by)) };
    match graph.component_of::<EditedView>(placement).await? {
        Some(_) => {
            let m = trx.edit_part::<Edited>(placement).await?;
            m.edited()?.set(&edit.edited)?;
            m.by()?.set(&edit.by)?;
        }
        None => {
            trx.edit(placement)?.add_components(edit).await?;
        }
    }
    Ok(())
}

/// Records in `trx` that the record `placement` places has ended as `closed` says: its `Closed`, added
/// at its first ending.
pub(crate) async fn record_ending(
    graph: &ProjectGraph,
    trx: &ProjectTransaction,
    placement: &PlacementView,
    closed: Closed,
) -> Result<(), ProjectGraphError> {
    match graph.component_of::<ClosedView>(placement).await? {
        Some(_) => set_closed(trx, placement, &closed).await,
        None => {
            trx.edit(placement)?.add_components(closed).await?;
            Ok(())
        }
    }
}

/// Records in `trx` that the record `placement` places is open again. One that carries no `Closed` was
/// never said to have ended, and is given none.
pub(crate) async fn record_reopening(
    graph: &ProjectGraph,
    trx: &ProjectTransaction,
    placement: &PlacementView,
) -> Result<(), ProjectGraphError> {
    if graph.component_of::<ClosedView>(placement).await?.is_some() {
        let open = Closed { closed: None, by: None, outcome: None, reason: None };
        set_closed(trx, placement, &open).await?;
    }
    Ok(())
}

/// Gives the `Closed` that the record `placement` places carries each value of `closed`, in `trx`.
async fn set_closed(
    trx: &ProjectTransaction,
    placement: &PlacementView,
    closed: &Closed,
) -> Result<(), ProjectGraphError> {
    let m = trx.edit_part::<Closed>(placement).await?;
    m.closed()?.set(&closed.closed)?;
    m.by()?.set(&closed.by)?;
    m.outcome()?.set(&closed.outcome)?;
    m.reason()?.set(&closed.reason)?;
    Ok(())
}
