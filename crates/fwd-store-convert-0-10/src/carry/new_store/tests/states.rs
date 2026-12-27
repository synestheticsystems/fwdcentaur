//! The states of records with collaborative texts, byte for byte.

use std::collections::BTreeMap;

use ankurah::core::property::backend::YrsBackend;
use yrs::updates::decoder::Decode;
use yrs::{Doc, ReadTxn, StateVector, Text, Transact, Update};

use super::*;
use crate::carry::c8df01cc::made::{add, batch, set};

/// The numbers of the writers of a record's texts, in the order in which they write. yrs keeps a document's writers
/// in a map by these numbers, and writes those of whom something is deleted in the order of that map. These all
/// fall on one place of it, so their order goes by which came first: one in a document that is given the events
/// one after the other, and another in one that is read from a state.
const WRITERS: [u64; 5] = [5, 21, 37, 53, 69];

/// The changes that each of [`WRITERS`] makes: the first writes both `texts`, and each later one replaces the
/// one or the other. So words of several of them are deleted.
fn changes(texts: [Old; 2]) -> Vec<Vec<u8>> {
    let mut changes: Vec<Vec<u8>> = Vec::new();
    for (nth, writer) in WRITERS.into_iter().enumerate() {
        let doc = Doc::with_client_id(writer);
        for change in &changes {
            doc.transact_mut().apply_update(Update::decode_v2(change).unwrap()).unwrap();
        }
        let before: StateVector = doc.transact().state_vector();
        let written = if nth == 0 { &texts[..] } else { &texts[nth % 2..][..1] };
        for property in written {
            let text = doc.get_or_insert_text(property.to_string());
            let len = text.len(&doc.transact());
            text.remove_range(&mut doc.transact_mut(), 0, len);
            text.insert(&mut doc.transact_mut(), 0, &format!("as {writer} has it"));
        }
        changes.push(doc.transact().encode_diff_v2(&before));
    }
    changes
}

/// Two records in one component, of which the first has two texts that all of [`WRITERS`] wrote, each in an event
/// of its own.
fn with_texts() -> Small {
    let mut made = Made::with_a_root();
    let (berth, name) = made.component("berth", "name");
    let texts = ["log", "notice"].map(|text| made.property(berth, text, "yrs", "string"));
    let named = |name_of_it: &str| [(name, Some(Value::String(name_of_it.into())))];
    let mut changes = changes(texts).into_iter().map(|change| batch("yrs", vec![change]));
    let north = made.record_of(vec![set(&named("north")), changes.next().unwrap(), add(berth)]);
    for change in changes {
        made.update_of(north, vec![change]);
    }
    let east = made.record(&[berth], &named("east"));
    Small::of(made, vec![north, east], name)
}

impl Small {
    /// What each record of the store holds in each backend.
    fn states(&self) -> BTreeMap<EntityId, StateBuffers> {
        let store = Connection::open(self.path()).unwrap();
        let mut states = store.prepare(r#"SELECT "id", "state_buffer" FROM "_ankurah_entity""#).unwrap();
        let states = states.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, Vec<u8>>(1)?))).unwrap();
        let decoded = |(id, buffers): (String, Vec<u8>)| {
            (EntityId::from_base64(id).unwrap(), StateBuffers(bincode::deserialize(&buffers).unwrap()))
        };
        states.map(|state| decoded(state.unwrap())).collect()
    }
}

/// The texts as the engine writes them once it has read them.
fn read_and_written_again(texts: &[u8]) -> Vec<u8> {
    YrsBackend::from_state_buffer(&texts.to_vec()).unwrap().to_state_buffer().unwrap()
}

/// Ankurah's own tool replays the events of every record and takes no state but the one that they give.
#[test]
fn a_record_whose_row_is_put_in_its_place_keeps_the_bytes_that_its_events_gave_it() {
    let mut small = with_texts();
    small.write().unwrap_or_else(|error| panic!("{error}"));
    let imported = small.states();
    let [north, east] = [0, 1].map(|nth| small.new_id(small.records[nth]));
    assert_eq!(small.rows(), [north, east]);
    let texts = &imported[&north]["yrs"];
    assert!(read_and_written_again(texts) != *texts, "these texts do not show it");

    std::fs::remove_file(small.path()).unwrap();
    let place = |new: EntityId| small.translation.records.iter().position(|record| record.new == new).unwrap();
    small.row_order = RowOrder { records: vec![place(east), place(north)], contradicted: vec![] };
    small.write().unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(small.rows(), [east, north]);
    for (record, buffers) in small.states() {
        for (backend, buffer) in buffers.iter() {
            assert!(*buffer == imported[&record][backend], "{record} has other bytes in {backend:?}");
        }
    }
}

/// The engine reads both without an error. The first says the same as the state that was written, and the second
/// lacks the texts whole.
#[test]
fn a_state_that_a_replay_does_not_give_to_the_byte_is_told_of_with_the_record_and_the_backend() {
    let read_and_written_again = |buffers: &mut StateBuffers| {
        let texts = read_and_written_again(&buffers["yrs"]);
        buffers.0.insert("yrs".into(), texts);
    };
    let without_texts = |buffers: &mut StateBuffers| drop(buffers.0.remove("yrs"));
    for change in [&read_and_written_again as &dyn Fn(&mut StateBuffers), &without_texts] {
        let small = with_texts();
        let north = small.new_id(small.records[0]);
        let difference = small.difference(|store| {
            let mut buffers = small.states().remove(&north).unwrap();
            change(&mut buffers);
            let give = r#"UPDATE "_ankurah_entity" SET "state_buffer" = ? WHERE "id" = ?"#;
            store.execute(give, params![bincode::serialize(&buffers.0).unwrap(), north.to_base64()]).unwrap();
        });
        assert!(
            matches!(&difference, Difference::NotAsReplayed { record, backend } if (*record, &**backend) == (north, "yrs")),
            "{difference}"
        );
    }
}
