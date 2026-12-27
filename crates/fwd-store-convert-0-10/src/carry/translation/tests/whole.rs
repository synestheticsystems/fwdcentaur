//! The fixture's three former stores, every event of them.

use std::cell::Cell;
use std::collections::BTreeSet;

use ankurah::core::property::backend::{PropertyBackend, YrsBackend};

use super::*;
use crate::carry::c8df01cc::shapes::EventBody;
use crate::carry::translation::plan::HoldsIds;
use crate::testing::fixture;

/// The root of the store, which is not carried, and the ids that its references name and it does not hold.
fn plan_for(survey: &Survey) -> Plan {
    let root = survey.records.iter().find(|record| record.system_model() == Some(old::SystemModel::System));
    let targets = survey.records.iter().flat_map(|record| &record.writes).filter_map(|write| match write.value {
        Some(old::Value::EntityId(id)) if !survey.index.contains_key(&id) => Some(id),
        _ => None,
    });
    Plan { absent: targets.collect(), ..root_aside(root.unwrap().id) }
}

#[test]
fn every_event_of_a_store_is_carried_with_its_nonce_its_time_and_its_place() {
    for folder in ["migrated", "unmigrated", "unmarked"] {
        let survey = fixture::survey(folder);
        let translation = Translation::of(&survey, &plan_for(&survey)).unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(translation.records.len(), survey.records.len() - 1);
        assert_eq!(translation.event_ids.len(), survey.event_count() - 1);
        let old_records = survey.records.iter().filter(|record| translation.record_ids.contains_key(&record.id));
        for (record, old) in translation.records.iter().zip(old_records) {
            assert_eq!((record.old, record.events.len()), (old.id, old.events.len()), "in the order of the store");
            assert_eq!(translation.record_ids[&old.id], record.new);
            for (CarriedEvent { new, old: of }, old) in record.events.iter().zip(&old.events) {
                assert_eq!((of, new.entity_id), (&old.id, record.new));
                new.validate_structure().unwrap();
                let (EventBody::Genesis { nonce, .. } | EventBody::Update { nonce, .. }) = &old.body;
                assert_eq!((new.nonce(), new.timestamp()), (nonce, old.body.timestamp()));
                assert_eq!((new.author(), new.is_entity_create()), (proto::AuthorId::Unknown, old.body.is_genesis()));
                assert_eq!(translation.event_ids[&old.id], new.id());
                let mut parents: Vec<_> =
                    old.parent.0.iter().map(|(at, id)| (*at, translation.event_ids[id].clone())).collect();
                parents.sort_by(|(_, a), (_, b)| a.cmp(b));
                assert_eq!(new.parent.entries(), &parents);
                assert_eq!(new.operations().len(), old.body.operations().len());
            }
            assert_eq!(EntityId::from(record.events[0].new.id()), record.new, "a record's id is its creation event's");
        }
    }
}

#[test]
fn the_new_events_of_a_store_give_the_values_and_the_texts_that_the_old_ones_gave() {
    let survey = fixture::survey("migrated");
    let translation = Translation::of(&survey, &plan_for(&survey)).unwrap_or_else(|error| panic!("{error}"));
    let new_id = |id: &Id32| translation.record_ids.get(id).copied().unwrap_or(EntityId::from_bytes(id.0));
    let new_property = |property: &old::PropertyId| match property {
        old::PropertyId::EntityId(id) => new_id(id).to_string(),
        built_in => built_in.to_string(),
    };
    let mut texts = 0;
    for (record, old) in translation.records.iter().map(|record| (record, survey.record(&record.old).unwrap())) {
        let present = record.present();
        let given: BTreeMap<String, &Value> =
            present.values.iter().map(|(property, value)| (property.to_string(), value)).collect();
        assert_eq!(old.present.values().filter(|entry| entry.value.is_some()).count(), given.len());
        for (property, expected) in old.present.iter().map(|(property, entry)| (new_property(property), &entry.value)) {
            let value = &given.get(&property).copied().cloned();
            match (expected, value) {
                (Some(old::Value::EntityId(id)), Some(Value::Ref(to))) => assert_eq!(*to, new_id(id)),
                // Whether each id in it is another is for the tests of values.
                (Some(old::Value::Json(_)), Some(Value::Json(_))) => {}
                (expected, value) => {
                    assert_eq!(bincode::serialize(expected).unwrap(), bincode::serialize(value).unwrap())
                }
            }
        }

        let Some((_, buffer)) = old.state.buffers.iter().find(|(backend, _)| backend == "yrs") else { continue };
        // Ankurah's old and new ids of properties are read alike, being 32 bytes each.
        for (property, expected) in YrsBackend::from_state_buffer(buffer).unwrap().property_values() {
            let property = new_property(&old::PropertyId::parse(&property.to_string()).unwrap());
            let text = present.text(&property.parse().unwrap()).map(Value::String);
            assert_eq!(text, expected);
            texts += 1;
        }
    }
    assert!(texts > 50, "{texts} texts");
}

