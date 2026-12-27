//! Ids inside values.

use old::ModelId;
use serde_json::json;

use super::*;
use crate::carry::translation::plan::{HoldsIds, ValuesAfter};

/// A store with a component that has a property of each kind that can hold an id.
struct Store {
    made: Made,
    kind: ModelId,
    word: old::PropertyId,
    to: old::PropertyId,
    json: old::PropertyId,
    /// A record that others can name.
    named: Id32,
}

fn a_store() -> Store {
    let mut made = Made::with_a_root();
    let (kind, word) = made.component("kind", "word");
    let to = made.property(kind, "to", "lww", "entityid");
    let json = made.property(kind, "json", "lww", "json");
    let named = made.record(&[kind], &[]);
    Store { made, kind, word, to, json, named }
}

fn old_json(value: &serde_json::Value) -> Option<old::Value> {
    Some(old::Value::Json(serde_json::to_vec(value).unwrap()))
}

/// The spelling of an id that names nothing in any store of these tests.
fn made_of_nothing() -> String {
    "A".repeat(43)
}

fn plan_with(made: &Made, property: old::PropertyId, rule: HoldsIds) -> Plan {
    Plan { holds_ids: [(id_of(property), rule)].into(), ..root_aside(made.root) }
}

/// The value that the creation event of `record` writes under the property that stands for `property`.
fn new_value(translation: &Translation, record: Id32, property: old::PropertyId) -> Option<Value> {
    let change = translation.event(&record).operations().backend_operations("lww").next().unwrap();
    let old::LwwDiff { data, .. } = bincode::deserialize(&change.diff).unwrap();
    let mut entries: BTreeMap<PropertyId, Option<Value>> = bincode::deserialize(&data).unwrap();
    entries.remove(&translation.property(property)).expect("an entry for the property")
}

#[test]
fn a_value_of_each_kind_that_names_nothing_is_the_same_value() {
    let mut made = Made::with_a_root();
    let (kind, _) = made.component("kind", "word");
    let values = [
        ("i16", old::Value::I16(-3), Value::I16(-3)),
        ("i32", old::Value::I32(70_000), Value::I32(70_000)),
        ("i64", old::Value::I64(1 << 40), Value::I64(1 << 40)),
        ("f64", old::Value::F64(0.1), Value::F64(0.1)),
        ("bool", old::Value::Bool(true), Value::Bool(true)),
        ("string", old::Value::String(" a\n".into()), Value::String(" a\n".into())),
        ("object", old::Value::Object(vec![1]), Value::Object(vec![1])),
        ("binary", old::Value::Binary(vec![0, 255]), Value::Binary(vec![0, 255])),
    ];
    let of_kind: Vec<_> = values.iter().map(|(name, ..)| made.property(kind, name, "lww", name)).collect();
    let old_values: Vec<_> = of_kind.iter().zip(&values).map(|(key, (_, old, _))| (*key, Some(old.clone()))).collect();
    let record = made.record(&[kind], &old_values);
    let translation = carried(&made, &root_aside(made.root));
    for (property, (.., new)) in of_kind.into_iter().zip(values) {
        assert_eq!(new_value(&translation, record, property), Some(new));
    }
}

#[test]
fn a_reference_names_its_target_by_the_new_id() {
    let Store { mut made, kind, to, named, .. } = a_store();
    let record = made.record(&[kind], &[(to, Some(old::Value::EntityId(named)))]);
    let translation = carried(&made, &root_aside(made.root));
    assert_eq!(new_value(&translation, record, to), Some(Value::Ref(translation.record_ids[&named])));
}

#[test]
fn a_reference_to_no_record_is_carried_as_it_is_where_the_plan_names_it() {
    let Store { mut made, kind, to, .. } = a_store();
    let absent = Id32([5; 32]);
    let record = made.record(&[kind], &[(to, Some(old::Value::EntityId(absent)))]);
    assert_refused!(refusal(&made, &root_aside(made.root)), record,
        CannotCarry::NotInStore { role: Role::Reference, id } if *id == absent);
    let plan = Plan { absent: [absent].into(), ..root_aside(made.root) };
    let translation = carried(&made, &plan);
    assert_eq!(new_value(&translation, record, to), Some(Value::Ref(EntityId::from_bytes([5; 32]))));
    let met = AbsentReference { record, event: record, property: to, to: absent };
    assert_eq!(translation.met.absent_references, [met]);
}

