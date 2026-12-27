//! Whether both catalogs say of every minted definition what the table and the mint files say of it, and
//! whether the new catalog has all that it must.

use std::collections::BTreeSet;

use super::general::GeneralComponent;
use super::moved::{general_component, own_component};
use super::{DefinitionTable, Kind, Line, Road, COMMONS, GENERAL};
use crate::findings::{Check, Findings, Pair, Side};
use crate::store::{Component, Id, Property, Store, Value};

/// The label that fwd's old component of a scope of work has in the Commons now, the one that is not its
/// old label after `COMMONS`.
const SCOPE_NOW: &str = "org.ankurah.commons.scopes.scope";

/// The component of the kinds of edge, which are records and no definitions, by its old label.
const EDGE_KIND: &str = "graph.edge_kind";

/// The components of the old mint that fwd writes, whatever the store holds. With the six general ones
/// they are the fourteen that the new catalog always has.
const WRITTEN_BY_FWD: [&str; 8] = [
    super::INTENTION,
    "messaging.message",
    "text.quotation",
    "git.repository",
    "records.created",
    "records.edited",
    "records.closed",
    "records.attribution",
];

/// Checks every line of the table against the two catalogs, and the general components against their mint
/// files.
pub fn check_lines(table: &DefinitionTable, old: &Store, new: &Store, findings: &mut Findings) {
    for line in table.lines() {
        let name = format!("{}.{}", line.label, line.name);
        if !old_says(table, old, line) {
            findings.in_store(Check::OldDefinitionNotAsListed, Side::Old, Some(line.old_id), Some(name.clone()));
        }
        match line.new_id.filter(|id| new.records.contains_key(id)) {
            Some(id) if line.kind == Kind::Edge => {
                findings.in_store(Check::EdgeKindInNewStore, Side::New, Some(id), Some(name));
            }
            Some(id) if !new_says(table, old, new, line, id) => {
                findings.between_named(Check::NewDefinitionNotAsListed, Pair { old: line.old_id, new: id }, name);
            }
            _ => {}
        }
    }
    check_dropped(table, old, findings);
    check_general(new, findings);
    check_names(old, findings);
    check_placement(old, findings);
    if let Some(edge_kind) = table.component(EDGE_KIND).and_then(|line| line.new_id) {
        for (id, record) in &new.records {
            if record.components.contains(&Component::Defined(edge_kind)) {
                findings.in_store(Check::EdgeKindInNewStore, Side::New, Some(*id), None);
            }
        }
    }
}

/// Whether the old catalog's record of the line's old id is what the line says it is.
fn old_says(table: &DefinitionTable, old: &Store, line: &Line) -> bool {
    let component = table.component(&line.label).map(|line| line.old_id);
    match line.kind {
        Kind::Component => old.catalog.components.get(&line.old_id).is_some_and(|definition| {
            definition.label.as_ref() == Some(&line.label) && definition.name.as_ref() == Some(&line.name)
        }),
        Kind::Property => old.catalog.properties.get(&line.old_id).is_some_and(|definition| {
            definition.name.as_ref() == Some(&line.name) && component.is_some() && definition.component == component
        }),
        Kind::Declaration => old.catalog.declarations.get(&line.old_id).is_some_and(|declaration| {
            let property = table.property(&line.label, &line.name).map(|line| line.old_id);
            component.is_some()
                && declaration.component == component
                && property.is_some()
                && declaration.property == property
        }),
        Kind::Edge => old.records.get(&line.old_id).is_some_and(|record| {
            let name = table.property(&line.label, "name").map(|line| Property::Defined(line.old_id));
            component.is_some_and(|component| record.components.contains(&Component::Defined(component)))
                && name.and_then(|name| record.value(name)).and_then(Value::as_text) == Some(&line.name)
        }),
    }
}

/// Whether the new catalog's record of the line's new id, `id`, is what the old one has become.
fn new_says(table: &DefinitionTable, old: &Store, new: &Store, line: &Line, id: Id) -> bool {
    let component = match line.road {
        Road::Moved => home_of(line).map(|general| general.component),
        _ => table.component(&line.label).and_then(|line| line.new_id),
    };
    match line.kind {
        Kind::Component => new.catalog.components.get(&id).is_some_and(|definition| {
            let label = match line.road {
                Road::AnotherLabel => SCOPE_NOW.to_owned(),
                _ => format!("{COMMONS}{}", line.label),
            };
            definition.label.as_ref() == Some(&label) && definition.name.as_ref() == Some(&line.name)
        }),
        Kind::Property => {
            let (Some(before), Some(now)) = (old.catalog.properties.get(&line.old_id), new.catalog.properties.get(&id))
            else {
                return false;
            };
            // A description was a value and is a text; every other property is kept as it was.
            let backend = match line.road {
                Road::Moved => home_of(line).map(|general| general.backend),
                _ => before.backend.as_deref(),
            };
            now.name.as_ref() == Some(&line.name)
                && now.component == component
                && now.backend.as_deref() == backend
                && now.value_type == before.value_type
        }
        Kind::Declaration => new.catalog.declarations.get(&id).is_some_and(|declaration| {
            let property = table.property(&line.label, &line.name).and_then(|line| line.new_id);
            declaration.component == component && declaration.property == property
        }),
        Kind::Edge => false,
    }
}

