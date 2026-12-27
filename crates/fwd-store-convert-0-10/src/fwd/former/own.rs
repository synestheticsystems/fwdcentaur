//! fwd's own components and properties in the catalog of an old store. A node made their definitions, so
//! their ids differ from store to store, and each is found by what fwd called it.

use std::collections::BTreeMap;

use crate::carry::c8df01cc::shapes::Id32;
use crate::carry::c8df01cc::survey::{Catalog, ComponentName, Declaration, PropertyDef};
use crate::fwd::commons;
use crate::fwd::refusal::Refusal;

#[derive(Debug, Clone, Copy)]
pub struct Own<'a> {
    catalog: &'a Catalog,
}

impl<'a> Own<'a> {
    /// Refuses a catalog in which a label or a name does not tell one definition.
    pub fn of(catalog: &'a Catalog) -> Result<Self, Vec<Refusal>> {
        let mut refused = Vec::new();
        let mut by_label: BTreeMap<&str, Id32> = BTreeMap::new();
        for (id, definition) in catalog.models.iter().filter(|(_, definition)| definition.node_made) {
            let label = definition.label.as_str();
            // The new store's catalog keeps one component for a label, and the Commons' own are in it.
            if by_label.insert(label, *id).is_some() || label.starts_with(commons::NAMESPACE) {
                refused.push(Refusal::LabelTwice { label: label.to_owned(), component: *id });
            }
            let mut by_name: BTreeMap<&str, Id32> = BTreeMap::new();
            for declaration in catalog.declarations.iter().filter(|declaration| declaration.model == *id) {
                let Some(property) = catalog.properties.get(&declaration.property) else { continue };
                if by_name.insert(&property.name, declaration.property).is_some() {
                    let property = format!("{label}.{}", property.name);
                    refused.push(Refusal::NameTwice { property, declaration: declaration.id });
                }
            }
        }
        match refused.is_empty() {
            true => Ok(Self { catalog }),
            false => Err(refused),
        }
    }

    pub fn component(&self, label: &str) -> Option<Id32> {
        self.catalog.named(&ComponentName::NodeMade(label.to_owned())).next()
    }

    /// That the component labelled `label` declares a property `name`.
    pub fn declaration(&self, label: &str, name: &str) -> Option<&'a Declaration> {
        self.catalog.declarations(self.component(label)?, name).next()
    }

    /// How the property `name` of the component labelled `label` is defined.
    pub fn definition(&self, label: &str, name: &str) -> Option<&'a PropertyDef> {
        self.catalog.properties.get(&self.property(label, name)?)
    }

    /// How many properties the component labelled `label` declares.
    pub fn properties(&self, label: &str) -> usize {
        let of = self.component(label);
        self.catalog.declarations.iter().filter(|declaration| Some(declaration.model) == of).count()
    }

    /// The id of the property `name` of the component labelled `label`.
    pub fn property(&self, label: &str, name: &str) -> Option<Id32> {
        self.declaration(label, name).map(|declaration| declaration.property)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::made_store::MadeStore;

    /// What refuses the catalog of the store, of which there is one thing.
    fn refusal(store: &MadeStore) -> Refusal {
        let survey = store.survey();
        let mut refused = Own::of(&survey.catalog).expect_err("a catalog that is refused");
        assert_eq!(refused.len(), 1, "{refused:?}");
        refused.remove(0)
    }

    #[test]
    fn a_second_component_of_a_label_is_refused() {
        let mut store = MadeStore::new();
        store.made.component("task", "tide");
        let refused = refusal(&store);
        assert!(matches!(&refused, Refusal::LabelTwice { label, .. } if label == "task"), "{refused}");
    }

    #[test]
    fn a_component_that_a_node_made_under_a_label_of_the_commons_is_refused() {
        let mut store = MadeStore::new();
        store.made.component("org.ankurah.commons.records.title", "tide");
        let refused = refusal(&store);
        assert!(matches!(&refused, Refusal::LabelTwice { label, .. } if label.ends_with("title")), "{refused}");
    }

    #[test]
    fn a_second_property_of_one_name_is_refused_and_one_of_another_component_is_not() {
        let mut store = MadeStore::new();
        let [task, scope] = ["task", "scope"].map(|label| store.component(label));
        store.made.property(scope, "what", "lww", "string");
        assert!(Own::of(&store.survey().catalog).is_ok());
        store.made.property(task, "what", "lww", "string");
        let refused = refusal(&store);
        assert!(matches!(&refused, Refusal::NameTwice { property, .. } if property == "task.what"), "{refused}");
    }

    #[test]
    fn a_property_is_found_by_the_label_that_a_node_made_and_not_by_a_minted_one() {
        let store = MadeStore::new();
        let own = Own::of(&store.fixture.catalog).unwrap();
        let attribution = own.component("records.attribution").unwrap();
        assert!(store.fixture.catalog.models[&attribution].node_made);
        assert_eq!(own.component("cognition.intention"), None);
        assert_eq!(own.property("task", "tide"), None);
    }
}