#[test]
fn a_record_of_the_store_is_never_taken_for_an_absent_one() {
    let Store { mut made, kind, to, named, .. } = a_store();
    let record = made.record(&[kind], &[(to, Some(old::Value::EntityId(named)))]);
    let plan = Plan { absent: [named].into(), ..root_aside(made.root) };
    let translation = carried(&made, &plan);
    assert_eq!(new_value(&translation, record, to), Some(Value::Ref(translation.record_ids[&named])));
}

#[test]
fn what_names_a_record_that_is_not_carried_is_refused() {
    let Store { mut made, kind, word, to, json, named } = a_store();
    let by_reference = made.record(&[kind], &[(to, Some(old::Value::EntityId(named)))]);
    let in_json = made.record(&[kind], &[(json, old_json(&json!([named.to_string()])))]);
    let as_a_string = made.record(&[kind], &[(word, string(&named.to_string()))]);
    made.record(&[kind], &[(word, string(&format!("see {named}")))]);
    let mut plan = root_aside(made.root);
    plan.not_carried.insert(named, "record left out");
    let mut refused = refusals(&made.survey().unwrap(), &plan);
    assert_refused!(refused.remove(0), by_reference,
        CannotCarry::NotCarried { role: Role::Reference, id, why: "record left out" } if *id == named);
    for in_a_value in [in_json, as_a_string] {
        assert_refused!(refused.remove(0), in_a_value,
            CannotCarry::NotCarried { role: Role::InValue, id, .. } if *id == named);
    }
    assert!(refused.is_empty());
}

#[test]
fn every_string_of_a_json_value_that_is_a_records_id_becomes_the_new_one() {
    let Store { mut made, kind, json, named, .. } = a_store();
    let event = made.update(named, &[], &[(json, old_json(&json!(null)))]);
    let nothing = made_of_nothing();
    let odd = format!("{}B", "A".repeat(42));
    let within = format!("see {named}");
    let value = |id: String| {
        let nested = json!({"ids": [id, within, 4, null, true], "z": {"a": id}});
        json!([nested, event.to_string(), nothing, odd])
    };
    let record = made.record(&[kind], &[(json, old_json(&value(named.to_string())))]);
    let whole = made.record(&[kind], &[(json, old_json(&json!(named.to_string())))]);
    let translation = carried(&made, &root_aside(made.root));
    let new = translation.record_ids[&named].to_string();
    assert_eq!(new_value(&translation, record, json), Some(Value::Json(value(new.clone()))));
    assert_eq!(new_value(&translation, whole, json), Some(Value::Json(json!(new))));
    // The odd one has the length and the letters of an id, and is the spelling of none.
    let met = IdsInValues { of_records: 3, of_events: 1, of_nothing: 2 };
    assert_eq!(translation.met.ids_in_values, [(json, met)].into());
}

#[test]
fn a_records_id_for_the_key_of_an_object_is_refused() {
    let Store { mut made, kind, json, named, .. } = a_store();
    let record = made.record(&[kind], &[(json, old_json(&json!({"a": {named.to_string(): 1}})))]);
    assert_refused!(refusal(&made, &root_aside(made.root)), record,
        CannotCarry::IdIsKey { property, id } if (*property, *id) == (json, named));
}

