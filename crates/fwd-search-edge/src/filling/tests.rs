use super::*;
use crate::facts::{project_and_kind, KIND, PROJECT, PROJECT_AND_KIND};
use crate::made_up::{a_row, opened_in, tasks, without_a_vector, MadeUpFolder};
use crate::opening::{open_anew, Opened};
use qdrant_edge::external::serde_json::Value;
use std::error::Error;

#[cfg(debug_assertions)]
mod faults;
mod prepared;

type Checked = Result<(), Box<dyn Error>>;

mod suite {
    use super::*;

    /// Lends the filling half of an index in a folder of its own, for each scenario that every vector index runs.
    fn filled(made_by: &Fingerprint, scenario: &mut dyn FnMut(&mut dyn FillVectorIndex)) {
        let folder = MadeUpFolder::new().expect("a temporary folder");
        let mut opened = open_anew(folder.path(), made_by).expect("an index in an empty folder");
        scenario(&mut opened.filled);
    }

    fwd_core::vector_index_suite!(filling: filled);
}

/// The project, the kind and the joined fact that stand beside a record in the database itself, where nothing else may.
fn in_the_database(filled: &FilledIndex, record: &str) -> Result<[String; 3], Box<dyn Error>> {
    let kept = filled.index.read()?;
    let (store, held) = kept.open()?;
    let number = held.get(record).ok_or("the record is not held")?.number;
    let beside = store.beside(number)?.ok_or("nothing stands beside the record")?;
    assert_eq!(beside.0.len(), 3, "{beside:?}");
    let fact = |name: &str| beside.0.get(name).and_then(Value::as_str).unwrap_or("missing").to_owned();
    Ok([fact(PROJECT), fact(KIND), fact(PROJECT_AND_KIND)])
}

/// What has to stand there for a project and a kind.
fn as_it_should_be(project: &str, kind: SearchedKind) -> [String; 3] {
    [project.to_owned(), kind.word().to_owned(), project_and_kind(project, kind)]
}

#[test]
fn a_record_carries_its_joined_fact_from_the_first_put_and_through_a_change_of_facts() -> Checked {
    let folder = MadeUpFolder::new()?;
    let Opened { mut filled, .. } = opened_in(folder.path())?;
    let every_kind_of = |project: &'static str| {
        SearchedKind::ALL.map(|kind| a_row(&format!("{}-of-{project}", kind.word()), project, kind))
    };
    let mut rows = ["project-a", "project-b", "project-c"].map(every_kind_of).concat();
    rows.push(without_a_vector("blank", "project-a", SearchedKind::Comment));
    filled.put(&rows)?;
    // Read before anything else is written, so that no later write can have added it.
    for RecordVector { facts, .. } in &rows {
        assert_eq!(in_the_database(&filled, &facts.record)?, as_it_should_be(&facts.project, facts.kind));
    }
    for (record, project, kind) in [
        ("task-of-project-a", "project-b", SearchedKind::Task),
        ("task-of-project-b", "project-b", SearchedKind::Decision),
        ("scope-of-project-c", "project-a", SearchedKind::Question),
        ("blank", "project-c", SearchedKind::Comment),
    ] {
        filled.change_facts(record, project, kind)?;
        assert_eq!(in_the_database(&filled, record)?, as_it_should_be(project, kind));
    }
    Ok(())
}

#[test]
fn a_record_that_stands_in_a_list_twice_is_held_as_its_last() -> Checked {
    let folder = MadeUpFolder::new()?;
    let Opened { mut filled, .. } = opened_in(folder.path())?;
    let (first, last) = (
        a_row("twice", "project-a", SearchedKind::Task),
        without_a_vector("twice", "project-b", SearchedKind::Decision),
    );
    filled.put(&[first, a_row("once", "project-a", SearchedKind::Task), last.clone()])?;
    assert_eq!(filled.held()?.len(), 2);
    assert_eq!(filled.held_for("twice")?, Some(last.facts));
    assert_eq!(in_the_database(&filled, "twice")?, as_it_should_be("project-b", SearchedKind::Decision));
    // The first two numbers are those of the two, so a third would be that of a record which was put twice.
    assert!(filled.index.read()?.open()?.0.beside(2)?.is_none(), "and the database has each once");
    Ok(())
}
