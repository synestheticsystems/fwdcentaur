use super::*;
use crate::database::facts::project_and_kind;
use crate::made_up::{a_row, opened_in, tasks, without_a_vector, MadeUpFolder};
use crate::opening::{open_anew, Opened};
use crate::vector_index::question::{By, How, Question};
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

const PROJECTS: [&str; 3] = ["project-a", "project-b", "project-c"];

/// By which facts the database finds the vector of a record, where it is asked by one project, one kind or one pair of
/// the two.
fn found_by(filled: &FilledIndex, record: &str) -> Result<Vec<By<'static>>, Box<dyn Error>> {
    let kept = filled.index.read()?;
    let (store, held) = kept.open()?;
    let number = held.number_of(record).ok_or("the record is not held with a vector")?;
    let to = store.vector_of(number)?;
    let pairs = PROJECTS.into_iter().flat_map(|project| SearchedKind::ALL.map(|kind| project_and_kind(project, kind)));
    let every_fact = PROJECTS.into_iter().map(By::Project);
    let every_fact = every_fact.chain(SearchedKind::ALL.into_iter().map(|kind| By::Kinds(vec![kind])));
    let mut finds = Vec::new();
    for by in every_fact.chain(pairs.map(|pair| By::ProjectAndKind(vec![pair]))) {
        let question = Question { by, without: Vec::new(), how: How::ComparedWhole, at_most: 50 };
        if store.nearest(&to, &question)?.contains(&number) {
            finds.push(question.by);
        }
    }
    Ok(finds)
}

/// By which it has to be found as a record of a project and a kind.
fn as_it_should_be(project: &'static str, kind: SearchedKind) -> Vec<By<'static>> {
    vec![By::Project(project), By::Kinds(vec![kind]), By::ProjectAndKind(vec![project_and_kind(project, kind)])]
}

#[test]
fn a_record_is_found_by_its_project_its_kind_and_the_two_joined_from_the_first_put_and_after_a_change() -> Checked {
    let folder = MadeUpFolder::new()?;
    let Opened { mut filled, .. } = opened_in(folder.path())?;
    let pairs = || PROJECTS.into_iter().flat_map(|project| SearchedKind::ALL.map(|kind| (project, kind)));
    let id = |project: &str, kind: SearchedKind| format!("{}-of-{project}", kind.word());
    filled.put(&pairs().map(|(project, kind)| a_row(&id(project, kind), project, kind)).collect::<Vec<_>>())?;
    // Asked before anything else is written, so that no later write can have added a fact.
    for (project, kind) in pairs() {
        assert_eq!(found_by(&filled, &id(project, kind))?, as_it_should_be(project, kind));
    }
    for (record, project, kind) in [
        ("task-of-project-a", "project-b", SearchedKind::Task),
        ("task-of-project-b", "project-b", SearchedKind::Decision),
        ("scope-of-project-c", "project-a", SearchedKind::Question),
    ] {
        filled.change_facts(record, project, kind)?;
        assert_eq!(found_by(&filled, record)?, as_it_should_be(project, kind));
    }
    Ok(())
}

/// The numbers under which the database holds a vector, of the first ten that could be given.
fn numbers_in_the_database(filled: &FilledIndex) -> Result<Vec<u64>, Box<dyn Error>> {
    let kept = filled.index.read()?;
    let (store, _) = kept.open()?;
    let mut held = Vec::new();
    for number in 0..10 {
        if store.numbers_of(number)?.is_some() {
            held.push(number);
        }
    }
    Ok(held)
}

#[test]
fn a_record_that_stands_in_a_list_twice_is_held_as_its_last() -> Checked {
    let folder = MadeUpFolder::new()?;
    let Opened { mut filled, .. } = opened_in(folder.path())?;
    let twice = |last: RecordVector| [tasks(1..2), tasks(2..3), vec![last]].concat();
    let moved = a_row("task-0001", "project-b", SearchedKind::Decision);
    filled.put(&twice(moved.clone()))?;
    assert_eq!((filled.held()?.len(), filled.held_for("task-0001")?), (2, Some(moved.facts)));
    assert_eq!(found_by(&filled, "task-0001")?, as_it_should_be("project-b", SearchedKind::Decision));
    assert_eq!(numbers_in_the_database(&filled)?, [0, 1], "and the database has each once");

    let blank = without_a_vector("task-0001", "project-c", SearchedKind::Scope);
    filled.put(&twice(blank.clone()))?;
    assert_eq!((filled.held()?.len(), filled.held_for("task-0001")?), (2, Some(blank.facts)));
    assert_eq!(numbers_in_the_database(&filled)?.len(), 1, "and it has only that of the other");
    Ok(())
}

#[test]
fn a_record_without_a_vector_is_held_and_the_database_has_no_vector_of_it() -> Checked {
    let folder = MadeUpFolder::new()?;
    let Opened { mut filled, .. } = opened_in(folder.path())?;
    let blank = |project| without_a_vector("blank", project, SearchedKind::Comment);
    filled.put(&[blank("project-a"), blank("project-b")])?;
    assert_eq!(numbers_in_the_database(&filled)?, [0; 0]);
    filled.change_facts("blank", "project-c", SearchedKind::Comment)?;
    assert_eq!(filled.held()?, [blank("project-c").facts]);
    filled.take_out(&["blank"])?;
    assert_eq!(filled.held()?, []);

    // One that had a vector loses it, and gets one again.
    filled.put(&tasks(0..1))?;
    assert_eq!(numbers_in_the_database(&filled)?, [0]);
    filled.put(&[without_a_vector("task-0000", "project-a", SearchedKind::Task)])?;
    assert_eq!((numbers_in_the_database(&filled)?.len(), filled.held()?.len()), (0, 1));
    filled.put(&tasks(0..1))?;
    assert_eq!((numbers_in_the_database(&filled)?.len(), filled.held()?.len()), (1, 1));
    Ok(())
}
