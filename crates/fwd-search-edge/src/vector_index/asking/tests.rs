use super::*;
use crate::database::settings::{WALK_FOR_EVERY_KIND, WALK_FOR_SOME_KINDS};
use crate::database::store::Point;
use crate::made_up::{a_row_at, a_vector, bounds, made_by, opened_in, tasks, MadeUpFolder, NUMBERS};
use crate::opening::{open_anew, Opened};
use crate::vector_index::question::{How, Question};
use fwd_core::search_contract::bounds::SearchedKind;
use fwd_core::search_contract::modules::vector_index::{FillVectorIndex, RecordVector};
use std::collections::HashSet;
use std::error::Error;
use SearchedKind::{Comment, Decision, Task};

#[cfg(debug_assertions)]
mod faults;
mod read_back;
mod waiting;
mod walked;

type Checked = Result<(), Box<dyn Error>>;

const HERE: &str = "project-a";
const ELSEWHERE: &str = "project-b";
const EVERY_KIND: &[SearchedKind] = &SearchedKind::ALL;

mod suite {
    use super::*;

    /// Lends an index in a folder of its own, for each scenario that every vector index runs.
    fn lent(made_by: &Fingerprint, scenario: &mut dyn FnMut(&mut dyn FillVectorIndex, &dyn NearestVectors)) {
        let folder = MadeUpFolder::new().expect("a temporary folder");
        let Opened { mut filled, asked } = open_anew(folder.path(), made_by).expect("an index in an empty folder");
        scenario(&mut filled, &asked);
    }

    fwd_core::vector_index_suite!(asking: lent);
}

/// The vector that every test here asks for: that of place 0.
fn the_query() -> Vector {
    a_vector(NUMBERS, 0).expect("it has numbers")
}

fn nearest(asked: &AskedIndex, within: CandidateBounds<'_>, left_out: &[&str]) -> Result<Nearest, VectorIndexError> {
    asked.nearest(&the_query(), &made_by(), within, left_out)
}

/// The records of a list, the nearest first, whose ranks have to run from 1 without a gap.
fn in_order(nearest: &Nearest) -> Vec<&str> {
    assert!((1..).zip(&nearest.candidates).all(|(rank, candidate)| candidate.rank == rank), "{nearest:?}");
    nearest.candidates.iter().map(|candidate| candidate.record.as_str()).collect()
}

/// How the index would ask for the nearest within `bounds`.
fn asked_how(asked: &AskedIndex, within: CandidateBounds<'_>) -> Result<Option<How>, VectorIndexError> {
    let kept = asked.index.read()?;
    let (_, held) = kept.open()?;
    Ok(InReach::of(held, &within, &[]).question.map(|question| question.how))
}

/// `count` records of a project and a kind, the first at place 1 and each next one farther away.
fn rows_of(project: &str, kind: SearchedKind, count: usize) -> Vec<RecordVector> {
    (1..=count).map(|place| a_row_at(place, &format!("{}-{place}-of-{project}", kind.word()), project, kind)).collect()
}

#[test]
fn a_record_whose_facts_changed_is_found_by_the_new_ones_and_no_more_by_the_old() -> Checked {
    for (others, how) in [(10, How::ComparedWhole), (300, How::Walked(WALK_FOR_SOME_KINDS))] {
        let folder = MadeUpFolder::new()?;
        let Opened { mut filled, asked } = opened_in(folder.path())?;
        filled.put(&[rows_of(HERE, Task, others), rows_of(ELSEWHERE, Decision, others)].concat())?;
        filled.prepare()?;
        // It is put last, so that it waits and every search in reach of it compares with it.
        filled.put(&[a_row_at(0, "moves", HERE, Task)])?;
        let (old, new) = (bounds(Some(HERE), &[Task]), bounds(Some(ELSEWHERE), &[Decision]));
        for within in [old, new] {
            assert_eq!(asked_how(&asked, within)?, Some(how));
        }
        assert_eq!(in_order(&nearest(&asked, old, &[])?).first(), Some(&"moves"));
        assert!(!in_order(&nearest(&asked, new, &[])?).contains(&"moves"));

        filled.change_facts("moves", ELSEWHERE, Decision)?;
        for is_prepared in [false, true] {
            if is_prepared {
                filled.prepare()?;
            }
            let (by_the_old, by_the_new) = (nearest(&asked, old, &[])?, nearest(&asked, new, &[])?);
            assert!(!in_order(&by_the_old).contains(&"moves"), "among {others} others");
            assert_eq!(in_order(&by_the_new).first(), Some(&"moves"), "among {others} others");
            assert_eq!((by_the_old.in_reach, by_the_new.in_reach), (others, others + 1));
        }
    }
    Ok(())
}

