//! The table of vectors in the place of the second index: what an opening of it costs the model, and that the words
//! go on while it is closed.

mod index_behind_it;

use super::*;
use crate::likeness::vector_table::made_up::{model, ScratchTable, SOUND};
use crate::likeness::vector_table::{ModelInOrder, OpenedBy, VectorTable, VectorTableError};
use crate::made_up_modules::likeness_by;
use fwd_core::search_contract::likeness::{LikenessAsk, LikenessOff};

/// The words and the table of a store that has two tasks and a comment whose text gives no vector.
struct Kept {
    words: tempfile::TempDir,
    vectors: ScratchTable,
}

const RECORDS: [&str; 3] = ["comment-blank", "task-a", "task-b"];

fn records() -> [VersionedRecord<'static>; 3] {
    [
        made_up::task("task-a", "Count the lanterns"),
        made_up::task("task-b", "Mend the sail"),
        made_up::comment("comment-blank", ""),
    ]
}

/// An ask for the records like lanterns, in the tests' project.
fn an_ask() -> LikenessAsk {
    LikenessAsk {
        query: "lanterns".to_owned(),
        project: PROJECT.to_owned(),
        every_project: false,
        kinds: SearchedKind::ALL.to_vec(),
        at_most: 50,
        left_out: Vec::new(),
        lean: 0.0,
        lean_toward: Vec::new(),
        left_out_of_the_leaning: Vec::new(),
    }
}

impl Kept {
    fn new() -> std::io::Result<Kept> {
        Ok(Kept { words: tempfile::tempdir()?, vectors: ScratchTable::new()? })
    }

    /// Every record was swept, and has its vector from `held`, a made-up model that counts words.
    fn with_the_vectors_of(held: &ModelInOrder) -> Result<Kept, Box<dyn std::error::Error>> {
        let kept = Kept::new()?;
        let mut filling = kept.filling(kept.vectors.open(held))?;
        sweep(&mut filling, &records())?;
        embed(&mut filling, &mut CountsWords::new(&held.fingerprint.model), &records())?;
        assert_eq!(filling.waiting(), Some(0));
        Ok(kept)
    }

    fn search_index(&self) -> PathBuf {
        self.words.path().join("search.sqlite")
    }

    fn filling(&self, table: VectorTable) -> Result<Filling<VectorTable>, SearchIndexError> {
        Ok(Filling::of(SearchIndex::open(&self.search_index())?, table))
    }
}

#[test]
fn a_build_without_a_model_keeps_every_vector_of_whatever_model_through_a_sweep() -> Tested {
    let held = model("held", 2);
    for named in [held.clone(), model("later", 3), model("earlier", 1)] {
        let kept = Kept::with_the_vectors_of(&held)?;
        let before = kept.vectors.in_the_file()?;
        assert_eq!(before.rows.len(), 3);
        let table = VectorTable::open(&kept.vectors.path, &named, OpenedBy::ABuildWithoutAModel);
        let mut filling = kept.filling(table)?;
        sweep(&mut filling, &records())?;
        assert_eq!(filling.waiting(), Some(0), "{named:?}");
        assert_eq!(kept.vectors.in_the_file()?, before, "{named:?}");
    }
    Ok(())
}

#[test]
fn a_build_with_an_earlier_model_costs_a_later_models_table_nothing_through_a_sweep() -> Tested {
    let kept = Kept::with_the_vectors_of(&model("later", 2))?;
    let before = kept.vectors.in_the_file()?;
    let table = kept.vectors.open(&model("earlier", 1));
    assert!(matches!(table.opening(), Err(VectorTableError::AnotherModels { .. })), "{:?}", table.opening());
    let mut filling = kept.filling(table)?;
    // With nothing left in the store: what is met by no sweep is taken out of a table that is open.
    sweep(&mut filling, &[])?;
    assert_eq!(kept.vectors.in_the_file()?, before);
    Ok(())
}

#[test]
fn after_damaged_rows_were_dropped_their_records_wait_and_no_other() -> Tested {
    let counts = model("counts", 1);
    let kept = Kept::with_the_vectors_of(&counts)?;
    kept.vectors.another_connection()?.execute("UPDATE vector SET numbers = x'00' WHERE record = 'task-b'", [])?;
    let table = kept.vectors.open(&counts);
    assert_eq!(table.opening().map_err(|why| why.to_string())?.rows_dropped, 1);
    let mut filling = kept.filling(table)?;
    sweep(&mut filling, &records())?;
    assert_eq!(waits(&mut filling), ["task-b"]);
    Ok(())
}

#[test]
fn the_words_go_on_while_the_table_is_closed_and_every_record_waits_once_it_is_open() -> Tested {
    let counts = model("counts", 1);
    let kept = Kept::new()?;
    let another_filler = kept.vectors.open(&counts);
    let table = kept.vectors.open(&counts);
    assert!(matches!(table.opening(), Err(VectorTableError::BeingFilled { .. })), "{:?}", table.opening());
    let asks = table.asks();
    let mut filling = kept.filling(table)?;

    sweep(&mut filling, &records())?;
    assert_eq!(made_up::holding(&made_up::opened_to_search(&kept.search_index())?, "lanterns")?, ["task-a"]);
    let ask = an_ask();
    let mut embedder = CountsWords::new("counts");
    assert_eq!(likeness_by(&mut embedder, &asks, None)(&ask).err(), Some(LikenessOff::VectorIndexFailed));
    assert_eq!(embedder.queries_asked, NONE, "no model runs for a table that is closed");
    // A batch comes to nothing, and gives no error.
    embed(&mut filling, &mut embedder, &records())?;

    drop(another_filler);
    filling.vector_index_mut().open_again().map_err(|why| why.to_string())?;
    sweep(&mut filling, &records())?;
    assert_eq!(waits(&mut filling), RECORDS, "the table took nothing while it was closed");
    assert_eq!(asks.vector_of("task-a", &counts.fingerprint)?, None);
    assert_eq!(likeness_by(&mut embedder, &asks, None)(&ask).err(), Some(LikenessOff::VectorIndexNotReady));

    embed(&mut filling, &mut embedder, &records())?;
    let sound = fwd_core::search_contract::modules::vector::Vector::of(SOUND.to_vec())?;
    assert_eq!(asks.vector_of("task-a", &counts.fingerprint)?, sound, "the handle that was given out before answers");
    Ok(())
}

#[test]
fn a_filling_over_the_table_can_be_sent_to_a_thread_of_its_own() {
    fn sent<T: Send>() {}
    sent::<Filling<VectorTable>>();
}
