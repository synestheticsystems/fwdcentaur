//! The holds of an old store. There a task on hold kept the status it had, and `hold` held the reason; since
//! then on hold is a status, and the reason is a comment on the task. The entries of `hold` are carried as
//! they stand, since the reason of a hold that is over stands in them alone.

use serde_json::Value as Json;

use crate::carry::c8df01cc::shapes::{Id32, PropertyId, Value};
use crate::carry::c8df01cc::survey::{Record, Survey};
use crate::fwd::former::kinds::{Kind, Kinds};
use crate::fwd::former::own::Own;
use crate::fwd::refusal::Refusal;

/// The word under `move` in the context of the comment that says why a task is on hold.
pub const HELD: &str = "held";

#[derive(Debug, Default)]
pub struct Holds {
    /// The tasks on hold now, in the order the store first wrote them.
    pub standing: Vec<Hold>,
    /// How many times `hold` was written, cleared or set.
    pub entries: usize,
    /// The reasons of holds that were ended.
    pub ended: usize,
    /// The reasons that another one took the place of while the task was on hold.
    pub replaced: usize,
}

#[derive(Debug)]
pub struct Hold {
    pub task: Id32,
    /// The status the task kept.
    pub status: String,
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
        let [hold, status] =
            ["hold", "status"].map(|name| own.property(Kind::Task.component(), name).map(PropertyId::EntityId));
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
            if let Some(Value::String(reason)) = record.value(&hold) {
                if reason.trim().is_empty() {
                    refused.push(Refusal::HoldWithoutReason { task: record.id });
                }
                let status = match status.and_then(|status| record.value(&status)) {
                    Some(Value::String(status)) => status.clone(),
                    _ => {
                        refused.push(Refusal::HoldOnNoStatus { task: record.id });
                        continue;
                    }
                };
                holds.standing.push(Hold { task: record.id, status });
            }
        }
        (holds, refused)
    }

    fn count(&mut self, task: &Record, hold: PropertyId) {
        let entries: Vec<_> = task.writes.iter().filter(|write| write.property == hold).collect();
        self.entries += entries.len();
        for two in entries.windows(2).filter(|two| two[0].value.is_some()) {
            match two[1].value {
                None => self.ended += 1,
                Some(_) => self.replaced += 1,
            }
        }
    }
}

fn says_held(context: &Value) -> bool {
    let Value::Json(bytes) = context else { return false };
    serde_json::from_slice::<Json>(bytes).is_ok_and(|context| context["move"] == HELD)
}

#[cfg(test)]
mod tests;
