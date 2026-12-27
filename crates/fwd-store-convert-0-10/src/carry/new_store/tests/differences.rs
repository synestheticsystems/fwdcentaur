//! What is told of a new store that does not hold what was written into it.

use ankurah::core::property::backend::LWWBackend;
use ankurah::{Node, PermissiveAgent};

use super::*;

/// Whoever counts what there is to be counts it otherwise than by the events that are written.
#[test]
fn a_store_that_holds_all_that_was_written_and_not_as_much_as_was_counted_is_refused() {
    let small = Small::new();
    let contents = small.contents();
    let more = Contents { records: contents.records + 1, events: contents.events + 2, ..contents };
    let written = write(&small.path(), &more, Stop::NEVER);
    let Err(NewStoreError::NotAsWritten(Differences(differences))) = &written else { panic!("{written:?}") };
    let [Difference::Count { what: "records", .. }, Difference::Count { what: "events", stored, expected }] =
        differences[..]
    else {
        panic!("{differences:?}")
    };
    assert_eq!(stored + 2, expected);
}

#[test]
fn a_store_that_lacks_a_record_is_told_of_with_the_record_and_the_count() {
    let small = Small::new();
    let lacking = small.new_id(small.records[1]);
    let differences = small.differences(|store| {
        store.execute(r#"DELETE FROM "_ankurah_entity" WHERE "id" = ?"#, [lacking.to_base64()]).unwrap();
    });
    let [Difference::NotRead { record, error: _ }, Difference::Count { what: "records", stored, expected }] =
        differences[..]
    else {
        panic!("{differences:?}")
    };
    assert_eq!((record, stored + 1), (lacking, expected));
}

#[test]
fn a_store_that_lacks_an_event_is_told_of_with_its_record_and_the_count() {
    let small = Small::new();
    let of = small.new_id(small.records[0]);
    let differences = small.differences(|store| {
        let creation_stays = r#"DELETE FROM "_ankurah_event" WHERE "entity_id" = ?1 AND "id" <> ?1"#;
        assert_eq!(store.execute(creation_stays, [of.to_base64()]).unwrap(), 1);
    });
    let [Difference::Events { record }, Difference::Count { what: "events", stored, expected }] = differences[..]
    else {
        panic!("{differences:?}")
    };
    assert_eq!((record, stored + 1), (of, expected));
}

#[test]
fn a_record_that_nobody_wrote_is_counted() {
    let small = Small::new();
    let difference = small.difference(|store| {
        let another = EntityId::from_bytes([7; 32]).to_base64();
        let copy = r#"INSERT INTO "_ankurah_entity" SELECT ?, "state_buffer", "head", "attestations" FROM "_ankurah_entity" LIMIT 1"#;
        store.execute(copy, [another]).unwrap();
    });
    assert!(matches!(difference, Difference::Count { what: "records", .. }), "{difference}");
}

/// Each is a state that the engine reads without an error, or refuses to decode only once it is used.
#[test]
fn a_state_that_is_not_what_its_events_give_is_told_of_by_what_is_wrong_with_it() {
    let small = Small::new();
    let (record, another) = (small.new_id(small.records[0]), small.new_id(small.records[1]));
    let taken_from_another = |column: &str| {
        let take = format!(
            r#"UPDATE "_ankurah_entity" SET "{column}" = (SELECT "{column}" FROM "_ankurah_entity" WHERE "id" = ?2) WHERE "id" = ?1"#
        );
        small.difference(|store| {
            store.execute(&take, params![record.to_base64(), another.to_base64()]).unwrap();
        })
    };
    assert!(matches!(taken_from_another("head"), Difference::Head { record: of } if of == record));
    std::fs::remove_file(small.path()).unwrap();
    let property = PropertyId::EntityId(small.new_id(small.property));
    let writer = taken_from_another("state_buffer");
    assert!(matches!(writer, Difference::Writer { record: of, property: under } if (of, under) == (record, property)));

    std::fs::remove_file(small.path()).unwrap();
    let in_none = small.difference(|store| {
        store.execute(r#"DELETE FROM "_ankurah_entity_model" WHERE "entity_id" = ?"#, [record.to_base64()]).unwrap();
    });
    assert!(matches!(in_none, Difference::Components { record: of } if of == record));

    for backend in [LWWBackend::property_backend_name(), "yrs", "a third"] {
        std::fs::remove_file(small.path()).unwrap();
        let buffers = StateBuffers([(backend.to_owned(), vec![0xff])].into());
        let undecoded = small.difference(|store| {
            let buffers = bincode::serialize(&buffers.0).unwrap();
            let give = r#"UPDATE "_ankurah_entity" SET "state_buffer" = ? WHERE "id" = ?"#;
            store.execute(give, params![buffers, record.to_base64()]).unwrap();
        });
        assert!(matches!(&undecoded, Difference::State { backend: of, .. } if of == backend), "{undecoded}");
    }
}

/// The engine names a table and its columns once and for good: here by the ids, since no definition was there
/// when the first record came.
#[test]
fn a_table_and_a_column_that_are_named_by_an_id_are_told_of() {
    let small = Small::new();
    let of_the_records = small.translation.records.iter().filter(|record| small.records.contains(&record.old));
    let creations: Vec<_> = of_the_records.map(|record| record.events[0].new.clone().into()).collect();
    let before_the_definitions = async {
        let node = Node::new_durable(std::sync::Arc::new(open(&small.path()).await?), PermissiveAgent::new());
        node.wait_ready().await?;
        node.import_events(&creations).await.unwrap();
        Ok(())
    };
    log::without_a_warning(before_the_definitions).unwrap();
    small.write_unread();
    let differences = small.not_as_written();
    let [Difference::ColumnNamedByAnId { table, column }, Difference::TableNamedByAnId(named)] = &differences[..]
    else {
        panic!("{differences:?}")
    };
    assert!(table == named && table.starts_with("m_") && column.starts_with("p_"), "{table}, {column}");
}
