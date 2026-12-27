//! The mark that tells what fwd's own programs added from what a person wrote: a component with one word in it.
//! An old store defines it where such a program ran on it before, and then its definition is carried.

use super::{text, Added, Rules};
use crate::findings::{Check, Findings, Side};
use crate::store::{BuiltInComponent, BuiltInProperty, Component, Entries, Event, Id, Operation, Property, Value};

/// The label and the name of the mark's component, and the name of its property, as fwd's own model has them.
const LABEL: &str = "migrated";
const NAME: &str = "Migrated";
const PROPERTY: &str = "migration";

/// The mark as the new store defines it.
pub struct Mark {
    pub component: Option<Component>,
    pub migration: Option<Property>,
}

/// Checks the definition of the mark among the `added` records, where the old store has none, and gives the
/// others back.
pub fn check<'a>(rules: &Rules<'_>, added: Added<'a>, findings: &mut Findings) -> (Mark, Added<'a>) {
    let catalog = &rules.new.catalog;
    if let Some(old) = rules.old.catalog.labelled(LABEL).next() {
        let property = rules.old.catalog.property_of(old, PROPERTY).and_then(|id| rules.translation.definition(id));
        let component = rules.translation.component(Component::Defined(old));
        return (Mark { component, migration: property.map(Property::Defined) }, added);
    }
    let component = catalog.labelled(LABEL).next();
    let property = component.and_then(|component| catalog.property_of(component, PROPERTY));
    let mut declarations = catalog.declarations.iter().filter(|(_, declaration)| {
        component.is_some()
            && declaration.component == component
            && property.is_some()
            && declaration.property == property
    });
    let declaration = declarations.next().map(|(id, _)| *id);
    let of_the_component = [(BuiltInProperty::Label, text(LABEL)), (BuiltInProperty::Name, text(NAME))];
    let of_the_property = [
        (BuiltInProperty::Name, text(PROPERTY)),
        (BuiltInProperty::MintedFor, component.map(Value::Reference)),
        (BuiltInProperty::Backend, text("lww")),
        (BuiltInProperty::ValueType, text("string")),
    ];
    let of_the_declaration = [
        (BuiltInProperty::Model, component.map(Value::Reference)),
        (BuiltInProperty::Property, property.map(Value::Reference)),
        (BuiltInProperty::Optional, Some(Value::Bool(false))),
    ];
    let made = [
        (component, BuiltInComponent::Component, &of_the_component[..], "its component"),
        (property, BuiltInComponent::Property, &of_the_property, "its property"),
        (declaration, BuiltInComponent::Declaration, &of_the_declaration, "its declaration"),
    ];
    for (id, kind, entries, part) in made {
        let record = id.and_then(|id| added.iter().find(|(added, _)| *added == id));
        match record.and_then(|(_, record)| rules.new.creation_of(record)) {
            Some(event) if defines(event, kind, entries) => {
                if event.timestamp != rules.time {
                    findings.in_store(Check::AddedAtAnotherTime, Side::New, id, None);
                }
                findings.count("new records without a partner: the definition of the mark", 1);
            }
            _ => findings.in_store(Check::MarkNotDefined, Side::New, id, Some(part.to_owned())),
        }
    }
    let ids: Vec<Id> = made.iter().filter_map(|(id, ..)| *id).collect();
    let others = added.into_iter().filter(|(id, _)| !ids.contains(id)).collect();
    (Mark { component: component.map(Component::Defined), migration: property.map(Property::Defined) }, others)
}

/// Whether the event makes a definition of this kind that says `entries`, and does nothing else. Ankurah passes over
/// a definition that lacks one of them, and writes to one that says another; so fwd would make a second mark beside
/// it, or change this one. Where a property holds no reference Ankurah says so by a cleared entry, or not at all.
fn defines(event: &Event, kind: BuiltInComponent, entries: &[(BuiltInProperty, Option<Value>)]) -> bool {
    let [Operation::Changes(changes), Operation::Membership(membership)] = &event.operations[..] else { return false };
    let [found] = &changes[..] else { return false };
    let says_no_target = |property: &Property, value: &Option<Value>| {
        kind == BuiltInComponent::Property
            && *property == Property::BuiltIn(BuiltInProperty::TargetModel)
            && value.is_none()
    };
    let found = found.iter().filter(|(property, value)| !says_no_target(property, value));
    let expected: Entries =
        entries.iter().map(|(property, value)| (Property::BuiltIn(*property), value.clone())).collect();
    *membership == Component::BuiltIn(kind) && found.eq(&expected)
}

#[cfg(test)]
mod tests;