#[test]
fn json_that_would_be_written_otherwise_or_does_not_parse_is_refused() {
    let Store { mut made, kind, json, .. } = a_store();
    let mut record = |bytes: &[u8]| made.record(&[kind], &[(json, Some(old::Value::Json(bytes.to_vec())))]);
    let otherwise = [record(b"{\"a\": 1}"), record(br#"{"b":1,"a":2}"#)];
    let broken = record(b"{");
    let mut refused = refusals(&made.survey().unwrap(), &root_aside(made.root));
    for written in otherwise {
        assert_refused!(refused.remove(0), written, CannotCarry::JsonNotAsWritten { property } if *property == json);
    }
    assert_refused!(refused.remove(0), broken, CannotCarry::Json { property, .. } if *property == json);
    assert!(refused.is_empty());
}

#[test]
fn a_string_that_is_json_as_text_has_the_new_id_of_a_record_and_else_the_same_bytes() {
    let Store { mut made, kind, word, named, .. } = a_store();
    let naming = |id: &dyn std::fmt::Display| format!(r#"{{"a":["{id}"],"b":1}}"#);
    let mut record = |text: &str| made.record(&[kind], &[(word, string(text))]);
    let names = record(&naming(&named));
    let itself = record(&named.to_string());
    // None of these names a record, since an id in running text names none, and the last is no JSON.
    let others = [
        "{ \"b\": 1, \"a\": [ ] }".to_owned(),
        r#"{"x":1,"x":123456789012345678901234567890}"#.to_owned(),
        format!(r#"{{"b":1,"a":"see \"{named}\""}}"#),
        "{ not json".to_owned(),
    ];
    let carried_as_they_are = others.each_ref().map(|text| record(text));
    let translation = carried(&made, &plan_with(&made, word, HoldsIds::JsonAsText));
    let new = |record| new_value(&translation, record, word);
    assert_eq!(new(names), new_string(&naming(&translation.record_ids[&named])));
    assert_eq!(new(itself), new_string(&named.to_string()), "an id is no JSON");
    for (record, text) in carried_as_they_are.into_iter().zip(&others) {
        assert_eq!(new(record), new_string(text));
    }
    let met = &translation.met;
    assert_eq!(met.ids_in_values, [(word, IdsInValues { of_records: 1, ..Default::default() })].into());
    assert_eq!((&met.no_json, &met.ids_as_strings), (&[(word, 2)].into(), &[(word, 1)].into()));
}

#[test]
fn json_as_text_that_names_a_record_and_would_be_written_otherwise_or_does_not_parse_is_refused() {
    let Store { mut made, kind, word, named, .. } = a_store();
    let id = named.to_string();
    let (first, rest) = id.split_at(1);
    let texts = [
        format!(r#"{{"ref": "{named}"}}"#),
        format!(r#"{{"ref":"\u{:04x}{rest}"}}"#, first.as_bytes()[0]),
        format!(r#"{{"ref":"{named}","a":1}}"#),
        format!(r#"{{"n":123456789012345678901234567890,"ref":"{named}"}}"#),
        format!(r#"{{"ref":"{named}","x":1,"x":2}}"#),
        // Of a member that is given twice the first is lost, and here it is the one that names the record.
        format!(r#"{{"ref":"{named}","ref":2}}"#),
        // Both are JSON, and serde_json reads neither: it follows no more than 127 arrays, and has no number so large.
        format!(r#"{}"{named}"{}"#, "[".repeat(150), "]".repeat(150)),
        format!(r#"{{"ref":"{named}","n":1e999}}"#),
    ];
    let records = texts.each_ref().map(|text| made.record(&[kind], &[(word, string(text))]));
    let plan = plan_with(&made, word, HoldsIds::JsonAsText);
    let refused = refusals(&made.survey().unwrap(), &plan);
    assert_eq!(refused.len(), records.len(), "{refused:?}");
    for (refused, record) in refused.into_iter().zip(records) {
        assert_refused!(refused, record, CannotCarry::JsonNotAsWritten { property } if *property == word);
    }
}

/// No event waits for such a string, so the record that it names can be one whose event is translated later.
#[test]
fn a_string_that_is_a_records_id_and_that_nothing_says_holds_one_is_carried_and_counted() {
    let Store { mut made, kind, word, named, .. } = a_store();
    let record = made.record(&[kind], &[(word, string(&named.to_string()))]);
    for survey in [made.survey().unwrap(), turned(&made)] {
        let translation = Translation::of(&survey, &root_aside(made.root)).unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(new_value(&translation, record, word), new_string(&named.to_string()));
        assert_eq!(translation.met.ids_as_strings, [(word, 1)].into());
    }
}

/// Says that `word` is the string `to` refers to by its old id, and works it out from the new one.
fn is_the_target(word: old::PropertyId, to: old::PropertyId) -> HoldsIds {
    HoldsIds::WorkedOut(Box::new(move |ValuesAfter { old, new }| {
        let (Some(old::Value::EntityId(from)), Some(Value::Ref(now))) = (old.get(&to), new.get(&to)) else {
            return Err("it refers to nothing".into());
        };
        assert!(!new.contains_key(&word), "what is to be worked out is not there yet");
        match old.get(&word) {
            Some(old::Value::String(stored)) if *stored == format!("key of {from}") => {
                Ok(Value::String(format!("key of {now}")))
            }
            _ => Err("it is of another record".into()),
        }
    }))
}

#[test]
fn a_value_that_is_worked_out_of_others_is_worked_out_of_their_new_ones() {
    let Store { mut made, kind, word, to, named, .. } = a_store();
    let other = made.record(&[kind], &[]);
    let refers = |id| (to, Some(old::Value::EntityId(id)));
    let key = |id: Id32| (word, string(&format!("key of {id}")));
    let record = made.record(&[kind], &[refers(named), key(named)]);
    let creation = made.head(&record);
    let moved = made.update(record, &[], &[refers(other)]);
    let later = made.update(record, &[], &[key(other)]);
    let plan = plan_with(&made, word, is_the_target(word, to));
    let translation = carried(&made, &plan);
    let new_key = |id| new_string(&format!("key of {}", translation.record_ids[&id]));
    assert_eq!(new_value(&translation, record, word), new_key(named));
    let expected = sets([(translation.property(word), new_key(other))]);
    assert_eq!(translation.event(&later).operations().0, [expected], "from what an earlier event set");

    // An event that did not know of the other target is worked out of the one it knew.
    let unaware = made.update_after(creation, record, &[], &[key(named)]);
    assert!(made.survey().unwrap().record(&record).unwrap().generations[&unaware] < 3, "{moved} is beside it");
    let translation = carried(&made, &plan);
    let new_key = new_string(&format!("key of {}", translation.record_ids[&named]));
    let expected = sets([(translation.property(word), new_key)]);
    assert_eq!(translation.event(&unaware).operations().0, [expected]);
}

#[test]
fn what_a_value_is_worked_out_of_is_met_where_an_event_writes_it_and_not_again() {
    let Store { mut made, kind, word, to, json, .. } = a_store();
    let absent = Id32([5; 32]);
    let key = string(&format!("key of {absent}"));
    let refers = (to, Some(old::Value::EntityId(absent)));
    made.record(&[kind], &[refers, (json, old_json(&json!(made_of_nothing()))), (word, key)]);
    let plan = Plan { absent: [absent].into(), ..plan_with(&made, word, is_the_target(word, to)) };
    let met = carried(&made, &plan).met;
    assert_eq!(met.absent_references.len(), 1);
    assert_eq!(met.ids_in_values, [(json, IdsInValues { of_nothing: 1, ..Default::default() })].into());
}

#[test]
fn a_value_that_is_not_what_its_rule_gives_is_refused() {
    let Store { mut made, kind, word, to, named, .. } = a_store();
    let target = (to, Some(old::Value::EntityId(named)));
    let record = made.record(&[kind], &[target, (word, string("key of another"))]);
    let plan = plan_with(&made, word, is_the_target(word, to));
    let refused = refusal(&made, &plan);
    assert!(refused.to_string().ends_with("it is of another record"), "{refused}");
    assert_refused!(refused, record, CannotCarry::NotWorkedOut { property, .. } if *property == word);
}

#[test]
fn a_value_that_a_rule_gives_of_another_kind_is_refused() {
    let Store { mut made, kind, word, .. } = a_store();
    let record = made.record(&[kind], &[(word, string("a"))]);
    let plan = plan_with(&made, word, HoldsIds::WorkedOut(Box::new(|_| Ok(Value::I64(1)))));
    assert_refused!(refusal(&made, &plan), record, CannotCarry::KindNotDeclared { property, .. } if *property == word);
}

#[test]
fn a_creation_event_is_translated_after_the_records_that_its_values_name() {
    let Store { mut made, kind, word, json, named, .. } = a_store();
    let by_json = made.record(&[kind], &[(json, old_json(&json!({"a": named.to_string()})))]);
    let by_text = made.record(&[kind], &[(word, string(&format!("[\"{by_json}\"]")))]);
    let plan = plan_with(&made, word, HoldsIds::JsonAsText);
    let turned = Translation::of(&turned(&made), &plan).unwrap_or_else(|error| panic!("{error}"));
    let expected = json!([turned.record_ids[&by_json].to_string()]).to_string();
    assert_eq!(new_value(&turned, by_text, word), new_string(&expected));
    assert_eq!(turned.record_ids, carried(&made, &plan).record_ids);
}
