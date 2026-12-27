//! The definitions a store holds: its components, their properties, and which component declares which
//! property.

use std::collections::BTreeMap;

use super::{BuiltInComponent, BuiltInProperty, Component, Id, Property, Record};

/// What the catalog's records say at present, by their ids. A definition that lacks one of its values
/// has `None` for it.
#[derive(Default)]
pub struct Catalog {
    pub components: BTreeMap<Id, ComponentDefinition>,
    pub properties: BTreeMap<Id, PropertyDefinition>,
    pub declarations: BTreeMap<Id, Declaration>,
}

pub struct ComponentDefinition {
    pub label: Option<String>,
    pub name: Option<String>,
}

pub struct PropertyDefinition {
    /// The component it was made for.
    pub component: Option<Id>,
    pub name: Option<String>,
    /// `lww` for a last-writer-wins value, `yrs` for a collaborative text.
    pub backend: Option<String>,
    pub value_type: Option<String>,
}

pub struct Declaration {
    pub component: Option<Id>,
    pub property: Option<Id>,
}

impl Catalog {
    pub(super) fn of(records: &BTreeMap<Id, Record>) -> Self {
        let mut catalog = Catalog::default();
        for (id, record) in records {
            let text = |property| {
                record.value(Property::BuiltIn(property)).and_then(|value| value.as_text()).map(str::to_owned)
            };
            let reference = |property| record.value(Property::BuiltIn(property)).and_then(|value| value.as_reference());
            if record.components.contains(&Component::BuiltIn(BuiltInComponent::Component)) {
                let definition =
                    ComponentDefinition { label: text(BuiltInProperty::Label), name: text(BuiltInProperty::Name) };
                catalog.components.insert(*id, definition);
            }
            if record.components.contains(&Component::BuiltIn(BuiltInComponent::Property)) {
                let definition = PropertyDefinition {
                    component: reference(BuiltInProperty::MintedFor),
                    name: text(BuiltInProperty::Name),
                    backend: text(BuiltInProperty::Backend),
                    value_type: text(BuiltInProperty::ValueType),
                };
                catalog.properties.insert(*id, definition);
            }
            if record.components.contains(&Component::BuiltIn(BuiltInComponent::Declaration)) {
                let declaration = Declaration {
                    component: reference(BuiltInProperty::Model),
                    property: reference(BuiltInProperty::Property),
                };
                catalog.declarations.insert(*id, declaration);
            }
        }
        catalog
    }

    pub fn label(&self, component: Id) -> Option<&str> {
        self.components.get(&component)?.label.as_deref()
    }

    /// Every component with this label. The old store has two of one label, the Commons' and fwd's own.
    pub fn labelled<'a>(&'a self, label: &'a str) -> impl Iterator<Item = Id> + 'a {
        let found = self.components.iter().filter(move |(_, definition)| definition.label.as_deref() == Some(label));
        found.map(|(id, _)| *id)
    }

    /// The property that was made for the component under this name.
    pub fn property_of(&self, component: Id, name: &str) -> Option<Id> {
        let mut properties = self.properties.iter();
        let found = properties.find(|(_, definition)| {
            definition.component == Some(component) && definition.name.as_deref() == Some(name)
        });
        found.map(|(id, _)| *id)
    }

    /// The declaration of the property for the component.
    pub fn declaration_of(&self, component: Id, property: Id) -> Option<Id> {
        let mut declarations = self.declarations.iter();
        let found = declarations.find(|(_, declaration)| {
            declaration.component == Some(component) && declaration.property == Some(property)
        });
        found.map(|(id, _)| *id)
    }

    /// A property as a finding names it: its component's label and its own name, or its id where the
    /// catalog does not say them.
    pub fn name_of(&self, property: Property) -> String {
        match property {
            Property::BuiltIn(property) => property.name().to_owned(),
            Property::Defined(id) => self.label_and_name(id).unwrap_or_else(|| id.to_string()),
        }
    }

