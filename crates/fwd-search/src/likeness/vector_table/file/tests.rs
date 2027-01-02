//! What of a file that stands at the path is opened, what is refused, and what is dropped.

use super::*;
use crate::keeping::search_index::made_up::Tested;
use crate::likeness::vector_table::made_up::{model, ScratchTable, SOUND};
use crate::likeness::vector_table::VectorTable;

#[test]
fn a_file_is_made_with_its_folder_and_laid_out_for_the_model() -> Tested {
    let scratch = ScratchTable::in_a_folder_that_is_not_there()?;
    let table = scratch.open(&model("counts", 7));
    assert_eq!(table.opening().map_err(|why| why.to_string())?, &Opening::default());
    let file = scratch.in_the_file()?;
    assert_eq!((file.layout, file.made_by, file.rows), (1, vec![model("counts", 7)], vec![]));
    let mode: String = scratch.another_connection()?.pragma_query_value(None, "journal_mode", |row| row.get(0))?;
    assert_eq!(mode, "wal");
    Ok(())
}

#[test]
fn the_file_is_filled_and_read_by_two_connections_that_wait_at_locks_and_one_only_reads() -> Tested {
    let scratch = ScratchTable::new()?;
    let file = open(&scratch.path, &model("counts", 1), OpenedBy::ABuildWithTheModel)?;
    let reads = open_to_read(&scratch.path)?;
    for conn in [&file.conn, &reads] {
        let waits_ms: i64 = conn.pragma_query_value(None, "busy_timeout", |row| row.get(0))?;
        assert_eq!(waits_ms, 5000);
    }
    let synchronous: i64 = file.conn.pragma_query_value(None, "synchronous", |row| row.get(0))?;
    assert_eq!(synchronous, 1, "NORMAL: it syncs at a checkpoint and not at each commit");
    let written = reads.execute("DELETE FROM vector", []);
    assert!(written.is_err(), "it only reads: {written:?}");
    Ok(())
}

#[test]
fn a_file_that_is_no_table_of_vectors_is_refused_and_nothing_is_made_beside_it() -> Tested {
    let with_a_table = "CREATE TABLE task (id TEXT PRIMARY KEY); INSERT INTO task VALUES ('a task');";
    let with_anothers_mark = "PRAGMA application_id = 7;";
    for holds in [with_a_table, with_anothers_mark] {
        let scratch = ScratchTable::new()?;
        scratch.another_connection()?.execute_batch(holds)?;
        let before = scratch.bytes()?;
        for by in [OpenedBy::ABuildWithTheModel, OpenedBy::ABuildWithoutAModel] {
            let table = VectorTable::open(&scratch.path, &model("counts", 1), by);
            assert!(matches!(table.opening(), Err(VectorTableError::NotATableOfVectors { .. })), "{holds}");
        }
        assert!(scratch.bytes()? == before, "no byte of the file is changed: {holds}");
        assert_eq!(scratch.files()?, ["vectors.sqlite"], "and nothing is made beside it");
    }
    Ok(())
}

#[test]
fn a_file_of_a_newer_layout_is_refused_and_left_as_it_is() -> Tested {
    let scratch = ScratchTable::new()?;
    drop(scratch.open(&model("counts", 1)));
    scratch.write_row("task-a", Some(&SOUND))?;
    scratch.another_connection()?.pragma_update(None, "user_version", 2)?;
    let before = (scratch.bytes()?, scratch.in_the_file()?);
    match scratch.open(&model("later", 2)).opening() {
        Err(VectorTableError::NewerLayout { found, built, .. }) => assert_eq!((*found, *built), (2, 1)),
        other => panic!("a newer build's file is refused: {other:?}"),
    }
    assert!((scratch.bytes()?, scratch.in_the_file()?) == before, "no byte of the file is changed");
    Ok(())
}

#[test]
fn a_second_filler_is_refused_before_it_empties_what_the_first_fills() -> Tested {
    let scratch = ScratchTable::new()?;
    let first = scratch.open(&model("earlier", 1));
    scratch.write_row("task-a", Some(&SOUND))?;
    let before = scratch.in_the_file()?;
    let second = scratch.open(&model("later", 2));
    assert!(matches!(second.opening(), Err(VectorTableError::BeingFilled { .. })), "{:?}", second.opening());
    assert_eq!(scratch.in_the_file()?, before);
    drop(first);
    assert!(scratch.open(&model("later", 2)).opening().is_ok());
    Ok(())
}

#[test]
fn a_file_with_a_damaged_page_and_one_of_other_bytes_are_refused_and_left_as_they_are() -> Tested {
    let damaged_page = ScratchTable::new()?;
    drop(damaged_page.open(&model("counts", 1)));
    damaged_page.write_row("task-a", Some(&SOUND))?;
    damaged_page.damage_the_index_of_the_records()?;
    let other_bytes = ScratchTable::new()?;
    std::fs::write(&other_bytes.path, "no database at all, ".repeat(100))?;
    for scratch in [damaged_page, other_bytes] {
        let before = scratch.bytes()?;
        // Of the later model too, which would else empty the file.
        for model in [model("counts", 1), model("later", 2)] {
            let table = scratch.open(&model);
            assert!(matches!(table.opening(), Err(VectorTableError::Damaged { .. })), "{:?}", table.opening());
        }
        assert!(scratch.bytes()? == before, "no byte of the file is changed");
    }
    Ok(())
}

#[test]
fn a_damaged_row_is_dropped_as_the_file_is_opened_and_counted() -> Tested {
    let (mut not_a_number, mut infinite) = (SOUND, SOUND);
    (not_a_number[3], infinite[7]) = (f32::NAN, f32::NEG_INFINITY);
    for by in [OpenedBy::ABuildWithTheModel, OpenedBy::ABuildWithoutAModel] {
        let scratch = ScratchTable::new()?;
        drop(scratch.open(&model("counts", 1)));
        scratch.write_row("sound", Some(&SOUND))?;
        scratch.write_row("without-a-vector", None)?;
        scratch.write_row("too-short", Some(&SOUND[..7]))?;
        scratch.write_row("too-long", Some(&[SOUND, SOUND].concat()))?;
        scratch.write_row("not-a-number", Some(&not_a_number))?;
        scratch.write_row("infinite", Some(&infinite))?;
        scratch.write_row("all-nothing", Some(&[0.0; 8]))?;
        for (record, damage) in [
            ("no-whole-numbers", "numbers = CAST(numbers || x'00' AS BLOB)"),
            ("numbers-in-words", "numbers = 'one, two'"),
            ("short-hash", "text_hash = x'01'"),
            ("no-kind", "kind = 'ledger'"),
            ("no-record", "record = x'ff'"),
        ] {
            scratch.write_row(record, Some(&SOUND))?;
            let damaged = format!("UPDATE vector SET {damage} WHERE record = ?1");
            assert_eq!(scratch.another_connection()?.execute(&damaged, [record])?, 1);
        }
        let table = VectorTable::open(&scratch.path, &model("counts", 1), by);
        let opening = table.opening().map_err(|why| why.to_string())?;
        assert_eq!(opening, &Opening { emptied_of: None, rows_dropped: 10 });
        assert_eq!(scratch.records()?, ["sound", "without-a-vector"]);
    }
    Ok(())
}
