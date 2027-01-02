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
fn the_file_is_filled_and_read_by_two_connections_each_with_its_own_wait_at_a_lock_and_one_only_reads() -> Tested {
    let scratch = ScratchTable::new()?;
    let (file, reads) = open(&scratch.path, &model("counts", 1), OpenedBy::ABuildWithTheModel)?;
    for (conn, waits_ms, whose) in [(&file.conn, 5000, "the filler's"), (&reads, 250, "a search's")] {
        let held: i64 = conn.pragma_query_value(None, "busy_timeout", |row| row.get(0))?;
        assert_eq!(held, waits_ms, "{whose}");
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

/// Turns `scratch`, which nothing has open, back to the journal mode that SQLite gives a new file, and has it not be
/// read once it goes over to WAL mode: a folder stands where SQLite makes the file that WAL mode needs.
fn cannot_be_read_once_in_wal_mode(scratch: &ScratchTable) -> Result<std::path::PathBuf, Box<dyn std::error::Error>> {
    let turned_back = scratch.another_connection()?;
    let mode: String = turned_back.pragma_update_and_check(None, "journal_mode", "DELETE", |row| row.get(0))?;
    assert_eq!(mode, "delete");
    let in_the_way = scratch.path.with_extension("sqlite-shm");
    std::fs::create_dir(&in_the_way)?;
    Ok(in_the_way)
}

#[test]
fn an_opening_that_fails_has_emptied_and_dropped_nothing_and_the_next_one_says_what_it_does() -> Tested {
    let (earlier, later) = (model("earlier", 1), model("later", 2));
    let emptied_of = Some(earlier.fingerprint.clone());
    let cases = [
        (&later, Opening { emptied_of, rows_dropped: 0 }, vec![]),
        (&earlier, Opening { emptied_of: None, rows_dropped: 1 }, vec!["sound".to_owned()]),
    ];
    for (opened_for, done, left) in cases {
        let scratch = ScratchTable::new()?;
        drop(scratch.open(&earlier));
        scratch.write_row("sound", Some(&SOUND))?;
        scratch.write_row("too-short", Some(&SOUND[..7]))?;
        let before = scratch.in_the_file()?;
        let in_the_way = cannot_be_read_once_in_wal_mode(&scratch)?;
        let failed = scratch.open(opened_for).opening().cloned().map_err(|why| why.to_string());
        std::fs::remove_dir(in_the_way)?;
        assert_eq!(scratch.in_the_file()?, before, "{failed:?}");
        let sentence = format!("the table of vectors {} could not be read or written", scratch.path.display());
        assert!(failed.as_ref().is_err_and(|error| error.starts_with(&sentence)), "{failed:?}");
        assert_eq!(scratch.open(opened_for).opening().map_err(|why| why.to_string())?, &done);
        assert_eq!(scratch.records()?, left);
    }
    Ok(())
}
