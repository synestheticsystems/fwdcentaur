//! What each old id is in the new store.

use std::collections::{HashMap, HashSet};

use ankurah::proto::{SystemComponent, SystemProperty};
use ankurah::{ComponentId, EntityId, PropertyId, ValueType};

use super::findings::cannot_carry::{CannotCarry, Role};
use crate::carry::c8df01cc::shapes::{self as old, Id32};
use crate::carry::c8df01cc::survey::{PropertyDef, Survey};
use crate::carry::translation::plan::{Moved, NewDefinition, Plan};

/// The new ids of records known so far: a record's is known once its creation event is translated.
pub(super) struct NewIds<'a> {
    pub survey: &'a Survey,
    pub plan: &'a Plan,
    pub records: HashMap<Id32, EntityId>,
    old_events: HashSet<Id32>,
}

/// Where the values of an old property go, and what its definition says they are.
pub(super) struct Target<'a> {
    pub to: To,
    pub backend: &'a str,
    pub value_type: &'a str,
}

pub(super) enum To {
    /// The property of this id.
    Property(PropertyId),
    /// The property of this id, whose values are texts where the old ones are strings.
    Text(PropertyId),
}

/// What a string that has the shape of an id names.
pub(super) enum Named {
    Record(EntityId),
    Event,
    Nothing,
}

impl<'a> NewIds<'a> {
    pub fn new(survey: &'a Survey, plan: &'a Plan) -> Self {
        let old_events = survey.records.iter().flat_map(|record| &record.events).map(|event| event.id).collect();
        Self { survey, plan, records: HashMap::new(), old_events }
    }

    pub fn is_carried(&self, record: &Id32) -> bool {
        self.survey.index.contains_key(record) && !self.plan.not_carried.contains_key(record)
    }

    fn require_carried(&self, role: Role, id: &Id32) -> Result<(), CannotCarry> {
        match self.plan.not_carried.get(id) {
            Some(why) => Err(CannotCarry::NotCarried { role, id: *id, why }),
            None => Ok(()),
        }
    }

    /// The new id of a record of the store.
    fn record(&self, role: Role, id: &Id32) -> Result<EntityId, CannotCarry> {
        self.require_carried(role, id)?;
        self.records.get(id).copied().ok_or(CannotCarry::NamesRefused { role, id: *id })
    }

    /// The new id of a definition: that of the one in its place, or its own as the record it is.
    fn definition(&self, role: Role, id: &Id32) -> Result<EntityId, CannotCarry> {
        self.plan.mapped.get(id).map_or_else(|| self.record(role, id), |id| Ok(*id))
    }

    /// The new id of the component that `id` is in the old store.
    fn old_component(&self, id: &Id32) -> Result<EntityId, CannotCarry> {
        let role = Role::Component;
        match self.survey.catalog.models.contains_key(id) {
            true => self.definition(role, id),
            false => Err(CannotCarry::NotDefined { role, id: *id }),
        }
    }

    pub fn new_component(&self, component: &NewDefinition) -> Result<EntityId, CannotCarry> {
        match component {
            NewDefinition::Of(id) => Ok(*id),
            NewDefinition::InPlaceOf(old) => self.old_component(old),
        }
    }

