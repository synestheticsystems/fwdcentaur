//! Whose vectors the table holds, and what an opening makes of another model's.

use crate::likeness::vector_table::VectorTableError;
use fwd_core::search_contract::modules::embedder::Fingerprint;
use rusqlite::{params, Connection, Transaction};
use std::path::Path;

/// A model's fingerprint, and its place in the order in which fwd's builds took up their models.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelInOrder {
    pub fingerprint: Fingerprint,
    /// It is counted up with each change of the model, and of whatever else is in the fingerprint. A fingerprint
    /// alone does not say which of two models is the later.
    pub ordinal: u32,
}

/// Whether the build that opens the table can make vectors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenedBy {
    /// It fills the table with the vectors of its model.
    ABuildWithTheModel,
    /// It keeps the table level with the store in facts and removals, and could give back no vector that it threw
    /// away. So it never empties a table, and takes one for whatever model's vectors it holds.
    ABuildWithoutAModel,
}

/// Whose vectors the table holds once it is open, and whose it was emptied of for that.
pub(in crate::likeness::vector_table) struct Settled {
    pub(in crate::likeness::vector_table) held: Fingerprint,
    pub(in crate::likeness::vector_table) emptied_of: Option<Fingerprint>,
}

/// Whose vectors the file holds, as it says itself.
pub(in crate::likeness::vector_table) fn held(conn: &Connection) -> rusqlite::Result<ModelInOrder> {
    conn.prepare_cached("SELECT model, revision, numbers, recipe, ordinal FROM made_by")?.query_row([], |row| {
        let (model, revision, numbers, recipe) = (row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?);
        Ok(ModelInOrder { fingerprint: Fingerprint { model, revision, numbers, recipe }, ordinal: row.get(4)? })
    })
}

/// Writes that the file holds the vectors of `model`.
pub(in crate::likeness::vector_table) fn write(tx: &Transaction<'_>, model: &ModelInOrder) -> rusqlite::Result<()> {
    let ModelInOrder { fingerprint: Fingerprint { model, revision, numbers, recipe }, ordinal } = model;
    tx.execute("DELETE FROM made_by", [])?;
    tx.execute(
        "INSERT INTO made_by (model, revision, numbers, recipe, ordinal) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![model, revision, numbers, recipe, ordinal],
    )?;
    Ok(())
}

