//! The definitions a store holds of its components and properties, as its own records state them.

use std::collections::BTreeMap;
use std::fmt;

use super::{Fault, Faults, Record};
use crate::carry::c8df01cc::shapes::{EventBody, Id32, ModelId, PropertyId, SystemModel, SystemProperty, Value};

/// What names a component in any store. The id of a definition a node made differs from store to
/// store, so such a component is named by its label; one made outside a node has its id wherever it
/// is.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum ComponentName {
    /// Ankurah's own.
    BuiltIn(SystemModel),
    /// By the id of its definition, which was made outside a node, or which the store does not hold.
    Minted(Id32),
    /// By the label of its definition, which a node made.
    NodeMade(String),
}

impl fmt::Display for ComponentName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BuiltIn(system) => write!(f, "system:{system:?}"),
            Self::Minted(id) => fmt::Display::fmt(id, f),
            Self::NodeMade(label) => f.write_str(label),
        }
    }
}

/// A component's definition, as its catalog record's present values state it.
#[derive(Debug, Clone)]
pub struct ModelDef {
    pub label: String,
    /// Whether its creation event names a system root, as that of every record a node makes does.
    pub node_made: bool,
}

/// A property's definition.
#[derive(Debug, Clone)]
pub struct PropertyDef {
    pub name: String,
    pub backend: String,
    pub value_type: String,
    pub minted_for: Option<Id32>,
}

/// That a component declares a property.
#[derive(Debug, Clone)]
pub struct Declaration {
    pub id: Id32,
    pub model: Id32,
    pub property: Id32,
}

#[derive(Debug, Default, Clone)]
pub struct Catalog {
    pub models: BTreeMap<Id32, ModelDef>,
    pub properties: BTreeMap<Id32, PropertyDef>,
    pub declarations: Vec<Declaration>,
}

impl Catalog {
    pub(super) fn of(records: &[Record], faults: &mut Faults) -> Self {
        let mut catalog = Self::default();
        for record in records {
            let Some(system) = record.system_model() else { continue };
            if let Err(lacking) = catalog.add(record, system) {
                faults.add(Fault::CatalogValueMissing { record: record.id, lacking });
            }
        }
        catalog
    }

    /// Adds what a catalog record defines, or says what it lacks for that, also of what nobody reads here: one
    /// that lacks it is none that a node or the Commons wrote.
    fn add(&mut self, record: &Record, system: SystemModel) -> Result<(), &'static str> {
        let value = |property: SystemProperty| record.value(&PropertyId::System(property));
        let text = |property: SystemProperty| match value(property) {
            Some(Value::String(text)) => Ok(text.clone()),
            _ => Err(property.as_str()),
        };
        let reference = |property: SystemProperty| match value(property) {
            Some(Value::EntityId(id)) => Ok(*id),
            _ => Err(property.as_str()),
        };
        match system {
            SystemModel::System => {}
            SystemModel::Model => {
                let node_made = !matches!(record.genesis().body, EventBody::Genesis { system: None, .. });
                let label = text(SystemProperty::Label)?;
                text(SystemProperty::Name)?;
                self.models.insert(record.id, ModelDef { label, node_made });
            }
            SystemModel::Property => {
                let definition = PropertyDef {
                    name: text(SystemProperty::Name)?,
                    backend: text(SystemProperty::Backend)?,
                    value_type: text(SystemProperty::ValueType)?,
                    // A property may have been made for no one component.
                    minted_for: reference(SystemProperty::MintedFor).ok(),
                };
                self.properties.insert(record.id, definition);
            }
            SystemModel::ModelProperty => {
                let Some(Value::Bool(_)) = value(SystemProperty::Optional) else {
                    return Err(SystemProperty::Optional.as_str());
                };
                let (model, property) = (reference(SystemProperty::Model)?, reference(SystemProperty::Property)?);
                self.declarations.push(Declaration { id: record.id, model, property });
            }
        }
        Ok(())
    }

    pub fn component_name(&self, component: &ModelId) -> ComponentName {
        match component {
            ModelId::System(system) => ComponentName::BuiltIn(*system),
            ModelId::EntityId(id) => match self.models.get(id) {
                Some(ModelDef { label, node_made: true, .. }) => ComponentName::NodeMade(label.clone()),
                _ => ComponentName::Minted(*id),
            },
        }
    }

    /// The definitions `name` names: a node can have registered one label twice.
    pub fn named<'a>(&'a self, name: &'a ComponentName) -> impl Iterator<Item = Id32> + 'a {
        self.models.keys().copied().filter(move |id| self.component_name(&ModelId::EntityId(*id)) == *name)
    }

    /// That a component declares a property under `name`: more than once where two properties have that name.
    pub fn declarations<'a: 'b, 'b>(
        &'a self,
        component: Id32,
        name: &'b str,
    ) -> impl Iterator<Item = &'a Declaration> + 'b {
        let of_component = self.declarations.iter().filter(move |declaration| declaration.model == component);
        of_component
            .filter(move |declaration| self.properties.get(&declaration.property).is_some_and(|def| def.name == name))
    }

    /// The properties that the components `component` names declare under `name`.
    pub fn properties_named<'a>(
        &'a self,
        component: &'a ComponentName,
        name: &'a str,
    ) -> impl Iterator<Item = PropertyId> + 'a {
        let declarations = self.named(component).flat_map(move |component| self.declarations(component, name));
        declarations.map(|declaration| PropertyId::EntityId(declaration.property))
    }

    /// A component as a message names it.
    pub fn model_label(&self, model: &ModelId) -> String {
        match model {
            ModelId::System(system) => format!("system:{system:?}"),
            ModelId::EntityId(id) => match self.models.get(id) {
                Some(def) => format!("{} ({})", def.label, &id.to_base64()[..8]),
                None => format!("no definition ({})", &id.to_base64()[..8]),
            },
        }
    }

    /// A property as a message names it.
    pub fn property_label(&self, property: &PropertyId) -> String {
        match property {
            PropertyId::Id => "id".into(),
            PropertyId::System(system) => format!("system:{}", system.as_str()),
            PropertyId::EntityId(id) => match self.properties.get(id) {
                Some(def) => {
                    let owner = def.minted_for.and_then(|model| self.models.get(&model));
                    let owner = owner.map_or("?", |model| model.label.as_str());
                    format!("{owner}.{} ({})", def.name, &id.to_base64()[..8])
                }
                None => format!("no definition ({})", &id.to_base64()[..8]),
            },
        }
    }
}