    /// A property whose column is listed twice or is missing, as a finding names it. Findings that say the same are
    /// one, and two properties of one component can have one name: a property that is not built in is always named
    /// with its id.
    pub fn name_with_id_of(&self, property: Property) -> String {
        match property {
            Property::BuiltIn(property) => property.name().to_owned(),
            Property::Defined(id) => {
                self.label_and_name(id).map_or_else(|| id.to_string(), |name| format!("{name} {id}"))
            }
        }
    }

    fn label_and_name(&self, property: Id) -> Option<String> {
        let definition = self.properties.get(&property)?;
        Some(format!("{}.{}", self.label(definition.component?)?, definition.name.as_deref()?))
    }

    /// A component as a finding names it. Findings that say the same are one, and labels can be equal: a component
    /// that is not built in is always named with its id.
    pub fn name_of_component(&self, component: Component) -> String {
        match component {
            Component::BuiltIn(BuiltInComponent::System) => "system".to_owned(),
            Component::BuiltIn(BuiltInComponent::Component) => "component".to_owned(),
            Component::BuiltIn(BuiltInComponent::Property) => "property".to_owned(),
            Component::BuiltIn(BuiltInComponent::Declaration) => "declaration".to_owned(),
            Component::Defined(id) => self.label(id).map_or_else(|| id.to_string(), |label| format!("{label} {id}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{BuiltInComponent, Catalog, Component, ComponentDefinition, Id, Property, PropertyDefinition};

    #[test]
    fn no_two_components_have_one_name_whatever_their_labels_say() {
        let not_defined = Id([9; 32]);
        let labels = [Some("property".to_owned()), Some("property".to_owned()), Some(not_defined.to_string()), None];
        let ids = (1..).map(|byte| Id([byte; 32]));
        let components = ids.zip(labels).map(|(id, label)| (id, ComponentDefinition { label, name: None })).collect();
        let catalog = Catalog { components, ..Catalog::default() };
        let defined = catalog.components.keys().copied().chain([not_defined]).map(Component::Defined);
        let mut names: Vec<_> = defined
            .chain([Component::BuiltIn(BuiltInComponent::Property)])
            .map(|component| catalog.name_of_component(component))
            .collect();
        names.sort();
        assert!(names.windows(2).all(|two| two[0] != two[1]), "{names:?}");
    }

    #[test]
    fn a_property_is_named_by_its_id_where_the_catalog_does_not_say_its_label_or_name() {
        let [thing, no_label, not_defined] = [101, 102, 103].map(|byte| Id([byte; 32]));
        let component = |label| ComponentDefinition { label, name: None };
        let components = [(thing, component(Some("thing".to_owned()))), (no_label, component(None))].into();
        let count = || Some("count".to_owned());
        let without_a_name =
            [(Some(thing), None), (None, count()), (Some(no_label), count()), (Some(not_defined), count())];
        let definitions = [(Some(thing), count()), (Some(thing), count())].into_iter().chain(without_a_name);
        let properties = (1..).map(|byte| Id([byte; 32])).zip(definitions).map(|(id, (component, name))| {
            (id, PropertyDefinition { component, name, backend: None, value_type: None })
        });
        let catalog = Catalog { components, properties: properties.collect(), ..Catalog::default() };

        let ids: Vec<_> = catalog.properties.keys().copied().chain([not_defined]).collect();
        let (named, not_named) = ids.split_at(2);
        for id in named {
            assert_eq!(catalog.name_of(Property::Defined(*id)), "thing.count");
            assert_eq!(catalog.name_with_id_of(Property::Defined(*id)), format!("thing.count {id}"));
        }
        for id in not_named {
            assert_eq!(catalog.name_of(Property::Defined(*id)), id.to_string());
            assert_eq!(catalog.name_with_id_of(Property::Defined(*id)), id.to_string());
        }
    }
}
