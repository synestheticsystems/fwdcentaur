//! The holds that stand when a store is carried over. In the old fwd the reason of a hold is a value of the
//! task; in the new one a hold is a status, and its reason a comment on the task. So each task that has a reason
//! gets that comment, by whoever has the task and at the time it was held, and one that was open or in progress
//! gets one more event, which puts it on hold.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::json;

use super::mark::Mark;
use super::{text, Added, Making, Rules};
use crate::definitions::{own_component, own_property, Projects};
use crate::findings::{Check, Findings, Pair, Side};
use crate::store::{Component, Entries, Event, Id, Operation, Property, Store, Value};

/// The status of a task on hold, which the old fwd does not have.
pub const ON_HOLD: &str = "on_hold";

/// The word of the mark on the comment of a hold.
const MIGRATION: &str = "ankurah-0.10/hold-reason";

/// The holds that stand in the old store.
pub struct Holds<'a> {
    /// The old property that says how a task stands.
    status: Option<Property>,
    by_task: BTreeMap<Id, Hold<'a>>,
}

struct Hold<'a> {
    reason: &'a str,
    /// The old event that wrote it.
    since: &'a Event,
    /// Who has the task, or made it where nobody has it; `None` too where the task names a record that is no principal.
    author: Option<Id>,
    project: Option<Id>,
    /// Whether a task that stands as this one does can be put on hold. An earlier fwd let any be held.
    puts_on_hold: bool,
}

impl<'a> Holds<'a> {
    pub fn of(old: &'a Store) -> Self {
        let property = |name| own_property(old, "task", name);
        let mut holds = Self { status: property("status"), by_task: BTreeMap::new() };
        let Some(hold) = property("hold") else { return holds };
        let projects = Projects::of_the_old(old);
        let principal = own_component(old, "principal").map(Component::Defined);
        let is_principal = |id: &Id| {
            let components = old.records.get(id).map(|record| &record.components);
            components.zip(principal).is_some_and(|(components, principal)| components.contains(&principal))
        };
        for (id, record) in &old.records {
            let Some(reason) = record.value(hold).and_then(Value::as_text) else { continue };
            let present = |name| record.value(property(name)?);
            let written = &record.state.as_ref().expect("a present value stands in a state").values[&hold];
            let status = present("status").and_then(Value::as_text);
            let author = present("assignee").or_else(|| present("created_by")).and_then(Value::as_reference);
            let hold = Hold {
                reason,
                since: old.event(written.event).expect("the old store's present values are what its events give"),
                author: author.filter(is_principal),
                project: projects.one_of_record(record),
                puts_on_hold: matches!(status, Some("open" | "in_progress")),
            };
            holds.by_task.insert(*id, hold);
        }
        holds
    }

    /// Whether the task has one event more in the new store, which puts it on hold.
    pub fn puts_on_hold(&self, task: Id) -> bool {
        self.by_task.get(&task).is_some_and(|hold| hold.puts_on_hold)
    }

    /// Whether the old property is the one whose value that event sets.
    pub fn is_status(&self, property: Property) -> bool {
        self.status == Some(property)
    }
}

