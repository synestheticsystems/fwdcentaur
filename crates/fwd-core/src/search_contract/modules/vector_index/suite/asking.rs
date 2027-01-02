//! The scenarios of asking a vector index. Each prepares it before it asks, but for those that are about what may
//! be asked before that.

use super::{on_the_asked, row, steps_away, without_a_vector, Checked, LendsAsked, ELSEWHERE, HERE, NUMBERS};
use crate::search_contract::bounds::{CandidateBounds, SearchReach, SearchedKind, MOST_CANDIDATES};
use crate::search_contract::modules::embedder::Fingerprint;
use crate::search_contract::modules::vector::Vector;
use crate::search_contract::modules::vector_index::{
    FillVectorIndex, Nearest, NearestVectors, ReadBack, RecordVector, VectorIndexError, COMPARED_WHOLE_BELOW,
};
use std::collections::BTreeSet;
use std::error::Error;

const EVERY_KIND: &[SearchedKind] = &SearchedKind::ALL;
const TASKS: &[SearchedKind] = &[SearchedKind::Task];
const DECISIONS: &[SearchedKind] = &[SearchedKind::Decision];

/// The bounds of an ask in `project`, or in every project where it is none, for `kinds`.
fn bounds(project: Option<&'static str>, kinds: &'static [SearchedKind]) -> CandidateBounds<'static> {
    let reach = project.map_or(SearchReach::of(HERE).widened(), SearchReach::of);
    CandidateBounds { kinds, ..CandidateBounds::of(reach) }
}

/// The nearest to the vector at 0 steps, which is what every scenario asks for.
fn nearest(
    asks: &dyn NearestVectors,
    made_by: &Fingerprint,
    within: CandidateBounds<'_>,
    left_out: &[&str],
) -> Result<Nearest, Box<dyn Error>> {
    Ok(asks.nearest(&steps_away(0)?, made_by, within, left_out)?)
}

/// The records of a list, the nearest first, whose ranks have to run from 1 without a gap.
fn in_order(nearest: &Nearest) -> Vec<&str> {
    let ranks: Vec<u32> = nearest.candidates.iter().map(|candidate| candidate.rank).collect();
    assert_eq!(ranks, (1..).take(ranks.len()).collect::<Vec<_>>(), "the ranks run from 1 without a gap");
    nearest.candidates.iter().map(|candidate| candidate.record.as_str()).collect()
}

fn put_and_prepare(index: &mut dyn FillVectorIndex, rows: &[RecordVector]) -> Result<(), VectorIndexError> {
    index.put(rows)?;
    index.prepare()
}

/// Eight tasks of one project, `task-1` the nearest and `task-8` the farthest.
fn eight_tasks() -> Result<Vec<RecordVector>, Box<dyn Error>> {
    // Put in another order than that of their likeness.
    [5, 2, 8, 1, 7, 3, 6, 4].into_iter().map(|n| row(&format!("task-{n}"), HERE, SearchedKind::Task, 40 * n)).collect()
}

/// `count` records, the nearest first, of which every fifth is of the other project, and every third is a
/// decision where the others are tasks. By their ids they stand the other way round, so a list in the order of
/// the ids is not one in the order of their likeness.
fn many(count: usize) -> Result<Vec<RecordVector>, Box<dyn Error>> {
    let place_of = |n: usize| if n % 5 == 4 { ELSEWHERE } else { HERE };
    let kind_of = |n: usize| if n % 3 == 2 { SearchedKind::Decision } else { SearchedKind::Task };
    (0..count).map(|n| row(&format!("record-{:04}", count - n), place_of(n), kind_of(n), u16::try_from(n)?)).collect()
}

/// The same rows in an order that has nothing to do with their likeness.
fn shuffled(rows: &[RecordVector]) -> Vec<RecordVector> {
    let mut rows = rows.to_vec();
    // The ids are numbers written out, so their last figure sorts first.
    rows.sort_by_key(|row| row.facts.record.bytes().rev().collect::<Vec<_>>());
    rows
}

/// The ids of those of `rows` that are of `project`, or of any, and of one of `kinds`, in the order of the rows.
fn within<'a>(rows: &'a [RecordVector], project: Option<&str>, kinds: &[SearchedKind]) -> Vec<&'a str> {
    let is_within = |row: &&RecordVector| {
        project.is_none_or(|project| row.facts.project == project) && kinds.contains(&row.facts.kind)
    };
    rows.iter().filter(is_within).map(|row| row.facts.record.as_str()).collect()
}

/// Every reach with every choice of kinds: in one project and in all, for one kind and for all.
const EVERY_ASK: [(Option<&str>, &[SearchedKind]); 4] =
    [(Some(HERE), EVERY_KIND), (None, EVERY_KIND), (None, TASKS), (Some(HERE), TASKS)];

