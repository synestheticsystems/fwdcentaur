//! What the old store must not hold of a record that is not carried, whatever became of it in the new one.

use serde_json::json;

use super::event_after;
use crate::findings::Check;
use crate::store::{Entries, Id, Property, Value};
use crate::test_stores::carried::{entries, own_property, record, OLD, TABLE};
use crate::test_stores::pair_of_folders::{became, PairOfFolders};

#[test]
fn a_second_event_on_a_definition_that_is_not_carried_is_a_fault() {
    let minted = TABLE.component("text.quotation").unwrap().old_id;
    let moved = own_property(&OLD, "task", "title");
    for definition in [minted, moved] {
        let pair = PairOfFolders::copied();
        pair.change_old(|old| {
            let second = event_after(old, definition, Entries::new());
            old.events.push(second);
        });
        assert_eq!(pair.faults(), [Check::RecordNotCarriedHoldsMore].into());
    }
}

/// Has both stores say `value` under fwd's property in the event, where it names a record that is not carried.
fn assert_names_a_record_not_carried(label: &str, name: &str, event: Id, value: &Value) {
    let property = own_property(&OLD, label, name);
    let pair = PairOfFolders::copied();
    pair.change_old(|old| {
        entries(old.event(event)).insert(Property::Defined(property), Some(value.clone())).unwrap();
    });
    pair.change_new(|new| {
        entries(new.event(became(event))).insert(Property::Defined(became(property)), Some(value.clone())).unwrap();
    });
    assert_eq!(pair.faults(), [Check::NamesARecordNotCarried].into(), "{label}.{name}");
}

#[test]
fn the_id_of_a_record_that_is_not_carried_is_a_fault_though_the_new_store_has_it_as_it_was() {
    let not_carried = TABLE.component("text.quotation").unwrap().old_id;
    let from = own_property(&OLD, "relation", "from_id");
    let sets_it = OLD.events.iter().find(|event| event.entries().any(|(key, _)| *key == Property::Defined(from)));
    assert_names_a_record_not_carried("relation", "from_id", sets_it.unwrap().id, &Value::Reference(not_carried));
    let deep = Value::Json(json!({ "deep": [not_carried.to_string()] }));
    assert_names_a_record_not_carried("task", "context", record("Sweep the pier"), &deep);
}
