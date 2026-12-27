//! The holds of an old store. There a task on hold kept the status it had, and `hold` held the reason; since
//! then on hold is a status, and the reason is a comment on the task. The entries of `hold` are carried as
//! they stand, since the reason of a hold that is over stands in them alone.

use serde_json::Value as Json;

use crate::carry::c8df01cc::shapes::{Id32, PropertyId, Value};
use crate::carry::c8df01cc::survey::{Record, Survey};
use crate::fwd::former::kinds::{Kind, Kinds};
use crate::fwd::former::own::Own;
use crate::fwd::refusal::Refusal;

/// The key in a comment's context that says which move of its task it gives the reason of.
pub const MOVE: &str = "move";
/// The word under it in the comment that says why a task is on hold.
pub const HELD: &str = "held";

#[derive(Debug, Default)]
pub struct Holds {
    /// The tasks on hold now, in the order the store first wrote them.
    pub standing: Vec<Hold>,
    /// How many times `hold` was written, cleared or set.
    pub entries: usize,
    /// The reasons of holds that were ended, but for one that stands now again.
    pub ended: usize,
    /// The reasons that one in other words took the place of while the task was on hold, but for one that stands
    /// now again.
    pub replaced: usize,
}

/// A hold that stands, with what the comment that says why is made of.
#[derive(Debug)]
pub struct Hold {
    pub task: Id32,
    /// The status the task kept.
    pub status: String,
    /// As it was typed.
    pub reason: String,
    /// When the task was put on hold for that reason, in milliseconds.
    pub since: i64,
    /// The principal whose words the reason is taken for: who the task is assigned to now, and where that is
    /// no one, who made it. The entry does not say who wrote it.
    pub by: Id32,
}

impl Hold {
    /// Whether the task gets the status on hold. A hold said to stop working on it, and on a task of any
    /// other status nobody was.
    pub fn applies(&self) -> bool {
        ["open", "in_progress"].contains(&self.status.as_str())
    }
}

impl Holds {
    /// The holds of the tasks among `kinds`, with what no comment can be made of, and what a reader would
    /// take for such a comment.
    pub fn of(survey: &Survey, own: &Own, kinds: &Kinds) -> (Self, Vec<Refusal>) {
        let mut holds = Self::default();
        let mut refused = Vec::new();
        let [hold, status, assignee, maker] = ["hold", "status", "assignee", "created_by"]
            .map(|name| own.property(Kind::Task.component(), name).map(PropertyId::EntityId));
        let context = own.property(Kind::Message.component(), "context").map(PropertyId::EntityId);
        for record in &survey.records {
            match kinds.kind(&record.id) {
                Some(Kind::Task) => {}
                Some(Kind::Message) => {
                    let context = context.and_then(|context| record.value(&context));
                    if context.is_some_and(says_held) {
                        refused.push(Refusal::HeldAlready { message: record.id });
                    }
                    continue;
                }
                _ => continue,
            }
            let Some(hold) = hold else { continue };
            holds.count(record, hold);
            let Some(Value::String(reason)) = record.value(&hold) else { continue };
            if reason.trim().is_empty() {
                refused.push(Refusal::HoldWithoutReason { task: record.id });
            }
            let named = |principal: Option<PropertyId>| match record.value(&principal?) {
                Some(Value::EntityId(principal)) => Some(*principal),
                _ => None,
            };
            let status = match status.and_then(|status| record.value(&status)) {
                Some(Value::String(status)) => Some(status.clone()),
                _ => None,
            };
            let by = named(assignee).or_else(|| named(maker));
            let by = by.filter(|by| kinds.kind(by) == Some(Kind::Principal));
            if status.is_none() {
                refused.push(Refusal::HoldOnNoStatus { task: record.id });
            }
            if by.is_none() {
                refused.push(Refusal::HoldByNobody { task: record.id });
            }
            let time = record.time_of(&record.present[&hold].rank.event_id);
            let since = i64::try_from(time).ok();
            if since.is_none() {
                refused.push(Refusal::HoldAtNoTime { task: record.id, time });
            }
            if let (Some(status), Some(by), Some(since)) = (status, by, since) {
                holds.standing.push(Hold { task: record.id, status, reason: reason.clone(), since, by });
            }
        }
        (holds, refused)
    }

    fn count(&mut self, task: &Record, hold: PropertyId) {
        let mut entries: Vec<_> = task.writes.iter().filter(|write| write.property == hold).collect();
        // The last is then the one that stands. The sort keeps the order of two that one event wrote.
        entries.sort_by_key(|write| write.rank());
        self.entries += entries.len();
        let stands = task.value(&hold);
        for two in entries.windows(2) {
            match (&two[0].value, &two[1].value) {
                // It is in the comment too.
                (Some(reason), _) if Some(reason) == stands => {}
                (Some(_), None) => self.ended += 1,
                (Some(reason), Some(next)) if reason != next => self.replaced += 1,
                _ => {}
            }
        }
    }
}

fn says_held(context: &Value) -> bool {
    let Value::Json(bytes) = context else { return false };
    serde_json::from_slice::<Json>(bytes).is_ok_and(|context| context[MOVE] == HELD)
}

#[cfg(test)]
mod tests;
