//! What the database says of a store that is damaged, by the kinds of its errors. None of them is want of room.
//!
//! The index opens no store that an earlier run left, so each of these is a store that the index made and closed, damaged
//! in one file, and opened here by the database's own call.

use super::*;
use crate::made_up::{a_vector, opened_in, tasks, MadeUpFolder, NUMBERS};
use crate::question::{By, How};
use fwd_core::search_contract::modules::vector_index::FillVectorIndex;
use std::error::Error;
use std::fs;

/// The folder of an index that was filled and closed, with one part of its store in a graph and one that waits.
fn closed() -> Result<MadeUpFolder, Box<dyn Error>> {
    let folder = MadeUpFolder::new()?;
    let mut opened = opened_in(folder.path())?;
    opened.filled.put(&tasks(0..300))?;
    opened.filled.prepare()?;
    opened.filled.put(&tasks(300..350))?;
    // So that the part with the graph keeps account of some that left it.
    (0..10).try_for_each(|number| {
        opened.filled.change_facts(&format!("task-{number:04}"), "project-b", SearchedKind::Task)
    })?;
    Ok(folder)
}

/// Damages the one file of the store that ends in `name`.
fn damage(folder: &Path, name: &str, damage: fn(&Path) -> std::io::Result<()>) -> Result<(), Box<dyn Error>> {
    let mut found = 0;
    for part in fs::read_dir(folder.join("store/segments"))? {
        let file = part?.path().join(name);
        if file.exists() {
            damage(&file)?;
            found += 1;
        }
    }
    assert_eq!(found, 1, "one part of the store has a file {name}");
    Ok(())
}

/// Opens the store in `folder` as it stands, reads what it holds, and compares a vector with all of it.
fn read_whole(folder: &Path) -> Result<(), Fault> {
    let shard = guarded(folder, Call::Make, || EdgeShard::load(&folder.join("store"), None))?;
    let store = Store { shard: Some(shard), folder: folder.to_owned() };
    store.everything()?;
    let whole = Question { by: By::Nothing, without: Vec::new(), how: How::ComparedWhole, at_most: 10 };
    let query = a_vector(NUMBERS, 0).expect("it has numbers");
    store.nearest(&query, &whole).map(drop)
}

#[test]
fn a_store_that_is_damaged_gives_a_failure_whatever_kind_the_damage_is_of() -> Result<(), Box<dyn Error>> {
    type Damage = fn(&Path) -> std::io::Result<()>;
    let gone: Damage = |file| fs::remove_file(file);
    let empty: Damage = |file| fs::write(file, "");
    let cut: Damage = |file| fs::read(file).and_then(|all| fs::write(file, &all[..all.len() / 2]));
    let zeros: Damage = |file| fs::read(file).and_then(|all| fs::write(file, vec![0; all.len()]));
    for (file, done, call, says, is_panic) in [
        ("id_tracker.deleted", gone, Call::Make, "Storage file not found", false),
        ("id_tracker.mappings", cut, Call::Make, "Inconsistent storage", false),
        ("mutable_id_tracker.mappings", zeros, Call::Make, "Corrupted ID tracker mapping storage", false),
        // It opens, and the damage is met by whoever comes to the vectors.
        ("vector_storage/vectors/chunk_0.mmap", gone, Call::Ask, "is not readable from", false),
        ("id_tracker.deleted", empty, Call::Make, "out of range", true),
    ] {
        let folder = closed()?;
        read_whole(folder.path())?;
        damage(folder.path(), file, done)?;
        let fault = read_whole(folder.path()).err().ok_or_else(|| format!("{file} is not missed"))?;
        assert!(fault.to_string().contains(says), "{file}: {fault}");
        assert_eq!((fault.is_panic, fault.during), (is_panic, call), "{file}: {fault}");
        let error = VectorIndexError::from(fault);
        assert!(matches!(error, VectorIndexError::Failed { .. }), "{file}: {error:?}");
    }
    Ok(())
}