#[test]
fn what_a_translation_meets_and_carries_is_counted() {
    let survey = fixture::survey("migrated");
    let translation = Translation::of(&survey, &plan_for(&survey)).unwrap_or_else(|error| panic!("{error}"));
    // Each property as `component.name`, without its id.
    let name =
        |property: &old::PropertyId| survey.catalog.property_label(property).split(' ').next().unwrap().to_owned();
    let met = &translation.met;
    let holding_ids: BTreeSet<String> = met.ids_in_values.keys().map(name).collect();
    let properties =
        ["message.context", "notification.originator", "notification.target", "relation.via", "task.context"];
    assert_eq!(holding_ids, properties.map(str::to_owned).into());
    assert!(met.ids_in_values.values().all(|found| found.of_records > 0 && found.of_events == 0));
    let naming_nothing = met.ids_in_values.iter().filter(|(_, found)| found.of_nothing > 0);
    let naming_nothing: Vec<_> = naming_nothing.map(|(property, found)| (name(property), found.of_nothing)).collect();
    assert_eq!(naming_nothing, [("notification.originator".to_owned(), 1)]);
    let as_strings: Vec<_> = met.ids_as_strings.iter().map(|(property, count)| (name(property), *count)).collect();
    assert_eq!(as_strings, [("relation.note".to_owned(), 1)]);

    let [AbsentReference { record, property, to, .. }] = met.absent_references.as_slice() else {
        panic!("not one: {:?}", met.absent_references)
    };
    let told = format!("The relation `{record}` holds in `to_id` the id `{to}`, which a former id says");
    assert_eq!(name(property), "relation.to_id");
    assert!(fixture::readme_of("migrated").contains(&told), "the README does not say: {told}");
    assert_eq!((met.events_with_several_parents, met.settled_ties), (1, 1));
}

#[test]
fn a_store_is_translated_to_the_same_bytes_every_time() {
    let run = || {
        let survey = fixture::survey("migrated");
        Translation::of(&survey, &plan_for(&survey)).unwrap_or_else(|error| panic!("{error}")).records
    };
    let bytes = |record: &CarriedRecord| -> Vec<Vec<u8>> {
        record.events.iter().map(|event| bincode::serialize(&event.new).unwrap()).collect()
    };
    let (first, second) = (run(), run());
    assert!(first.iter().map(bytes).eq(second.iter().map(bytes)));
}

#[test]
fn a_store_that_is_not_translated_to_the_same_bytes_twice_is_refused() {
    let mut made = Made::with_a_root();
    let (kind, key) = made.component("kind", "key");
    let record = made.record(&[kind], &[(key, string("a"))]);
    let mut plan = root_aside(made.root);
    let runs = Cell::new(0);
    let another_each_time = move |_: &_| {
        runs.set(runs.get() + 1);
        Ok(Value::String(runs.get().to_string()))
    };
    plan.holds_ids.insert(id_of(key), HoldsIds::WorkedOut(Box::new(another_each_time)));
    let translated = Translation::of(&made.survey().unwrap(), &plan);
    assert!(matches!(translated, Err(TranslationError::NotTwiceAlike(id)) if id == record));
}