/// Checks the comments of the holds among the `added` records and the events that put tasks on hold. Gives the
/// records back that are no comment of a hold.
pub fn check<'a>(
    rules: &Rules<'_>,
    holds: &Holds<'_>,
    mark: &Mark,
    added: Added<'a>,
    findings: &mut Findings,
) -> Added<'a> {
    // A message of fwd's with the mark is the comment of a hold, whatever else is wrong with it.
    let marked = [rules.component("message"), mark.component];
    let is_marked = |components: &BTreeSet<Component>| {
        marked.iter().all(|component| component.is_some_and(|component| components.contains(&component)))
    };
    let (comments, others): (Added<'_>, Added<'_>) =
        added.into_iter().partition(|(_, record)| is_marked(&record.components));
    findings.count("new records without a partner: comments of holds", comments.len() as u64);
    let task_of = rules.property("message", "task");
    let mut by_task: BTreeMap<Option<Id>, Added<'_>> = BTreeMap::new();
    for (id, record) in comments {
        let task = task_of.and_then(|task| record.value(task)).and_then(Value::as_reference);
        by_task.entry(task).or_default().push((id, record));
    }
    for (task, hold) in &holds.by_task {
        // A task that was not carried is found where the old records without a partner are.
        let Some(partner) = rules.translation.record(*task) else { continue };
        let comments = by_task.remove(&Some(partner)).unwrap_or_default();
        if comments.len() != 1 {
            findings.between(Check::NotOneCommentOfAHold, Pair { old: *task, new: partner });
        }
        match hold.author.and_then(|author| rules.translation.record(author)) {
            None => findings.in_store(Check::HoldOfNobody, Side::Old, Some(*task), None),
            Some(author) => {
                let making = comment(rules, mark, partner, hold, author);
                for (id, record) in comments {
                    match &making {
                        Some(making) => rules.check_making(id, record, making, findings),
                        None => findings.in_store(Check::AddedRecordNotOfItsShape, Side::New, Some(id), None),
                    }
                }
            }
        }
        if hold.puts_on_hold {
            holds.check_status_event(rules, Pair { old: *task, new: partner }, findings);
        }
    }
    for (id, _) in by_task.into_values().flatten() {
        findings.in_store(Check::CommentOfNoHold, Side::New, Some(id), None);
    }
    others
}

/// The comment by `author` that says why a task was held; `None` where the new store has no place for a part of it.
fn comment(rules: &Rules<'_>, mark: &Mark, task: Id, hold: &Hold<'_>, author: Id) -> Option<Making> {
    let message = own_component(rules.old, "message").map(Component::Defined)?;
    let mut components: BTreeSet<Component> = rules.translation.brought_by(message).collect::<Option<_>>()?;
    components.extend([rules.translation.component(message)?, mark.component?]);
    let time = hold.since.timestamp;
    let project = rules.translation.record(hold.project?)?;
    let values = [
        ("project", Some(Value::Reference(project))),
        ("created", Some(Value::I64(time.try_into().ok()?))),
        ("author", Some(Value::Reference(author))),
        ("task", Some(Value::Reference(task))),
        ("priority", text("next")),
        ("status", text("active")),
        ("context", Some(Value::Json(json!({ "move": "held" })))),
        ("anchor", None),
        ("scope", None),
        ("decision", None),
        ("reply_to", None),
        ("thread", None),
    ];
    let mut entries = Entries::from([(mark.migration?, text(MIGRATION))]);
    for (name, value) in values {
        entries.insert(rules.property("message", name)?, value);
    }
    Some(Making { time, components, entries, text: (rules.text_key("message", "content")?, hold.reason.to_owned()) })
}

impl Holds<'_> {
    /// Checks the event that puts a task on hold: after every other of the task's, both where two stood last, and
    /// with nothing in it but the status.
    fn check_status_event(&self, rules: &Rules<'_>, pair: Pair, findings: &mut Findings) {
        // That there is one and no other is held where the events of partners are counted.
        let Some(event) = rules.pairing.added_events(rules.new, pair.new).next() else { return };
        let last = rules.old.records[&pair.old].state.as_ref().and_then(|state| rules.pairing.clock(&state.head));
        let status = self.status.and_then(|status| rules.translation.property(status));
        let on_hold = status.map(|status| Entries::from([(status, text(ON_HOLD))]));
        let sets_it = match &event.operations[..] {
            [Operation::Changes(changes)] => changes.iter().map(Some).eq([on_hold.as_ref()]),
            _ => false,
        };
        if Some(&event.parents) != last.as_ref() || !sets_it {
            findings.between(Check::StatusEventDiffers, Pair { old: pair.old, new: event.id });
        }
        if event.timestamp != rules.time {
            findings.in_store(Check::AddedAtAnotherTime, Side::New, Some(event.id), None);
        }
        findings.count("new events without a partner in carried records: a task put on hold", 1);
    }
}

#[cfg(test)]
mod tests;
