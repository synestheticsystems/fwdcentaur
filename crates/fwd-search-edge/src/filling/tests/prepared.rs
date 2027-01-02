//! When the vectors that are held get a graph, asked of the database itself.

use super::*;
use fwd_core::search_contract::modules::vector_index::{NearestVectors, COMPARED_WHOLE_BELOW};

/// How many vectors the database has in a graph, and why the index may not be asked.
fn after_it_is_prepared(opened: &mut Opened) -> Result<(usize, Option<String>), Box<dyn Error>> {
    opened.filled.prepare()?;
    let in_a_graph = opened.filled.index.read()?.open()?.0.in_a_graph()?;
    Ok((in_a_graph, opened.asked.state()?.not_ready))
}

fn blanks(count: usize) -> Vec<RecordVector> {
    (0..count).map(|number| without_a_vector(&format!("blank-{number}"), "project-a", SearchedKind::Task)).collect()
}

fn ids(rows: &[RecordVector]) -> Vec<&str> {
    rows.iter().map(|row| row.facts.record.as_str()).collect()
}

type Fills = fn(&mut FilledIndex) -> Result<(), VectorIndexError>;

/// Ways to come to hold one vector fewer than get a graph, none of which prepares the index on the way.
const WAYS_TO_ONE_TOO_FEW: [(&str, Fills); 5] = [
    ("put once", |filled| filled.put(&tasks(1..256))),
    ("among records without a vector", |filled| {
        filled.put(&blanks(300))?;
        filled.put(&tasks(1..256))
    }),
    ("put twice", |filled| {
        filled.put(&tasks(1..256))?;
        filled.put(&tasks(1..256))
    }),
    ("some of more taken out", |filled| {
        filled.put(&tasks(1..400))?;
        filled.take_out(&ids(&tasks(256..400)))
    }),
    ("some of more put again without a vector", |filled| {
        filled.put(&tasks(1..400))?;
        let without = |row: RecordVector| RecordVector { vector: None, ..row };
        filled.put(&tasks(256..400).into_iter().map(without).collect::<Vec<_>>())
    }),
];

#[test]
fn vectors_get_a_graph_from_256_on_however_they_came_to_be_held() -> Checked {
    for (way, fills) in WAYS_TO_ONE_TOO_FEW {
        let folder = MadeUpFolder::new()?;
        let mut opened = opened_in(folder.path())?;
        fills(&mut opened.filled)?;
        assert_eq!(after_it_is_prepared(&mut opened)?, (0, None), "{way}: 255 can be asked without a graph");
        opened.filled.put(&tasks(0..1))?;
        assert_eq!(opened.asked.state()?.not_ready.as_deref(), Some("is being made"), "{way}");
        assert_eq!(after_it_is_prepared(&mut opened)?, (COMPARED_WHOLE_BELOW, None), "{way}: one more");
    }
    Ok(())
}

#[test]
fn an_index_that_shrank_and_grew_again_can_be_asked() -> Checked {
    let folder = MadeUpFolder::new()?;
    let mut opened = opened_in(folder.path())?;
    opened.filled.put(&tasks(0..400))?;
    assert_eq!(after_it_is_prepared(&mut opened)?, (400, None));
    opened.filled.take_out(&ids(&tasks(0..400)))?;
    assert_eq!(after_it_is_prepared(&mut opened)?.1, None);
    for round in 0..8 {
        opened.filled.put(&tasks(1_000 + round * 64..1_064 + round * 64))?;
        assert_eq!(after_it_is_prepared(&mut opened)?.1, None, "after round {round}");
    }
    Ok(())
}

/// A graph that has lost many vectors is made anew by itself, and what waits is left waiting.
#[test]
fn what_waits_is_not_forgotten_when_the_database_only_tidies_its_graph() -> Checked {
    let folder = MadeUpFolder::new()?;
    let mut opened = opened_in(folder.path())?;
    opened.filled.put(&tasks(0..2_000))?;
    assert_eq!(after_it_is_prepared(&mut opened)?, (2_000, None));
    opened.filled.take_out(&ids(&tasks(0..600)))?;
    // Thirty wait, and they were written often enough that 256 might.
    for _ in 0..9 {
        opened.filled.put(&tasks(600..630))?;
    }
    let (in_a_graph, not_ready) = after_it_is_prepared(&mut opened)?;
    assert_eq!((in_a_graph, not_ready), (1_370, None), "the graph was made anew, of what had not left it");
    // So with one more the most can wait from which the database builds.
    let is_due = |filled: &FilledIndex| Ok::<_, VectorIndexError>(filled.index.read()?.open()?.1.is_due_to_be_built());
    assert!(!is_due(&opened.filled)?);
    opened.filled.put(&tasks(600..601))?;
    assert!(is_due(&opened.filled)?, "what waited is forgotten");
    Ok(())
}