/// Settles whose vectors the file at `path` holds from now on, when a build that goes by `model` opens it.
pub(in crate::likeness::vector_table) fn settle(
    tx: &Transaction<'_>,
    path: &Path,
    model: &ModelInOrder,
    by: OpenedBy,
) -> Result<Settled, VectorTableError> {
    let failed = |source| VectorTableError::of_sqlite(path, source);
    let holds_a_row: bool =
        tx.query_row("SELECT EXISTS (SELECT 1 FROM vector)", [], |row| row.get(0)).map_err(failed)?;
    if !holds_a_row {
        write(tx, model).map_err(failed)?;
        return Ok(Settled { held: model.fingerprint.clone(), emptied_of: None });
    }
    let held = held(tx).map_err(|source| match source {
        rusqlite::Error::QueryReturnedNoRows => {
            let what = "it does not say which model made its vectors".to_owned();
            VectorTableError::Damaged { path: path.to_path_buf(), what }
        }
        source => failed(source),
    })?;
    if by == OpenedBy::ABuildWithoutAModel {
        return Ok(Settled { held: held.fingerprint, emptied_of: None });
    }
    if held.fingerprint == model.fingerprint {
        if held.ordinal < model.ordinal {
            write(tx, model).map_err(failed)?;
        }
        return Ok(Settled { held: held.fingerprint, emptied_of: None });
    }
    if held.ordinal < model.ordinal {
        tx.execute("DELETE FROM vector", []).map_err(failed)?;
        write(tx, model).map_err(failed)?;
        return Ok(Settled { held: model.fingerprint.clone(), emptied_of: Some(held.fingerprint) });
    }
    // Of a later model, or of one with the same place in the order: then somebody forgot to count up, and nothing
    // says which of the two is the later.
    let (held, opened_for) = (Box::new(held.fingerprint), Box::new(model.fingerprint.clone()));
    Err(VectorTableError::AnotherModels { path: path.to_path_buf(), held, opened_for })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keeping::search_index::made_up::Tested;
    use crate::likeness::vector_table::made_up::{model, InTheFile, ScratchTable};
    use crate::likeness::vector_table::{Opening, VectorTable};

    /// A table that a build with `held` made, and which holds two rows.
    fn holding_vectors_of(held: &ModelInOrder) -> Result<ScratchTable, Box<dyn std::error::Error>> {
        let scratch = ScratchTable::new()?;
        drop(scratch.open(held));
        scratch.write_row("task-a", Some(&[1.0; 8]))?;
        scratch.write_row("task-blank", None)?;
        Ok(scratch)
    }

    const NOTHING_DONE: Opening = Opening { emptied_of: None, rows_dropped: 0 };

    #[test]
    fn a_table_without_a_row_is_laid_out_for_the_model_it_is_opened_for() -> Tested {
        for by in [OpenedBy::ABuildWithTheModel, OpenedBy::ABuildWithoutAModel] {
            for ordinal in 1..=3 {
                let scratch = ScratchTable::new()?;
                drop(scratch.open(&model("held", 2)));
                let opened = VectorTable::open(&scratch.path, &model("opened for", ordinal), by);
                assert_eq!(opened.opening().map_err(|why| why.to_string())?, &NOTHING_DONE, "it had none to empty");
                assert_eq!(scratch.in_the_file()?.made_by, [model("opened for", ordinal)]);
            }
        }
        Ok(())
    }

    #[test]
    fn a_table_of_the_same_model_is_kept_with_the_greater_ordinal() -> Tested {
        for (opened_for, greater) in [(1, 2), (2, 2), (3, 3)] {
            let scratch = holding_vectors_of(&model("counts", 2))?;
            let before = scratch.in_the_file()?;
            let opened = scratch.open(&model("counts", opened_for));
            assert_eq!(opened.opening().map_err(|why| why.to_string())?, &NOTHING_DONE);
            let kept = InTheFile { made_by: vec![model("counts", greater)], ..before };
            assert_eq!(scratch.in_the_file()?, kept);
        }
        Ok(())
    }

    #[test]
    fn a_table_of_an_earlier_model_is_emptied_and_the_opening_says_of_whose() -> Tested {
        let scratch = holding_vectors_of(&model("earlier", 1))?;
        let opened = scratch.open(&model("later", 2));
        let emptied_of = Some(model("earlier", 1).fingerprint);
        assert_eq!(opened.opening().map_err(|why| why.to_string())?, &Opening { emptied_of, rows_dropped: 0 });
        let InTheFile { made_by, rows, .. } = scratch.in_the_file()?;
        assert_eq!((made_by, rows), (vec![model("later", 2)], vec![]));
        Ok(())
    }

    #[test]
    fn a_table_of_a_later_model_or_of_one_with_the_same_ordinal_is_refused_and_left_as_it_is() -> Tested {
        for held in [model("held", 3), model("held", 2)] {
            let scratch = holding_vectors_of(&held)?;
            let before = (scratch.bytes()?, scratch.in_the_file()?);
            match scratch.open(&model("opened for", 2)).opening() {
                Err(VectorTableError::AnotherModels { held: found, opened_for, .. }) => {
                    assert_eq!(**found, held.fingerprint);
                    assert_eq!(**opened_for, model("opened for", 2).fingerprint);
                }
                other => panic!("another model's vectors are not emptied: {other:?}"),
            }
            assert!((scratch.bytes()?, scratch.in_the_file()?) == before, "no byte of the file is changed");
        }
        Ok(())
    }

    #[test]
    fn a_build_without_a_model_takes_a_table_for_whatever_it_holds_and_empties_none() -> Tested {
        let held = model("held", 2);
        for named in [model("held", 1), model("held", 3), model("other", 1), model("other", 2), model("other", 3)] {
            let scratch = holding_vectors_of(&held)?;
            let before = scratch.in_the_file()?;
            let opened = VectorTable::open(&scratch.path, &named, OpenedBy::ABuildWithoutAModel);
            assert_eq!(opened.opening().map_err(|why| why.to_string())?, &NOTHING_DONE, "{named:?}");
            assert_eq!(scratch.in_the_file()?, before, "{named:?}");
        }
        Ok(())
    }

    #[test]
    fn a_table_with_rows_that_does_not_say_who_made_them_is_damaged() -> Tested {
        let scratch = holding_vectors_of(&model("counts", 1))?;
        scratch.another_connection()?.execute("DELETE FROM made_by", [])?;
        for by in [OpenedBy::ABuildWithTheModel, OpenedBy::ABuildWithoutAModel] {
            let opened = VectorTable::open(&scratch.path, &model("counts", 1), by);
            assert!(matches!(opened.opening(), Err(VectorTableError::Damaged { .. })), "{:?}", opened.opening());
        }
        assert_eq!(scratch.in_the_file()?.rows.len(), 2);
        Ok(())
    }
}
