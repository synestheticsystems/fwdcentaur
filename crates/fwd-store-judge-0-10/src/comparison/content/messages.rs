//! What became of a message's edit and of its resolving. The old fwd kept each as two values of the message,
//! who and when, and wrote both as cleared into every new message. Now each is a component that a message is
//! in from the event on that first set the time, so what said that nothing had happened has gone.

use std::collections::BTreeSet;

use crate::definitions::{commons_component, commons_property, own_component, own_property, DefinitionTable};
use crate::findings::{Check, Findings, Side};
use crate::store::{Component, Event, Id, Property, Record, Store, Value};

/// The word that both fwds have for a message that was resolved: its status, and what its closing came to.
const RESOLVED: &str = "resolved";

pub struct Messages {
    /// Missing in a store that never defined a message.
    component: Option<Component>,
    status: Option<Property>,
    edit: Moment,
    resolving: Moment,
}

/// An edit or a resolving: something that is done to a message by someone at a time.
struct Moment {
    /// The old properties. A store whose messages were never edited defines them all the same.
    time: Option<Property>,
    by: Option<Property>,
    /// The component that says of it now.
    component: Option<Component>,
    /// The new property that says how it came out, which no old value does.
    outcome: Option<Property>,
    /// The old events that set the time while none before them does.
    first: BTreeSet<Id>,
    /// Those, and every event that has one of them before it.
    since: BTreeSet<Id>,
}

impl Messages {
    pub fn of(old: &Store, table: &DefinitionTable) -> Self {
        let component = own_component(old, "message").map(Component::Defined);
        let moment = |time, by, now, outcome: Option<&str>| Moment {
            time: own_property(old, "message", time),
            by: own_property(old, "message", by),
            component: commons_component(table, now).map(Component::Defined),
            outcome: outcome.and_then(|name| commons_property(table, now, name)).map(Property::Defined),
            first: BTreeSet::new(),
            since: BTreeSet::new(),
        };
        let mut messages = Self {
            component,
            status: own_property(old, "message", "status"),
            edit: moment("edited", "edited_by", "records.edited", None),
            resolving: moment("resolved", "resolved_by", "records.closed", Some("outcome")),
        };
        for record in old.records.values().filter(|record| is_in(record, component)) {
            messages.edit.follow(old, record);
            messages.resolving.follow(old, record);
        }
        messages
    }

    fn moments(&self) -> [&Moment; 2] {
        [&self.edit, &self.resolving]
    }

    /// Whether an old entry has nothing in its place now, since all it says is that the message was not edited,
    /// or not resolved.
    pub fn leaves_out(&self, event: Id, property: Property, value: Option<&Value>) -> bool {
        value.is_none() && self.moments().iter().any(|moment| moment.has(property) && !moment.since.contains(&event))
    }

    /// The components that the message comes to be in with an old event, beside those of a new message.
    pub fn entered_with(&self, event: Id) -> impl Iterator<Item = Option<Component>> + '_ {
        let entered = self.moments().into_iter().filter(move |moment| moment.first.contains(&event));
        entered.map(|moment| moment.component)
    }

    /// The value that stands beside what an old entry has become, and that no old value gives.
    pub fn beside(&self, property: Property, value: Option<&Value>) -> Option<(Property, Option<Value>)> {
        let moment = self.moments().into_iter().find(|moment| moment.time == Some(property))?;
        Some((moment.outcome?, value.map(|_| Value::Text(RESOLVED.to_owned()))))
    }

    /// Finds the messages that no rule says the present shape of, whatever they became. Gives those that are
    /// resolved by their status alone, which are carried as they are.
    pub fn check(&self, old: &Store, findings: &mut Findings) -> Vec<Id> {
        let mut resolved_at_no_time = Vec::new();
        for (id, record) in old.records.iter().filter(|(_, record)| is_in(record, self.component)) {
            if record.components.len() != 1 {
                findings.in_store(Check::MessageInAnotherComponent, Side::Old, Some(*id), None);
            }
            for moment in self.moments() {
                moment.check(old, *id, record, findings);
            }
            for event in old.events_of(record) {
                let earlier = event.parents.iter().any(|(_, parent)| self.edit.since.contains(parent));
                let clears = event.entries().any(|(p, value)| self.edit.time == Some(*p) && value.is_none());
                if earlier && clears {
                    findings.in_store(Check::EditCleared, Side::Old, Some(event.id), None);
                }
            }
            let status = self.status.and_then(|status| record.value(status)).and_then(Value::as_text);
            let has_time = self.resolving.time.is_some_and(|time| record.value(time).is_some());
            match (has_time, status == Some(RESOLVED)) {
                (true, false) => findings.in_store(Check::ResolvedInAnotherStatus, Side::Old, Some(*id), None),
                (false, true) => resolved_at_no_time.push(*id),
                _ => {}
            }
        }
        resolved_at_no_time
    }
}

impl Moment {
    /// Finds where in the record's history it first happened.
    fn follow(&mut self, old: &Store, record: &Record) {
        // A parent stands before its child here, so what is before an event is known when it is met.
        for event in old.events_of(record) {
            if event.parents.iter().any(|(_, parent)| self.since.contains(parent)) {
                self.since.insert(event.id);
            } else if self.time.is_some_and(|time| sets(event, time)) {
                self.since.insert(event.id);
                self.first.insert(event.id);
            }
        }
    }

    fn has(&self, property: Property) -> bool {
        self.time == Some(property) || self.by == Some(property)
    }

    fn check(&self, old: &Store, id: Id, record: &Record, findings: &mut Findings) {
        if old.events_of(record).filter(|event| self.first.contains(&event.id)).count() > 1 {
            findings.in_store(
                Check::FirstTimeTwice,
                Side::Old,
                Some(id),
                self.time.map(|time| old.catalog.name_of(time)),
            );
        }
        let Some(by) = self.by else { return };
        for event in old.events_of(record).filter(|event| !self.since.contains(&event.id) && sets(event, by)) {
            findings.in_store(Check::NameWithoutTime, Side::Old, Some(event.id), Some(old.catalog.name_of(by)));
        }
    }
}

fn is_in(record: &Record, component: Option<Component>) -> bool {
    component.is_some_and(|component| record.components.contains(&component))
}

fn sets(event: &Event, property: Property) -> bool {
    event.entries().any(|(set, value)| *set == property && value.is_some())
}

#[cfg(test)]
mod tests;
