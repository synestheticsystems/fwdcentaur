mod declared;

use super::*;
use crate::carry::c8df01cc::survey::Unknown;
use crate::fwd::Refusal;
use crate::testing::made_store::{id, json, string, MadeStore};

#[test]
fn every_component_and_every_word_of_the_fixture_is_known() {
    let store = MadeStore::new();
    store.fixture.require_known(&known(&store.minted)).unwrap();
}

/// A property that no store defines would be held to nothing, and nobody told.
#[test]
fn each_property_of_fixed_words_is_one_that_a_store_defines() {
    let store = MadeStore::new();
    let words = known(&store.minted).words;
    assert_eq!(words.len(), 14);
    for FixedWords { component, property, .. } in words {
        assert_eq!(store.fixture.catalog.properties_named(&component, &property).count(), 1, "{property}");
    }
}

#[test]
fn a_relation_of_a_kind_that_fwd_has_no_word_for_is_refused() {
    let mut store = MadeStore::new();
    let (project, principal) = (store.project, store.principal);
    let mut relation = |kind| {
        let values = [
            ("relation.project", id(project)),
            ("relation.from_id", id(principal)),
            ("relation.to_id", id(principal)),
            ("relation.kind", string(kind)),
            ("relation.status", string("accepted")),
            ("relation.via", json("{}")),
        ];
        store.record(&["relation"], &values, &[])
    };
    relation("mention");
    let unknown = relation("remembers");
    let refusal = store.refusal();
    let Refusal::Unknown(Unknown::Word { word, records: 1, first, .. }) = &refusal else { panic!("{refusal}") };
    assert_eq!((word.as_str(), *first), ("remembers", unknown));
}

#[test]
fn a_record_in_a_component_that_no_build_on_the_former_pin_had_is_refused() {
    let mut store = MadeStore::new();
    let (component, _) = store.made.component("memory", "words");
    let task = store.task(&[]);
    store.made.update(task, &[component], &[]);
    let refusal = store.refusal();
    let Refusal::Unknown(Unknown::Component { component, records: 1, first }) = &refusal else { panic!("{refusal}") };
    assert!(component.starts_with("memory (") && *first == task, "{refusal}");
}