#[test]
fn an_ask_for_several_kinds_within_a_project_finds_each_of_them_and_no_other() -> Checked {
    for (decisions, how) in [(155, How::ComparedWhole), (156, How::Walked(WALK_FOR_SOME_KINDS))] {
        let folder = MadeUpFolder::new()?;
        let Opened { mut filled, asked } = opened_in(folder.path())?;
        // Of each project and kind one record stands at each place, so those that are not asked for are as near.
        let rows = [
            rows_of(HERE, Task, 100),
            rows_of(HERE, Decision, decisions),
            rows_of(HERE, Comment, 100),
            rows_of(ELSEWHERE, Task, 100),
        ];
        filled.put(&rows.concat())?;
        filled.prepare()?;
        let both = bounds(Some(HERE), &[Task, Decision]);
        assert_eq!(asked_how(&asked, both)?, Some(how));
        let found = nearest(&asked, both, &[])?;
        assert_eq!(found.in_reach, 100 + decisions);
        let of = |kind: SearchedKind| {
            let is_of_the_kind = |record: &&str| record.starts_with(kind.word()) && record.ends_with(HERE);
            in_order(&found).into_iter().filter(is_of_the_kind).count()
        };
        let (tasks, of_the_decisions) = (of(Task), of(Decision));
        assert!(tasks > 0 && of_the_decisions > 0, "{found:?}");
        assert_eq!(tasks + of_the_decisions, found.candidates.len(), "{found:?}");
    }
    Ok(())
}

#[test]
fn a_point_that_stands_in_the_database_and_in_no_list_of_what_is_held_is_a_failure_of_the_ask() -> Checked {
    let folder = MadeUpFolder::new()?;
    let Opened { mut filled, asked } = opened_in(folder.path())?;
    let rows = tasks(0..3);
    filled.put(&rows[..2])?;
    let unknown = Point { number: 7, facts: &rows[2].facts, vector: rows[2].vector.as_ref().ok_or("it has one")? };
    asked.index.ask(|store, _| Ok(store.put(&[unknown])?))?;
    let failed = nearest(&asked, bounds(None, EVERY_KIND), &[]);
    let Err(VectorIndexError::Failed { what, cause: Some(cause) }) = failed else {
        return Err(format!("it came to {failed:?}").into());
    };
    assert_eq!(what, "the vector index could not be searched");
    assert_eq!(cause.to_string(), "it found a point whose record is not held");
    Ok(())
}

/// Only the search for the nearest waits for a graph.
#[test]
fn a_records_vector_is_given_while_the_index_is_being_made() -> Checked {
    let folder = MadeUpFolder::new()?;
    let Opened { mut filled, asked } = opened_in(folder.path())?;
    let rows = tasks(0..256);
    filled.put(&rows)?;
    let refused = nearest(&asked, bounds(None, EVERY_KIND), &[]);
    let Err(VectorIndexError::NotReady(why)) = refused else { return Err("it was asked with no graph".into()) };
    assert_eq!(asked.state()?.not_ready, Some(why));
    let held = asked.vector_of("task-0007", &made_by())?.ok_or("it is held with a vector")?;
    let put = rows[7].vector.as_ref().ok_or("it was put with a vector")?;
    assert!((held.likeness(put) - 1.0).abs() < 1e-4);
    Ok(())
}
