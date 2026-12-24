//! The mark that tells what fwd's own programs added from what a person wrote: a component with one word in it.
//! An old store defines it where such a program ran on it before, and then its definition is carried.

use super::{Added, Rules};
use crate::findings::{Check, Findings, Side};
use crate::store::{BuiltInComponent, Component, Id, Property};

/// The label of the mark's component, and the name of its property.
const LABEL: &str = "migrated";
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
    let property = component.and_then(|component| catalog.property_of(component, PROPERTY)).filter(|id| {
        let definition = &catalog.properties[id];
        definition.backend.as_deref() == Some("lww") && definition.value_type.as_deref() == Some("string")
    });
    let mut declarations = catalog.declarations.iter().filter(|(_, declaration)| {
        component.is_some()
            && declaration.component == component
            && property.is_some()
            && declaration.property == property
    });
    let made = [
        (component, BuiltInComponent::Component, "its component"),
        (property, BuiltInComponent::Property, "its property"),
        (declarations.next().map(|(id, _)| *id), BuiltInComponent::Declaration, "its declaration"),
    ];
    for (id, kind, part) in made {
        let record = id.and_then(|id| added.iter().find(|(added, _)| *added == id));
        match record {
            Some((id, record)) if record.components.iter().eq([&Component::BuiltIn(kind)]) => {
                let creation = rules.new.creation_of(record);
                if creation.is_some_and(|event| event.timestamp != rules.time) {
                    findings.in_store(Check::AddedAtAnotherTime, Side::New, Some(*id), None);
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

#[cfg(test)]
mod tests;
