//! The states of records with collaborative texts, byte for byte.

use std::collections::{BTreeMap, BTreeSet};

use ankurah::core::property::backend::YrsBackend;
use ankurah::proto::EventId;
use yrs::updates::decoder::Decode;
use yrs::{Doc, ReadTxn, StateVector, Text, Transact, Update};

use super::*;
use crate::carry::c8df01cc::made::{add, batch, set};

/// The numbers of the writers of a record's texts, in the order in which they write. yrs keeps a document's writers
/// in a map by these numbers, and writes those of whom something is deleted in the order of that map. These all
/// fall on one place of it, so their order goes by which came first: one in a document that is given the events
/// one after the other, and another in one that is read from a state.
const WRITERS: [u64; 5] = [5, 21, 37, 53, 69];

/// The change by which `writer`, who knows of the changes `known` and of no other, replaces what each of `texts`
/// holds.
fn replacing(texts: &[Old], writer: u64, known: &[Vec<u8>]) -> Vec<u8> {
    let doc = Doc::with_client_id(writer);
    for change in known {
        doc.transact_mut().apply_update(Update::decode_v2(change).unwrap()).unwrap();
    }
    let before: StateVector = doc.transact().state_vector();
    for property in texts {
        let text = doc.get_or_insert_text(property.to_string());
        let len = text.len(&doc.transact());
        text.remove_range(&mut doc.transact_mut(), 0, len);
        text.insert(&mut doc.transact_mut(), 0, &format!("as {writer} has it"));
    }
    let change = doc.transact().encode_diff_v2(&before);
    change
}

/// The changes that each of [`WRITERS`] makes: the first writes both `texts`, and each later one replaces the
/// one or the other. So words of several of them are deleted.
fn changes(texts: [Old; 2]) -> Vec<Vec<u8>> {
    let mut changes: Vec<Vec<u8>> = Vec::new();
    for (nth, writer) in WRITERS.into_iter().enumerate() {
        let written = if nth == 0 { &texts[..] } else { &texts[nth % 2..][..1] };
        changes.push(replacing(written, writer, &changes));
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

/// Two records in one component, of which the first has a text that two writers replaced without knowing of each
/// other, before a third replaced what came of that. `time` is what the events bear, and with it their ids are
/// others.
fn with_a_fork(time: u64) -> Small {
    let mut made = Made::with_a_root();
    made.time = Some(time);
    let (berth, name) = made.component("berth", "name");
    let log = made.property(berth, "log", "yrs", "string");
    let named = |name_of_it: &str| [(name, Some(Value::String(name_of_it.into())))];
    let mut changes = vec![replacing(&[log], WRITERS[0], &[])];
    let of_two = [1, 2].map(|nth| replacing(&[log], WRITERS[nth], &changes));
    changes.extend(of_two);
    changes.push(replacing(&[log], WRITERS[3], &changes));
    let [first, one, other, joining] = [0, 1, 2, 3].map(|nth| batch("yrs", vec![changes[nth].clone()]));

    let north = made.record_of(vec![set(&named("north")), first, add(berth)]);
    let creation = made.head(&north);
    made.follow(creation.clone(), north, vec![one]);
    made.follow(creation, north, vec![other]);
    made.update_of(north, vec![joining]);
    let east = made.record(&[berth], &named("east"));
    Small::of(made, vec![north, east], name)
}

/// The two events that follow the creation of the first record of [`with_a_fork`], in the order of the import.
fn fork(small: &Small) -> [EventId; 2] {
    let record = small.translation.records.iter().find(|record| record.old == small.records[0]).unwrap();
    [1, 2].map(|nth| record.events[nth].new.id())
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

/// The events are imported in the order that the former store has them in, and Ankurah's own tool replays them in
/// one that goes by their ids. Each of these stores has its ids, and what the one order gives in other bytes than
/// the other is the state that the tool looks for.
#[test]
fn a_text_that_two_writers_changed_without_knowing_of_each_other_is_as_a_replay_gives_it() {
    let (mut in_both_orders, mut in_other_bytes) = (BTreeSet::new(), 0);
    for time in 1..17 {
        let mut small = with_a_fork(time);
        let [north, east] = [0, 1].map(|nth| small.new_id(small.records[nth]));
        let is_in_replay_order = fork(&small).is_sorted();
        in_both_orders.insert(is_in_replay_order);

        small.write_unread();
        let imported = small.states();
        std::fs::remove_file(small.path()).unwrap();
        small.row_order = small.as_translated();
        small.write().unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(small.rows(), [north, east]);
        let is_as_imported = small.states() == imported;
        assert!(is_as_imported || !is_in_replay_order);
        in_other_bytes += usize::from(!is_as_imported);
    }
    assert_eq!(in_both_orders.len(), 2, "the ids fall in one order alone");
    assert!(in_other_bytes > 0, "these texts do not show it");
}

#[test]
fn a_replay_for_the_state_of_a_fork_is_taken_no_further_once_the_run_is_to_end() {
    let mut stores = (1..17).map(with_a_fork);
    let mut small = stores.find(|small| !fork(small).is_sorted()).expect("one of many");
    small.row_order = small.as_translated();
    let records = &small.translation.records;
    let definitions = records.iter().filter(|record| is_definition(&record.events[0].new)).count();
    // The definitions are replayed before the one record, and that is before any row is written anew.
    assert_eq!(small.stopped_at_every_look(), 3 * records.len() + definitions + 1);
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