    fn old_property(&self, id: &Id32) -> Result<&'a PropertyDef, CannotCarry> {
        self.survey.catalog.properties.get(id).ok_or(CannotCarry::NotDefined { role: Role::Property, id: *id })
    }

    pub fn new_property(&self, property: &NewDefinition) -> Result<PropertyId, CannotCarry> {
        Ok(PropertyId::EntityId(match property {
            NewDefinition::Of(id) => *id,
            NewDefinition::InPlaceOf(old) => {
                self.old_property(old)?;
                self.definition(Role::Property, old)?
            }
        }))
    }

    /// What an event that adds a record to `component` adds it to: that component, then those it brings.
    pub fn components(&self, component: &old::ModelId) -> Result<Vec<ComponentId>, CannotCarry> {
        let id = match component {
            old::ModelId::System(system) => {
                let new = system_component(*system).ok_or(CannotCarry::SystemComponent)?;
                return Ok(vec![ComponentId::System(new)]);
            }
            old::ModelId::EntityId(id) => id,
        };
        let brought = self.plan.brings.get(id).into_iter().flatten().map(|brought| self.new_component(brought));
        std::iter::once(self.old_component(id)).chain(brought).map(|id| Ok(ComponentId::EntityId(id?))).collect()
    }

    pub fn target(&self, property: &old::PropertyId) -> Result<Target<'a>, CannotCarry> {
        let id = match property {
            old::PropertyId::Id => return Err(CannotCarry::IdProperty),
            old::PropertyId::System(system) => {
                let (new, value_type) = system_property(*system).ok_or(CannotCarry::ItemProperty)?;
                return Ok(Target { to: To::Property(PropertyId::System(new)), backend: "lww", value_type });
            }
            old::PropertyId::EntityId(id) => id,
        };
        let definition = self.old_property(id)?;
        let to = match self.plan.moved.get(id) {
            Some(Moved::To(new)) => To::Property(self.new_property(new)?),
            Some(Moved::ToText(new)) => To::Text(self.new_property(new)?),
            None => To::Property(self.new_property(&NewDefinition::InPlaceOf(*id))?),
        };
        Ok(Target { to, backend: &definition.backend, value_type: &definition.value_type })
    }

    /// What a reference to `id` refers to in the new store; none where the store holds no such record and
    /// the plan says so.
    pub fn reference(&self, id: &Id32) -> Result<Option<EntityId>, CannotCarry> {
        let role = Role::Reference;
        match self.survey.index.contains_key(id) {
            true => self.record(role, id).map(Some),
            false if self.plan.absent.contains(id) => Ok(None),
            false => Err(CannotCarry::NotInStore { role, id: *id }),
        }
    }

    /// What `string` names in the store, if it has the shape of an id.
    pub fn named(&self, string: &str) -> Result<Option<Named>, CannotCarry> {
        Ok(match Id32::from_base64(string) {
            Ok(id) if self.survey.index.contains_key(&id) => Some(Named::Record(self.record(Role::InValue, &id)?)),
            Ok(id) if self.old_events.contains(&id) => Some(Named::Event),
            _ => has_the_shape_of_an_id(string).then_some(Named::Nothing),
        })
    }

    /// Whether `string` is, whole, the id of a record of the store, which must be one that is carried. It need not
    /// have a new id yet: no event waits for a string that is carried as it is.
    pub fn is_a_carried_record(&self, string: &str) -> Result<bool, CannotCarry> {
        let Some(id) = self.record_of_the_store(string) else { return Ok(false) };
        self.require_carried(Role::InValue, &id)?;
        Ok(true)
    }

    /// The record of which `string` is, whole, the id.
    pub fn record_of_the_store(&self, string: &str) -> Option<Id32> {
        Id32::from_base64(string).ok().filter(|id| self.survey.index.contains_key(id))
    }
}

/// Ankurah's own component in its new numbering; the system component has none.
fn system_component(component: old::SystemModel) -> Option<SystemComponent> {
    match component {
        old::SystemModel::System => None,
        old::SystemModel::Model => Some(SystemComponent::Model),
        old::SystemModel::Property => Some(SystemComponent::Property),
        old::SystemModel::ModelProperty => Some(SystemComponent::ModelProperty),
    }
}

/// Ankurah's own property in its new numbering, with the kind of its values; `item` has none.
fn system_property(property: old::SystemProperty) -> Option<(SystemProperty, &'static str)> {
    use old::SystemProperty as Old;
    Some(match property {
        Old::Item => return None,
        Old::Label => (SystemProperty::Label, "string"),
        Old::Name => (SystemProperty::Name, "string"),
        Old::MintedFor => (SystemProperty::MintedFor, "entityid"),
        Old::Backend => (SystemProperty::Backend, "string"),
        Old::ValueType => (SystemProperty::ValueType, "string"),
        Old::TargetModel => (SystemProperty::TargetModel, "entityid"),
        Old::Model => (SystemProperty::Model, "entityid"),
        Old::Property => (SystemProperty::Property, "entityid"),
        Old::Optional => (SystemProperty::Optional, "bool"),
    })
}

/// Whether `value` is of the kind that a definition calls `value_type`.
pub(super) fn is_of(value: &ankurah::Value, value_type: &str) -> bool {
    ValueType::from_property_str(value_type) == Some(ValueType::of(value))
}

/// 43 characters of the alphabet ids are written in. Not each such string is an id: the last character
/// of one is of fewer.
fn has_the_shape_of_an_id(string: &str) -> bool {
    string.len() == 43 && string.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}
