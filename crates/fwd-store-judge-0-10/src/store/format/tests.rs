use std::collections::BTreeSet;
use std::path::Path;

use ankurah::proto::{AuthorId, EventBody};

use super::{encode, read, DecodeError, Format, NewFormat, OldFormat};
use crate::findings::{Check, Findings, Side};
use crate::soundness;
use crate::store::{EventRow, StoreFile};
use crate::test_stores::carried::record;
use crate::test_stores::pair_of_folders::{run_sql, PairOfFolders};
use crate::test_stores::small_store::{faults_after, findings_after, without_its_key, Things};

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

#[test]
fn each_row_that_does_not_decode_is_a_finding_of_its_own_by_its_table() {
    let id = "an id in it is none";
    let longer = "its bytes are not those that writing it again gives";
    let [tables, columns] = ["_ankurah_sqlite_model_map", "_ankurah_sqlite_column_map"];
    let rows_of =
        |table: &str, rows: usize| (1..=rows).map(|row| format!("row {row} of the table {table}: {id}")).collect();
    let spoilt = |table: &str, column: &str| format!(r#"UPDATE "{table}" SET "{column}" = '-' || "{column}";"#);
    let lengthened = |table: &str, rows: &str| {
        format!(r#"UPDATE "{table}" SET "model_key" = CAST("model_key" || x'00' AS BLOB) WHERE "rowid" IN {rows}"#)
    };
    for (sql, expected) in [
        (
            spoilt("_ankurah_model", "id") + &spoilt("thing", "id"),
            [
                format!("row 1 of the table _ankurah_model: {id}"),
                format!("row 1 of the table thing: {id}"),
                format!("row 2 of the table thing: {id}"),
            ]
            .into(),
        ),
        (spoilt("_ankurah_event", "id"), rows_of("_ankurah_event", 10)),
        (spoilt("_ankurah_entity", "id"), rows_of("_ankurah_entity", 9)),
        (spoilt("_ankurah_entity_model", "entity_id"), rows_of("_ankurah_entity_model", 9)),
        (
            lengthened("_ankurah_entity_model", "(1, 3)"),
            [1, 3].map(|row| format!("row {row} of the table _ankurah_entity_model: {longer}")).into(),
        ),
        (
            lengthened(tables, "(1, 3)"),
            [
                format!("row 1 of the table {tables}, the key of the table _ankurah_model: {longer}"),
                format!("row 3 of the table {tables}, the key of the table thing: {longer}"),
            ]
            .into(),
        ),
        (
            lengthened(columns, "(1, 3)"),
            [
                format!("row 1 of the table {columns}, a key of the column id: {longer}"),
                format!("row 3 of the table {columns}, a key of the column id: {longer}"),
            ]
            .into(),
        ),
        (
            format!(r#"UPDATE "{columns}" SET "property_key" = ' ' || "property_key" WHERE "rowid" IN (1, 3)"#),
            [1, 3].map(|row| format!("row {row} of the table {columns}, a key of the column id: {longer}")).into(),
        ),
    ] {
        let found = findings_after(&Things::new(), &sql).into_iter();
        let undecodable = found.filter(|finding| finding.check == Check::Undecodable);
        let named: BTreeSet<_> = undecodable.map(|finding| finding.name.unwrap()).collect();
        assert_eq!(named, expected, "{sql}");
    }
}

/// The old store has two components with the label `records.attribution`.
#[test]
fn each_table_and_each_membership_that_is_listed_twice_is_a_finding_of_its_own_by_its_component() {
    let tables = r#""materialization_table_name" IN ('task', 'attribution', 'attribution_h6og')"#;
    let twice = |table: &str, rows: &str| {
        let pair = PairOfFolders::copied();
        run_sql(&pair.old_store(), &format!("{} {}", without_its_key(table), rows.repeat(2)));
        let mut findings = Findings::default();
        read::<OldFormat>(&StoreFile::open(&pair.old_store()).unwrap(), Side::Old, &mut findings).unwrap();
        let found = findings.into_parts().0;
        assert!(found.iter().all(|finding| finding.check == Check::RecordedTwice), "{found:?}");
        found.into_iter().map(|finding| (finding.old, finding.name.unwrap())).collect::<Vec<_>>()
    };
    let components = [
        "records.attribution DfGhlrbNm6EcEMTL1XOU1Cft54dEbjxZ1b0AX-R0ibE",
        "records.attribution R8DOFHVoN-xX5Y9Qsr8gdEJi9naxV60fsKRwKdapCmY",
        "task bN-BgctW2G8o0baHyd9bQ9VjwOSWOMy0c3wKfVWb3G4",
    ];
    let listed =
        format!(r#"INSERT INTO "_ankurah_sqlite_model_map" SELECT * FROM "_ankurah_sqlite_model_map" WHERE {tables};"#);
    let expected = components.map(|component| (None, format!("the table of {component}")));
    assert_eq!(twice("_ankurah_sqlite_model_map", &listed), expected);
    let task = record("Sweep the pier");
    let member = format!(
        r#"INSERT INTO "_ankurah_entity_model" SELECT '{task}', "model_key" FROM "_ankurah_sqlite_model_map"
           WHERE {tables};"#
    );
    let expected = components.map(|component| (Some(task), format!("a membership in {component}")));
    assert_eq!(twice("_ankurah_entity_model", &member), expected);
}
