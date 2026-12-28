//! The new store: in which order its rows stand, what its records hold, and which of the ids that the report gives
//! for what is not carried it defines.

use std::collections::HashSet;

use ankurah::core::property::backend::{LWWBackend, PropertyBackend};
use ankurah::{proto, ComponentId, EntityId};
use ankurah_commons::messaging::Message;
use ankurah_commons::records::Created;

use super::*;
use crate::carry::new_store::row_order::RowOrder;
use crate::carry::translation::Present;
use crate::files::sqlite::open_immutable;
use crate::fwd::commons::{component, written_by_fwd};
use crate::testing::converted::{column, components, Converted, FIXTURE};

/// The ids of the records in the table of each component, in the order of its rows.
fn rows(store: &Path) -> BTreeMap<ComponentId, Vec<EntityId>> {
    let store = open_immutable(store).unwrap();
    let tables = r#"SELECT "model_key", "materialization_table_name" FROM "_ankurah_sqlite_model_map""#;
    let rows = |(key, table): (Vec<u8>, String)| {
        let ids = column(&store, &format!(r#"SELECT "id" FROM "{table}" ORDER BY "rowid""#));
        (bincode::deserialize(&key).unwrap(), ids.iter().map(|id| EntityId::from_base64(id).unwrap()).collect())
    };
    let mut tables = store.prepare(tables).unwrap();
    let tables = tables.query_map([], |row| Ok((row.get(0)?, row.get(1)?))).unwrap();
    tables.map(|table| rows(table.unwrap())).collect()
}

/// The labels of the components whose former table has its carried records in another order than the table in
/// `store` that is in its place.
fn out_of_order(converted: &Converted, store: &Path) -> Vec<String> {
    let new = rows(store);
    let mut out_of_order = Vec::new();
    for table in &converted.old.tables {
        let ids = &converted.conversion.translation.record_ids;
        let former: Vec<EntityId> = table.rows.iter().filter_map(|record| ids.get(record).copied()).collect();
        if former.is_empty() {
            continue;
        }
        let among: HashSet<&EntityId> = former.iter().collect();
        let in_place = &new[&converted.component(&table.component)];
        let in_place: Vec<EntityId> = in_place.iter().filter(|record| among.contains(record)).copied().collect();
        if in_place != former {
            out_of_order.push(converted.old.catalog.model_label(&table.component));
        }
    }
    out_of_order
}

#[test]
fn the_rows_of_every_former_table_stand_in_their_order_and_do_not_where_no_record_is_written_again() {
    assert_eq!(out_of_order(&FIXTURE, &FIXTURE.store()), Vec::<String>::new());
    let scratch = TempDir::new().unwrap();
    let once = scratch.path().join("once.sqlite");
    FIXTURE.write(&once, &RowOrder::default());
    assert!(!out_of_order(&FIXTURE, &once).is_empty());
}

#[test]
fn what_is_added_stands_after_every_carried_row_of_its_tables_and_comments_in_the_order_of_their_holds() {
    let new = rows(&FIXTURE.store());
    let added = &FIXTURE.conversion.added;
    let ids = |events: &[proto::Event]| events.iter().map(|event| event.entity_id).collect::<Vec<_>>();
    let (comments, former_ids) = (ids(&added.in_order), ids(&added.in_any_order));
    let commons = [component::<Message>(), component::<Created>()].map(ComponentId::EntityId);
    for of_a_message in ["message", "placement", "migrated"].map(|label| FIXTURE.own(label)).into_iter().chain(commons)
    {
        let rows = &new[&of_a_message];
        assert!(rows.len() > comments.len());
        assert!(rows.ends_with(&comments), "{of_a_message}");
    }
    let rows = &new[&FIXTURE.own("formerid")];
    let last: HashSet<&EntityId> = rows[rows.len() - former_ids.len()..].iter().collect();
    assert_eq!((rows.len() - former_ids.len(), last), (8, former_ids.iter().collect()));
}

#[test]
fn a_store_whose_tables_contradict_each_other_is_converted_with_the_one_record_out_of_the_order_of_one() {
    let mut first = String::new();
    let old = fixture::altered(|db| [first, _] = fixture::first_two_rows_swapped(db, "quotation")).unwrap();
    let converted = Converted::of(old);
    let [contradicted] = &converted.conversion.row_order.contradicted[..] else { panic!("not one") };
    assert_eq!(contradicted.record.to_base64(), first);
    let out_of_order = out_of_order(&converted, &converted.store());
    assert!(matches!(&out_of_order[..], [table] if table.starts_with("text.quotation (")), "{out_of_order:?}");
}

/// The report gives the ids that the Commons has now, also of what the new store has no use for. No record of the
/// fixture is in a component of the Commons that fwd does not write.
#[test]
fn of_the_ids_given_for_what_is_not_carried_the_new_store_has_the_definitions_of_what_fwd_writes_alone() {
    let report = report_of_the_fixture();
    let there = components(&FIXTURE.store());
    let written: HashSet<EntityId> =
        written_by_fwd().iter().flat_map(|of| of.definitions()).map(|event| event.entity_id).collect();
    let mut counts: BTreeMap<(&str, bool), usize> = BTreeMap::new();
    for columns in super::rows(&report["not-carried.tsv"], "old record\treason\tnew id") {
        let [old, reason, given] = columns[..] else { panic!("{columns:?}") };
        if !given.is_empty() {
            let given = EntityId::from_base64(given).unwrap();
            assert_eq!(there.contains_key(&given), written.contains(&given), "{old}, now {given}");
            *counts.entry((reason, written.contains(&given))).or_default() += 1;
        }
    }
    let expected =
        [(("minted definition", true), 48), (("minted definition", false), 139), (("minted kind of edge", false), 20)];
    assert_eq!(counts, expected.into());
}

/// The engine works out each state anew, with its own rule of which write stands.
#[test]
fn every_record_holds_the_values_that_were_worked_out_for_it_before_it_was_written() {
    let store = open_immutable(&FIXTURE.store()).unwrap();
    let mut state = store.prepare(r#"SELECT "state_buffer" FROM "_ankurah_entity" WHERE "id" = ?"#).unwrap();
    let Conversion { translation, added, .. } = &FIXTURE.conversion;
    let carried = translation.records.iter().map(|record| (record.new, Present::of(added.events_of(record))));
    let made = added.records().map(|creation| (creation.entity_id, Present::of([creation])));
    for (record, present) in carried.chain(made) {
        let buffers: Vec<u8> = state.query_row([record.to_base64()], |row| row.get(0)).unwrap();
        let buffers = proto::StateBuffers(bincode::deserialize(&buffers).unwrap());
        let values = LWWBackend::from_state_buffer(&buffers["lww"]).unwrap().property_values().into_iter();
        let values: BTreeMap<_, _> = values.filter_map(|(property, value)| Some((property, value?))).collect();
        assert_eq!(values, present.values, "{record}");
    }
}
