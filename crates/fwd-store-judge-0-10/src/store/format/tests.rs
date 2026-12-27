use std::path::Path;

use ankurah::proto::{AuthorId, EventBody};

use super::{encode, read, DecodeError, Format, NewFormat, OldFormat};
use crate::findings::{Check, Findings, Side};
use crate::soundness;
use crate::store::{EventRow, StoreFile};
use crate::test_stores::small_store::{faults_after, Things};

/// Both folders of the fixture, with how many records and events its README says each holds.
const FIXTURE: [(&str, usize, usize); 2] = [("migrated", 729, 928), ("unmigrated", 713, 884)];

#[test]
fn the_fixture_s_stores_are_read_whole_and_hold_together() {
    for (folder, records, events) in FIXTURE {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/store-c8df01cc").join(folder);
        let file = StoreFile::open(&path.join("store.sqlite")).unwrap();
        let mut findings = Findings::default();
        let store = read::<OldFormat>(&file, Side::Old, &mut findings).unwrap();
        soundness::check(&store, Side::Old, &mut findings);
        soundness::check_tables(&store, &file, Side::Old, &mut findings).unwrap();
        assert_eq!(findings.into_parts().0, [], "{folder}");
        assert_eq!((store.records.len(), store.events.len()), (records, events), "{folder}");
    }
}

/// The row of an event of the new format.
fn row() -> EventRow {
    let event = Things::new().events.pop().unwrap();
    EventRow {
        id: event.id().to_base64(),
        record: event.entity_id.to_base64(),
        body: bincode::serialize(&event.body).unwrap(),
        parents: serde_json::to_string(&event.parent).unwrap(),
        attestations: encode(&Vec::<Vec<u8>>::new()).unwrap(),
    }
}

#[test]
fn an_event_with_bytes_to_spare_is_not_as_it_was_written() {
    assert!(NewFormat::event(&row()).is_ok());
    let mut longer = row();
    longer.body.push(0);
    assert!(matches!(NewFormat::event(&longer), Err(DecodeError::NotAsWritten)));
    let mut spaced = row();
    spaced.parents.push(' ');
    assert!(matches!(NewFormat::event(&spaced), Err(DecodeError::NotAsWritten)));
    let mut cut = row();
    cut.body.pop();
    assert!(matches!(NewFormat::event(&cut), Err(DecodeError::Shape)));
}

#[test]
fn an_attestation_is_seen_in_either_format() {
    let mut attested = row();
    attested.attestations = encode(&vec![vec![1u8, 2]]).unwrap();
    assert!(NewFormat::event(&attested).unwrap().attested);
    assert!(!NewFormat::event(&row()).unwrap().attested);
}

#[test]
fn an_author_that_an_event_of_the_new_format_names_is_seen() {
    assert!(!NewFormat::event(&row()).unwrap().names_author);
    let mut event = Things::new().events.pop().unwrap();
    let EventBody::Update { author, .. } = &mut event.body else { panic!("{event:?}") };
    *author = AuthorId::Id(event.entity_id);
    let named = EventRow { body: bincode::serialize(&event.body).unwrap(), ..row() };
    assert!(NewFormat::event(&named).unwrap().names_author);
}

#[test]
fn a_state_of_values_in_another_version_is_refused_in_either_format() {
    let empty = [&[0xA2][..], &0u64.to_le_bytes()].concat();
    assert!(OldFormat::values(&empty).unwrap().is_empty());
    assert!(NewFormat::values(&empty).unwrap().is_empty());
    let earlier = [&[0xA1][..], &0u64.to_le_bytes()].concat();
    assert!(matches!(OldFormat::values(&earlier), Err(DecodeError::Version)));
    assert!(NewFormat::values(&earlier).is_err());
    assert!(matches!(OldFormat::values(&[]), Err(DecodeError::Version)));
}

#[test]
fn whatever_is_stored_and_does_not_decode_is_a_fault() {
    let things = Things::new();
    let longer = |table: &str, column: &str, of: &str| {
        format!(r#"UPDATE "{table}" SET "{column}" = CAST("{column}" || x'00' AS BLOB) WHERE {of}"#)
    };
    let second = format!(r#""id" = '{}'"#, things.second);
    for sql in [
        longer("_ankurah_event", "body", &second),
        longer("_ankurah_event", "attestations", &second),
        longer("_ankurah_entity", "state_buffer", &second),
        longer("_ankurah_entity", "attestations", &second),
        longer("_ankurah_entity_model", "model_key", &format!(r#""entity_id" = '{}'"#, things.second)),
        longer("_ankurah_sqlite_model_map", "model_key", r#""materialization_table_name" = 'thing'"#),
        longer("_ankurah_sqlite_column_map", "model_key", r#""column_name" = 'count'"#),
        r#"UPDATE "_ankurah_sqlite_column_map" SET "property_key" = '"count"' WHERE "column_name" = 'count'"#
            .to_owned(),
        format!(r#"UPDATE "thing" SET "id" = 'the second' WHERE {second}"#),
    ] {
        let found = faults_after(&things, &sql);
        assert!(found.contains(&Check::Undecodable), "{sql}: {found:?}");
    }
}