/// The general component that has a moved property of the Commons' own, which it is named after.
fn home_of(line: &Line) -> Option<&'static GeneralComponent> {
    general_component(&format!("records.{}", line.name))
}

/// Whether no component of fwd's own has two properties of one name in the old catalog. What moved is found by its name,
/// so what stands under the second would stay where no build of fwd looks for it.
fn check_names(old: &Store, findings: &mut Findings) {
    let mut named = BTreeSet::new();
    for (id, definition) in &old.catalog.properties {
        let (Some(component), Some(name)) = (definition.component, &definition.name) else { continue };
        if old.made_in_a_node(component) && !named.insert((component, name)) {
            let name = old.catalog.name_of(Property::Defined(*id));
            findings.in_store(Check::NameOfTwoProperties, Side::Old, Some(*id), Some(name));
        }
    }
}

/// Whether the old catalog defines where a message's project stands now, which fwd's own components make and
/// no mint does.
fn check_placement(old: &Store, findings: &mut Findings) {
    let Some(message) = own_component(old, "message") else { return };
    let has_messages = old.records.values().any(|record| record.components.contains(&Component::Defined(message)));
    if has_messages && own_component(old, "placement").is_none() {
        findings.in_store(Check::PlacementNotDefined, Side::Old, Some(message), None);
    }
}

/// Whether the definitions of the general components that the new catalog has are as they were minted.
fn check_general(new: &Store, findings: &mut Findings) {
    for general in GENERAL.iter() {
        let component = new.catalog.components.get(&general.component);
        let property = new.catalog.properties.get(&general.property);
        let declaration = new.catalog.declarations.get(&general.declaration);
        let as_minted = [
            (general.component, component.is_some_and(|found| found.label.as_deref() == Some(general.label))),
            (
                general.property,
                property.is_some_and(|found| {
                    found.component == Some(general.component)
                        && found.name.as_deref() == Some(general.name)
                        && found.backend.as_deref() == Some(general.backend)
                        && found.value_type.as_deref() == Some(general.value_type)
                }),
            ),
            (
                general.declaration,
                declaration.is_some_and(|found| {
                    found.component == Some(general.component) && found.property == Some(general.property)
                }),
            ),
        ];
        for (id, as_minted) in as_minted {
            if new.records.contains_key(&id) && !as_minted {
                let file = Some(general.mint_file.to_owned());
                findings.in_store(Check::NewDefinitionNotAsMinted, Side::New, Some(id), file);
            }
        }
    }
}

/// Whether the new catalog holds, with all its properties and their declarations, each component that fwd
/// writes and each minted one that a record of the old store's is in that `is_carried`. One that is not carried
/// asks for nothing: no kind of edge is, so their component is not missed.
pub fn check_required(
    table: &DefinitionTable,
    old: &Store,
    is_carried: impl Fn(Id) -> bool,
    new: &Store,
    findings: &mut Findings,
) {
    let carried = old.records.iter().filter(|(id, _)| is_carried(**id));
    let used: BTreeSet<Component> = carried.flat_map(|(_, record)| record.components.iter().copied()).collect();
    let required = |line: &Line| {
        WRITTEN_BY_FWD.contains(&line.label.as_str())
            || table.component(&line.label).is_some_and(|line| used.contains(&Component::Defined(line.old_id)))
    };
    // What moved is a general component's now, and asked for with it.
    let is_the_component_s = |line: &&Line| line.kind != Kind::Edge && line.road != Road::Moved;
    let listed = table.lines().iter().filter(is_the_component_s).filter(|line| required(line));
    let listed = listed.filter_map(|line| Some((line.new_id?, format!("{}.{}", line.label, line.name))));
    let general = GENERAL.iter().flat_map(|general| general.ids().map(|id| (id, general.label.to_owned())));
    for (id, name) in listed.chain(general) {
        if !new.records.contains_key(&id) {
            findings.in_store(Check::DefinitionMissing, Side::New, Some(id), Some(name));
        }
    }
}

/// Whether the old store holds nothing under the properties that the new Commons does not have: no value,
/// none that was cleared, and no text. There is nowhere to carry one to.
fn check_dropped(table: &DefinitionTable, old: &Store, findings: &mut Findings) {
    let dropped = table.lines().iter().filter(|line| line.road == Road::Dropped && line.kind == Kind::Property);
    let dropped: BTreeSet<Id> = dropped.map(|line| line.old_id).collect();
    let mut held = |holder: Id, property: Id| {
        if dropped.contains(&property) {
            let name = Some(old.catalog.name_of(Property::Defined(property)));
            findings.in_store(Check::DroppedPropertyHeld, Side::Old, Some(holder), name);
        }
    };
    for event in &old.events {
        for (property, _) in event.entries() {
            if let Property::Defined(property) = property {
                held(event.id, *property);
            }
        }
        for key in event.text_changes().flat_map(|change| change.edit.keys()) {
            held(event.id, key);
        }
    }
    for (id, record) in &old.records {
        for key in record.state.iter().flat_map(|state| state.texts.keys()) {
            held(*id, *key);
        }
    }
}

#[cfg(test)]
mod tests;