pub fn the_nearest_of_a_set_that_is_compared_whole_come_in_their_true_order(lends: LendsAsked<'_>) -> Checked {
    on_the_asked(lends, |made_by, index, asks| {
        let rows = many(COMPARED_WHOLE_BELOW - 1)?;
        put_and_prepare(index, &shuffled(&rows))?;
        let state = asks.state()?;
        assert_eq!((state.not_ready, &state.fingerprint), (None, made_by), "one that holds so few may be asked");
        for (project, kinds) in EVERY_ASK {
            let found = nearest(asks, made_by, bounds(project, kinds), &[])?;
            let reached = within(&rows, project, kinds);
            assert_eq!(in_order(&found), reached[..MOST_CANDIDATES as usize], "{project:?}, {kinds:?}");
            assert_eq!(found.in_reach, reached.len(), "{project:?}, {kinds:?}");
        }
        Ok(())
    })
}

pub fn a_record_without_a_vector_is_in_no_list_and_is_not_counted_in_reach(lends: LendsAsked<'_>) -> Checked {
    on_the_asked(lends, |made_by, index, asks| {
        let blank = without_a_vector("task-blank", HERE, SearchedKind::Task, 2);
        put_and_prepare(index, &[blank, row("task-a", HERE, SearchedKind::Task, 40)?])?;
        for (project, kinds) in EVERY_ASK {
            let found = nearest(asks, made_by, bounds(project, kinds), &[])?;
            assert_eq!((in_order(&found), found.in_reach), (vec!["task-a"], 1), "{project:?}, {kinds:?}");
        }
        Ok(())
    })
}

pub fn no_more_come_than_were_asked_for(lends: LendsAsked<'_>) -> Checked {
    on_the_asked(lends, |made_by, index, asks| {
        put_and_prepare(index, &eight_tasks()?)?;
        for (at_most, expected) in [(1, &["task-1"][..]), (3, &["task-1", "task-2", "task-3"])] {
            let within = CandidateBounds { at_most, ..bounds(Some(HERE), EVERY_KIND) };
            let found = nearest(asks, made_by, within, &[])?;
            assert_eq!(in_order(&found), expected);
            assert_eq!(found.in_reach, 8, "those that had no room in the list are in reach all the same");
        }
        Ok(())
    })
}

pub fn what_is_left_out_does_not_come_and_the_ranks_have_no_gap(lends: LendsAsked<'_>) -> Checked {
    on_the_asked(lends, |made_by, index, asks| {
        let mut rows = eight_tasks()?;
        rows.push(row("task-elsewhere", ELSEWHERE, SearchedKind::Task, 20)?);
        rows.push(without_a_vector("task-blank", HERE, SearchedKind::Task, 2));
        put_and_prepare(index, &rows)?;
        // None of these is in reach here, so an ask that leaves them out is the ask that leaves nothing out.
        let not_in_reach = ["not-held", "task-elsewhere", "task-blank"];
        let left_out = [&not_in_reach[..], &["task-1", "task-3"]].concat();
        for at_most in [3, MOST_CANDIDATES] {
            let within = CandidateBounds { at_most, ..bounds(Some(HERE), TASKS) };
            let whole = nearest(asks, made_by, within, &[])?;
            assert_eq!(nearest(asks, made_by, within, &not_in_reach)?, whole);

            let found = nearest(asks, made_by, within, &left_out)?;
            assert_eq!(found.in_reach, 6, "less by the two that are in reach");
            let (came, all) = (in_order(&found), ["task-2", "task-4", "task-5", "task-6", "task-7", "task-8"]);
            assert!(all.starts_with(&came), "none that is left out comes, and the others keep their order: {came:?}");
            // An index may leave them out of what it has found, and look for no others in their place. Then those
            // that it had found beside them have come.
            let left_of_the_whole = in_order(&whole).into_iter().filter(|record| !left_out.contains(record)).count();
            let as_many_as_may = left_of_the_whole..=at_most as usize;
            assert!(as_many_as_may.contains(&came.len()), "{came:?}, where {as_many_as_may:?} may come");
        }
        Ok(())
    })
}

