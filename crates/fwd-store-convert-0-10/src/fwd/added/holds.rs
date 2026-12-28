//! What says of a hold what the field `hold` said: the status of the task, and a comment with the reason.

use std::collections::{BTreeMap, HashMap};

use ankurah::proto::Event;
use ankurah::{ComponentId, EntityId, PropertyId, Value};
use ankurah_commons::messaging::Message;
use ankurah_commons::records::Created;
use serde_json::json;

use super::mark::Mark;
use super::nonce;
use super::places::Places;
use crate::carry::added::{update, NewRecord};
use crate::carry::change::WriteError;
use crate::fwd::commons::{component, property};
use crate::fwd::former::holds::{Hold, Holds, HELD, MOVE};
use crate::fwd::former::kinds::{Kind, Kinds, PLACEMENT, PROJECT_OF};

/// The status of a task on hold.
const ON_HOLD: &str = "on_hold";
/// What the mark on the comment of a hold says.
const FROM_A_HOLD: &str = "ankurah-0.10/hold-reason";

/// The event that gives each task the status on hold to which it applies, by the task's new id. `updated` stays
/// what it was, since no one changed the task.
pub fn statuses(places: &Places, holds: &Holds, time: u64) -> Result<BTreeMap<EntityId, Event>, WriteError> {
    let records = &places.translation.records;
    let records: HashMap<_, _> = records.iter().map(|record| (record.old, record)).collect();
    let status = |hold: &Hold| {
        let task = records[&hold.task];
        // Looked for where there is a hold alone: a store in which nobody made a task need not define it.
        let status = places.property(Kind::Task.component(), "status");
        let on_hold = [(status, Some(Value::String(ON_HOLD.to_owned())))].into();
        Ok((task.new, update(task, &on_hold, nonce("status of a hold", &hold.task.0), time)?))
    };
    holds.standing.iter().filter(|hold| hold.applies()).map(status).collect()
}

/// The comment of each hold, in the order of the holds' times.
pub fn comments(places: &Places, mark: &Mark, kinds: &Kinds, holds: &Holds) -> Result<Vec<Event>, WriteError> {
    let mut standing: Vec<&Hold> = holds.standing.iter().collect();
    standing.sort_by_key(|hold| (hold.since, hold.task));
    standing.into_iter().map(|hold| comment(places, mark, kinds, hold)).collect()
}

/// One message, as any other is stored, that says why its task is on hold in the words that `hold` had.
fn comment(places: &Places, mark: &Mark, kinds: &Kinds, hold: &Hold) -> Result<Event, WriteError> {
    let own = |name| places.property(Kind::Message.component(), name);
    let commons = PropertyId::EntityId;
    let string = |string: &str| Some(Value::String(string.to_owned()));
    let reference = |old| Some(Value::Ref(places.translation.record_ids[&old]));
    let project = kinds.project_record_of(&hold.task).expect("a hold is of a task, which has a project");
    let entries = [
        (places.property(PLACEMENT, PROJECT_OF), reference(project)),
        (commons(property::<Created>("created")), Some(Value::I64(hold.since))),
        (commons(property::<Created>("by")), reference(hold.by)),
        (own("task"), reference(hold.task)),
        (own("priority"), string("next")),
        (own("status"), string("active")),
        (own("context"), Some(Value::Json(json!({ MOVE: HELD })))),
        // Every message has these written, and most have none.
        (own("anchor"), None),
        (own("scope"), None),
        (own("decision"), None),
        (commons(property::<Message>("reply_to")), None),
        (commons(property::<Message>("thread")), None),
        (mark.migration, string(FROM_A_HOLD)),
    ];
    let record = NewRecord {
        entries: entries.into(),
        text: Some((commons(property::<Message>("content")), hold.reason.clone())),
        components: vec![
            places.component(Kind::Message.component()),
            places.component(PLACEMENT),
            ComponentId::EntityId(component::<Message>()),
            ComponentId::EntityId(component::<Created>()),
            mark.component,
        ],
    };
    // It is the time of an old event, and none is less than zero.
    record.creation(nonce("comment of a hold", &hold.task.0), hold.since.unsigned_abs())
}

#[cfg(test)]
mod tests;
