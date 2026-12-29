use std::fs;

use tempfile::TempDir;

use super::*;
use crate::testing::fixture;

/// Opens the fixture's store once `alter` has changed it.
fn opened_after(alter: impl FnOnce(&Connection)) -> Result<(TempDir, OldStore), StoreError> {
    let (scratch, data) = fixture::copy("migrated");
    let path = data.join("store.sqlite");
    fixture::alter_store(&path, alter);
    Ok((scratch, OldStore::open(&path)?))
}

fn run(db: &Connection, statement: &str) {
    db.execute_batch(statement).unwrap();
}

#[test]
fn a_store_with_a_file_beside_it_that_sqlite_keeps_while_it_is_open_is_refused() {
    for suffix in ["-wal", "-shm", "-journal"] {
        let (_scratch, data) = fixture::copy("migrated");
        let beside = data.join(format!("store.sqlite{suffix}"));
        fs::write(&beside, "").unwrap();
        let refused = OldStore::open(&data.join("store.sqlite")).err();
        assert!(matches!(&refused, Some(StoreError::NotClosed(named)) if *named == beside), "{refused:?}");
    }
}

/// The name with `-journal` is longer than a file system takes, so nobody can say whether such a file is there.
#[test]
fn a_store_beside_which_a_name_cannot_be_looked_up_is_refused() {
    let (_scratch, data) = fixture::copy("migrated");
    let name = "s".repeat(250);
    let path = data.join(&name);
    fs::rename(data.join("store.sqlite"), &path).unwrap();
    let refused = OldStore::open(&path).err();
    assert!(
        matches!(&refused, Some(StoreError::File(file)) if file.path == data.join(format!("{name}-journal"))),
        "{refused:?}"
    );
}

#[test]
fn a_store_that_lacks_a_table_of_the_engines_is_refused() {
    let refused = opened_after(|db| run(db, r#"DROP TABLE "_ankurah_sqlite_column_map""#)).err();
    assert!(matches!(refused, Some(StoreError::NoFixedTable("_ankurah_sqlite_column_map"))), "{refused:?}");
}

#[test]
fn a_store_of_another_protocol_version_or_of_none_is_refused() {
    let refused = opened_after(|db| run(db, r#"UPDATE "_ankurah_meta" SET "value" = '2'"#)).err();
    assert!(
        matches!(&refused, Some(StoreError::ProtocolVersion { found: Some(found) }) if found == "2"),
        "{refused:?}"
    );
    let refused = opened_after(|db| run(db, r#"DELETE FROM "_ankurah_meta""#)).err();
    assert!(matches!(refused, Some(StoreError::ProtocolVersion { found: None })), "{refused:?}");
}

#[test]
fn a_table_that_no_component_is_registered_for_is_refused() {
    let refused = opened_after(|db| run(db, r#"CREATE TABLE "sqlitebackup" ("id" TEXT)"#)).err();
    assert!(matches!(&refused, Some(StoreError::UnknownTable(table)) if table == "sqlitebackup"), "{refused:?}");
}

#[test]
fn a_blob_with_a_byte_more_than_its_shape_is_refused_by_its_row() {
    for (table, column) in [
        ("_ankurah_event", "body"),
        ("_ankurah_event", "attestations"),
        ("_ankurah_entity", "state_buffer"),
        ("_ankurah_entity", "attestations"),
        ("_ankurah_entity_model", "model_key"),
    ] {
        let longer =
            format!(r#"UPDATE "{table}" SET "{column}" = CAST("{column}" || x'00' AS BLOB) WHERE "rowid" = 3"#);
        let (_scratch, store) = opened_after(|db| run(db, &longer)).unwrap();
        let read = store.events().err().or(store.states().err()).or(store.memberships().err());
        assert!(
            matches!(&read, Some(StoreError::Shape { table: named, rowid: 3, error: ShapeError::NotExact { .. } }) if named == table),
            "{table}.{column}: {read:?}"
        );
    }
}

#[test]
fn a_components_rows_come_in_the_order_of_their_last_writes() {
    let (store, readme) = (fixture::store("migrated"), fixture::readme_of("migrated"));
    let tables = store.table_names().unwrap();
    for table in ["task", "message"] {
        assert!(tables.iter().any(|(_, name)| name == table));
        let last = *store.rows_of(table).unwrap().last().unwrap();
        // The recipe wrote each first of its kind and wrote to it again last.
        assert!(
            readme.contains(&format!("The last row of `{table}` is `{last}`, the first record of its kind")),
            "{last}"
        );
    }
}