pub fn a_change_of_facts_moves_a_record_into_reach_and_out_of_it_at_once(lends: LendsAsked<'_>) -> Checked {
    on_the_asked(lends, |made_by, index, asks| {
        put_and_prepare(
            index,
            &[
                row("moves", HERE, SearchedKind::Task, 40)?,
                row("task-here", HERE, SearchedKind::Task, 80)?,
                row("decision-elsewhere", ELSEWHERE, SearchedKind::Decision, 120)?,
            ],
        )?;
        index.change_facts("moves", ELSEWHERE, SearchedKind::Decision)?;
        assert_eq!(asks.state()?.not_ready, None, "it could be asked before, so it can be after");
        for (project, kinds, expected) in [
            (Some(ELSEWHERE), EVERY_KIND, &["moves", "decision-elsewhere"][..]),
            (Some(HERE), EVERY_KIND, &["task-here"]),
            (None, DECISIONS, &["moves", "decision-elsewhere"]),
            (None, TASKS, &["task-here"]),
            (Some(ELSEWHERE), DECISIONS, &["moves", "decision-elsewhere"]),
            (Some(HERE), TASKS, &["task-here"]),
        ] {
            let found = nearest(asks, made_by, bounds(project, kinds), &[])?;
            assert_eq!(in_order(&found), expected, "{project:?}, {kinds:?}");
            assert_eq!(found.in_reach, expected.len(), "{project:?}, {kinds:?}");
        }
        Ok(())
    })
}

pub fn what_is_taken_out_is_found_no_more_at_once(lends: LendsAsked<'_>) -> Checked {
    on_the_asked(lends, |made_by, index, asks| {
        put_and_prepare(index, &eight_tasks()?)?;
        index.take_out(&["task-1", "task-4"])?;
        assert_eq!(asks.state()?.not_ready, None, "it could be asked before, so it can be after");
        let found = nearest(asks, made_by, bounds(Some(HERE), EVERY_KIND), &[])?;
        assert_eq!(in_order(&found), ["task-2", "task-3", "task-5", "task-6", "task-7", "task-8"]);
        assert_eq!(found.in_reach, 6);
        assert_eq!(asks.vector_of("task-1", made_by)?, None);
        assert!(asks.vector_of("task-2", made_by)?.is_some());
        Ok(())
    })
}

pub fn a_record_that_is_put_again_is_found_once_and_by_its_new_vector(lends: LendsAsked<'_>) -> Checked {
    on_the_asked(lends, |made_by, index, asks| {
        put_and_prepare(index, &eight_tasks()?)?;
        // The nearest goes behind the fourth.
        put_and_prepare(index, &[row("task-1", HERE, SearchedKind::Task, 180)?])?;
        let found = nearest(asks, made_by, bounds(Some(HERE), EVERY_KIND), &[])?;
        let expected = ["task-2", "task-3", "task-4", "task-1", "task-5", "task-6", "task-7", "task-8"];
        assert_eq!(in_order(&found), expected);
        assert_eq!(found.in_reach, 8);
        Ok(())
    })
}

pub fn the_vectors_of_another_model_are_not_compared_with_its_own(lends: LendsAsked<'_>) -> Checked {
    on_the_asked(lends, |made_by, index, asks| {
        put_and_prepare(index, &eight_tasks()?)?;
        for another in [
            Fingerprint { model: "another".to_owned(), ..made_by.clone() },
            Fingerprint { revision: "2".to_owned(), ..made_by.clone() },
            Fingerprint { recipe: made_by.recipe + 1, ..made_by.clone() },
        ] {
            let refused = asks.nearest(&steps_away(0)?, &another, bounds(Some(HERE), EVERY_KIND), &[]).map(|_| ());
            let read_back = asks.read_back(&["task-1"], &another).map(|_| ());
            for refused in [refused, asks.vector_of("task-1", &another).map(|_| ()), read_back] {
                match refused {
                    Err(VectorIndexError::AnotherModels { held, asked }) => {
                        assert_eq!((&*held, &*asked), (made_by, &another));
                    }
                    other => panic!("an ask by the vectors of {another} came to {other:?}"),
                }
            }
        }
        Ok(())
    })
}

pub fn the_vector_of_a_record_is_the_one_that_was_put(lends: LendsAsked<'_>) -> Checked {
    on_the_asked(lends, |made_by, index, asks| {
        let blank = without_a_vector("task-blank", HERE, SearchedKind::Task, 2);
        let rows = [row("task-a", HERE, SearchedKind::Task, 40)?, row("task-b", ELSEWHERE, SearchedKind::Task, 400)?];
        put_and_prepare(index, &[&rows[..], &[blank]].concat())?;
        for RecordVector { facts, vector } in &rows {
            let put = vector.as_ref().ok_or("both were put with a vector")?;
            let held = asks.vector_of(&facts.record, made_by)?.ok_or("both are held with a vector")?;
            assert_eq!(held.numbers().len(), NUMBERS);
            // A database may bring the numbers to length one again, so their last figures may differ.
            let likeness = held.likeness(put);
            assert!((likeness - 1.0).abs() < 1e-4, "{} is held with a likeness of {likeness}", facts.record);
        }
        assert_eq!(asks.vector_of("task-blank", made_by)?, None);
        assert_eq!(asks.vector_of("not-held", made_by)?, None);
        Ok(())
    })
}

