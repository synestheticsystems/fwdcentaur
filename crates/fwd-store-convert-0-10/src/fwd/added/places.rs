//! fwd's own components and properties that what is made is written under. An old catalog has them as the
//! builds that wrote the store defined them, and nothing is written under one that is not there or is of
//! another kind: Ankurah would take it, and fwd would find its component refused.

use ankurah::{ComponentId, EntityId, PropertyId};

use crate::carry::c8df01cc::shapes::Id32;
use crate::carry::translation::Translation;
use crate::fwd::former::holds::Holds;
use crate::fwd::former::kinds::{Kind, Kinds, PLACEMENT, PROJECT_OF};
use crate::fwd::former::known::MIGRATED;
use crate::fwd::former::own::Own;
use crate::fwd::refusal::Refusal;

/// The one property of the component [`MIGRATED`].
pub const MIGRATION: &str = "migration";

/// A property of fwd's own, as its builds define it.
struct Place {
    component: &'static str,
    property: &'static str,
    backend: &'static str,
    value_type: &'static str,
}

const fn value(component: &'static str, property: &'static str, value_type: &'static str) -> Place {
    Place { component, property, backend: "lww", value_type }
}

const OF_A_FORMER_ID: [Place; 3] = [
    value(FORMER_ID, PROJECT_OF, "entityid"),
    value(FORMER_ID, "record", "entityid"),
    Place { component: FORMER_ID, property: "former", backend: "yrs", value_type: "string" },
];
const FORMER_ID: &str = Kind::FormerId.component();

const OF_A_HOLDS_COMMENT: [Place; 8] = [
    value(PLACEMENT, PROJECT_OF, "entityid"),
    value(MESSAGE, "task", "entityid"),
    value(MESSAGE, "anchor", "entityid"),
    value(MESSAGE, "scope", "entityid"),
    value(MESSAGE, "decision", "entityid"),
    value(MESSAGE, "priority", "string"),
    value(MESSAGE, "status", "string"),
    value(MESSAGE, "context", "json"),
];
const MESSAGE: &str = Kind::Message.component();

const OF_THE_MARK: Place = value(MIGRATED, MIGRATION, "string");

impl Place {
    fn is_in(&self, own: &Own) -> bool {
        let definition = own.definition(self.component, self.property);
        definition.is_some_and(|it| (it.backend.as_str(), it.value_type.as_str()) == (self.backend, self.value_type))
    }

    fn refusal(&self) -> Refusal {
        let Self { component, property, backend, value_type } = *self;
        Refusal::NoPlaceFor { component, property, backend, value_type }
    }
}

/// What the store lacks of what is written under in it. The status of a task on hold is not looked for: the
/// task has one.
pub fn refused(own: &Own, kinds: &Kinds, holds: &Holds) -> Vec<Refusal> {
    let of_former_ids = kinds.citable().next().is_some().then_some(&OF_A_FORMER_ID[..]);
    let of_comments = (!holds.standing.is_empty()).then_some(&OF_A_HOLDS_COMMENT[..]);
    let written_under = [of_former_ids, of_comments].into_iter().flatten().flatten();
    let mut refused: Vec<Refusal> = written_under.filter(|place| !place.is_in(own)).map(Place::refusal).collect();
    // One that is not there is made. One that is there is what later builds of fwd find under the label.
    if let Some(component) = own.component(MIGRATED) {
        if !OF_THE_MARK.is_in(own) || own.properties(MIGRATED) != 1 {
            refused.push(Refusal::AnotherMark { component });
        }
    }
    refused
}

/// Where fwd's own definitions are in the new store.
///
/// # Panics
/// Where the store lacks one that is asked for, for which [`refused`] refuses it.
#[derive(Clone, Copy)]
pub struct Places<'a> {
    pub own: Own<'a>,
    pub translation: &'a Translation,
}

impl Places<'_> {
    pub fn component(&self, label: &str) -> ComponentId {
        ComponentId::EntityId(self.new_id(self.own.component(label), label))
    }

    pub fn property(&self, label: &str, name: &str) -> PropertyId {
        PropertyId::EntityId(self.new_id(self.own.property(label, name), name))
    }

    fn new_id(&self, old: Option<Id32>, name: &str) -> EntityId {
        self.translation.record_ids[&old.unwrap_or_else(|| panic!("the store does not define {name}"))]
    }
}

#[cfg(test)]
mod tests;
