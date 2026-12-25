//! The component that marks what a conversion wrote and no one said.

use ankurah::proto::{Event, SystemComponent, SystemProperty};
use ankurah::{ComponentId, PropertyId, Value};

use super::nonce;
use super::places::{Places, MIGRATION};
use crate::carry::added::NewRecord;
use crate::carry::change::WriteError;
use crate::fwd::former::known::MIGRATED;

pub struct Mark {
    pub component: ComponentId,
    /// Says which conversion wrote the record.
    pub migration: PropertyId,
    /// The creation events of the two definitions and of the declaration, where the store had none.
    pub definitions: Vec<Event>,
}

impl Mark {
    /// The one that the store has, or one that is made.
    pub fn of(places: &Places, time: u64) -> Result<Self, WriteError> {
        if places.own.component(MIGRATED).is_none() {
            return Self::made(time);
        }
        Ok(Self {
            component: places.component(MIGRATED),
            migration: places.property(MIGRATED, MIGRATION),
            definitions: Vec::new(),
        })
    }

    /// As a node registers a component with one property: fwd finds it by its label, and the property by its
    /// name.
    fn made(time: u64) -> Result<Self, WriteError> {
        let string = |string: &str| Some(Value::String(string.to_owned()));
        let definition = |what: &str, of: SystemComponent, entries: &[(SystemProperty, Option<Value>)]| {
            let entries = entries.iter().map(|(property, value)| (PropertyId::System(*property), value.clone()));
            let record =
                NewRecord { entries: entries.collect(), text: None, components: vec![ComponentId::System(of)] };
            record.creation(nonce("definition of the mark", what.as_bytes()), time)
        };
        let component = definition(
            "component",
            SystemComponent::Model,
            &[(SystemProperty::Label, string(MIGRATED)), (SystemProperty::Name, string("Migrated"))],
        )?;
        let property = definition(
            "property",
            SystemComponent::Property,
            &[
                (SystemProperty::Name, string(MIGRATION)),
                (SystemProperty::MintedFor, Some(Value::Ref(component.entity_id))),
                (SystemProperty::Backend, string("lww")),
                (SystemProperty::ValueType, string("string")),
                (SystemProperty::TargetModel, None),
            ],
        )?;
        let declaration = definition(
            "declaration",
            SystemComponent::ModelProperty,
            &[
                (SystemProperty::Model, Some(Value::Ref(component.entity_id))),
                (SystemProperty::Property, Some(Value::Ref(property.entity_id))),
                (SystemProperty::Optional, Some(Value::Bool(false))),
            ],
        )?;
        Ok(Self {
            component: ComponentId::EntityId(component.entity_id),
            migration: PropertyId::EntityId(property.entity_id),
            definitions: vec![component, property, declaration],
        })
    }
}

#[cfg(test)]
mod tests;