pub fn the_numbers_that_are_read_back_are_those_that_were_put_to_the_last_bit(lends: LendsAsked<'_>) -> Checked {
    on_the_asked(lends, |made_by, index, asks| {
        let mut rows = many(300)?;
        // Some of its numbers are -0, which an index can lose though every likeness stays the same.
        rows[7].vector = Vector::of(vec![3.0, -0.0, 4.0, 0.0, -0.0, 0.0, -0.0, 0.0])?;
        rows.push(without_a_vector("task-blank", HERE, SearchedKind::Task, 2));
        index.put(&rows)?;
        // Not in the order in which they were put, one of them twice, and with one that is not held among them.
        let (first, second) = (&rows[7], &rows[250]);
        let asked = [second, first, rows.last().ok_or("some were put")?, second].map(|row| row.facts.record.as_str());
        let asked = [&asked[..], &["not-held"]].concat();
        let numbers = |row: &RecordVector| {
            row.vector.as_ref().map_or(ReadBack::NotHeld, |vector| ReadBack::Numbers(vector.numbers().to_vec()))
        };
        let put = [numbers(second), numbers(first), ReadBack::NotHeld, numbers(second), ReadBack::NotHeld];
        assert_eq!(asks.read_back(&asked, made_by)?, put, "before it is prepared");
        index.prepare()?;
        assert_eq!(asks.read_back(&asked, made_by)?, put, "and after it");
        assert_eq!(asks.read_back(&[], made_by)?, []);

        let of_all: Vec<&str> = rows.iter().map(|row| row.facts.record.as_str()).collect();
        let put: Vec<ReadBack> = rows.iter().map(numbers).collect();
        assert!(asks.read_back(&of_all, made_by)? == put, "each of a long list");
        index.take_out(&[asked[0]])?;
        assert_eq!(asks.read_back(&asked[..1], made_by)?, [ReadBack::NotHeld]);
        Ok(())
    })
}

pub fn what_was_just_put_is_found_or_its_state_and_an_ask_give_one_reason_why_not(lends: LendsAsked<'_>) -> Checked {
    on_the_asked(lends, |made_by, index, asks| {
        // The first is put into one that was never prepared, and the second into one that could be asked.
        for (record, steps, found_then) in [("task-a", 80, &["task-a"][..]), ("task-b", 40, &["task-b", "task-a"])] {
            index.put(&[row(record, HERE, SearchedKind::Task, steps)?])?;
            let found = asks.nearest(&steps_away(0)?, made_by, bounds(Some(HERE), EVERY_KIND), &[]);
            match (asks.state()?.not_ready, found) {
                (None, Ok(found)) => assert_eq!(in_order(&found), found_then),
                (Some(why), Err(VectorIndexError::NotReady(said))) => assert_eq!(said, why),
                (not_ready, found) => panic!("its state gives {not_ready:?} and an ask comes to {found:?}"),
            }
            index.prepare()?;
            assert_eq!(in_order(&nearest(asks, made_by, bounds(Some(HERE), EVERY_KIND), &[])?), found_then);
        }
        Ok(())
    })
}

pub fn of_a_large_set_every_candidate_is_within_the_bounds_and_the_set_is_counted_exactly(
    lends: LendsAsked<'_>,
) -> Checked {
    on_the_asked(lends, |made_by, index, asks| {
        let rows = many(700)?;
        assert!(within(&rows, Some(HERE), TASKS).len() > COMPARED_WHOLE_BELOW, "or no set here is a large one");
        put_and_prepare(index, &shuffled(&rows))?;
        assert_eq!(asks.state()?.not_ready, None);
        // A task and a decision of this project, a task of the other, and one that is not held.
        let [task, decision, elsewhere] = [0, 2, 4].map(|n| rows[n].facts.record.as_str());
        let some = [task, decision, elsewhere, "not-held"];
        for (project, kinds) in EVERY_ASK {
            for left_out in [&[][..], &some] {
                let may_come: BTreeSet<&str> =
                    within(&rows, project, kinds).into_iter().filter(|record| !left_out.contains(record)).collect();
                let found = nearest(asks, made_by, bounds(project, kinds), left_out)?;
                assert_eq!(found.in_reach, may_come.len(), "{project:?}, {kinds:?}, without {left_out:?}");
                let came = in_order(&found);
                assert!(came.len() <= MOST_CANDIDATES as usize, "{} came", came.len());
                assert!(!came.is_empty() || !left_out.is_empty(), "something is near in {project:?}, {kinds:?}");
                let once: BTreeSet<&str> = came.iter().copied().collect();
                assert_eq!(once.len(), came.len(), "each is listed once: {came:?}");
                assert!(once.is_subset(&may_come), "{project:?}, {kinds:?}, without {left_out:?}: {came:?}");
            }
        }
        Ok(())
    })
}
