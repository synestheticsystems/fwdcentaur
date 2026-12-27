//! The mark that tells what fwd's own programs added from what a person wrote: a component with one word in it.
//! An old store defines it where such a program ran on it before, and then its definition is carried and must be whole.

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

/// Checks the definition of the mark, among the `added` records where the old store has none, and gives the
/// others back.
pub fn check<'a>(rules: &Rules<'_>, added: Added<'a>, findings: &mut Findings) -> (Mark, Added<'a>) {
    let catalog = &rules.new.catalog;
    if let Some(old) = rules.old.catalog.labelled(LABEL).next() {
        return (check_carried(rules, old, findings), added);
    }
    let component = catalog.labelled(LABEL).next();
    let property = component.and_then(|component| catalog.property_of(component, PROPERTY));
    let declaration =
        component.zip(property).and_then(|(component, property)| catalog.declaration_of(component, property));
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

/// Checks that the old store defines the mark it has as `component` as fwd's own model has it, and gives what the mark
/// became. The definition is carried as it is, so what it lacks there the new store lacks too. Why each word of it
/// counts is said at `defines`.
fn check_carried(rules: &Rules<'_>, component: Id, findings: &mut Findings) -> Mark {
    let catalog = &rules.old.catalog;
    let is_named = catalog.components[&component].name.as_deref() == Some(NAME);
    let property = catalog.property_of(component, PROPERTY);
    let is_a_word = property.and_then(|id| catalog.properties.get(&id)).is_some_and(|definition| {
        definition.backend.as_deref() == Some("lww") && definition.value_type.as_deref() == Some("string")
    });
    let declaration = property.and_then(|property| catalog.declaration_of(component, property));
    let is_declared = declaration.is_some_and(|id| {
        rules.old.records[&id].value(Property::BuiltIn(BuiltInProperty::Optional)) == Some(&Value::Bool(false))
    });
    for (is_right, part) in [(is_named, "its component"), (is_a_word, "its property"), (is_declared, "its declaration")]
    {
        if !is_right {
            findings.in_store(Check::MarkNotDefined, Side::Old, Some(component), Some(part.to_owned()));
        }
    }
    let migration = property.and_then(|id| rules.translation.definition(id)).map(Property::Defined);
    Mark { component: rules.translation.component(Component::Defined(component)), migration }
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
