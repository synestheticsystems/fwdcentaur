//! Who made a record and when, as the Commons' `Created` says it on a record that fwd's `Placement`
//! puts in its project: an intention, a quotation and a message.

use ankurah::property::Ref;
use ankurah::EntityId;
use ankurah_commons::identity::Principal as CommonsPrincipal;
use ankurah_commons::property::Timestamp;
use ankurah_commons::records::Created;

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
