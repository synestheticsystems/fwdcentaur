//! The scenarios of filling a vector index. Each reads what it holds by `held` and `held_for` alone, so what
//! only keeps vectors runs them too.

use super::{held, on_the_filled, row, without_a_vector, Checked, LendsFilled, ELSEWHERE, HERE};
use crate::search_contract::bounds::SearchedKind;
use crate::search_contract::modules::vector_index::{RecordVector, VectorFacts};

fn facts(rows: &[RecordVector]) -> Vec<VectorFacts> {
    rows.iter().map(|row| row.facts.clone()).collect()
}

/// Three records of two projects and three kinds, by id, the last of which has no vector.
fn three() -> Result<[RecordVector; 3], Box<dyn std::error::Error>> {
    Ok([
        row("decision-b", ELSEWHERE, SearchedKind::Decision, 2)?,
        row("task-a", HERE, SearchedKind::Task, 1)?,
        without_a_vector("task-blank", HERE, SearchedKind::Comment, 3),
    ])
}

pub fn a_new_one_holds_nothing_and_says_whose_vectors_it_is_for(lends: LendsFilled<'_>) -> Checked {
    on_the_filled(lends, |made_by, index| {
        assert_eq!(index.fingerprint(), made_by);
        assert_eq!(index.held()?, []);
        assert_eq!(index.held_for("task-a")?, None);
        Ok(())
    })
}

pub fn what_is_put_is_held_with_its_facts_whether_or_not_it_has_a_vector(lends: LendsFilled<'_>) -> Checked {
    on_the_filled(lends, |_, index| {
        let rows = three()?;
        index.put(&rows)?;
        assert_eq!(held(index)?, facts(&rows), "one row for a record");
        for RecordVector { facts, .. } in &rows {
            assert_eq!(index.held_for(&facts.record)?.as_ref(), Some(facts));
        }
        assert_eq!(index.held_for("not-held")?, None);
        Ok(())
    })
}

pub fn a_record_that_is_put_again_is_held_once_as_it_was_put_last(lends: LendsFilled<'_>) -> Checked {
    on_the_filled(lends, |_, index| {
        let mut rows = three()?;
        index.put(&rows)?;
        // One goes from having a vector to having none, and one the other way.
        rows[1] = without_a_vector("task-a", ELSEWHERE, SearchedKind::Question, 11);
        rows[2] = row("task-blank", ELSEWHERE, SearchedKind::Intention, 13)?;
        index.put(&rows[1..])?;
        assert_eq!(held(index)?, facts(&rows), "and what was not put again is held as it was");
        for RecordVector { facts, .. } in &rows {
            assert_eq!(index.held_for(&facts.record)?.as_ref(), Some(facts));
        }
        Ok(())
    })
}

pub fn a_change_of_facts_leaves_the_hash_and_does_nothing_for_a_record_that_is_not_held(
    lends: LendsFilled<'_>,
) -> Checked {
    on_the_filled(lends, |_, index| {
        let rows = three()?;
        index.put(&rows)?;
        index.change_facts("task-a", ELSEWHERE, SearchedKind::Scope)?;
        index.change_facts("task-blank", ELSEWHERE, SearchedKind::Comment)?;
        index.change_facts("not-held", HERE, SearchedKind::Task)?;
        let mut changed = facts(&rows);
        (changed[1].project, changed[1].kind) = (ELSEWHERE.to_owned(), SearchedKind::Scope);
        changed[2].project = ELSEWHERE.to_owned();
        assert_eq!(held(index)?, changed);
        assert_eq!(index.held_for("task-a")?.as_ref(), Some(&changed[1]));
        assert_eq!(index.held_for("not-held")?, None);
        Ok(())
    })
}

pub fn what_is_taken_out_is_held_no_more_and_a_record_that_is_not_held_is_passed_over(
    lends: LendsFilled<'_>,
) -> Checked {
    on_the_filled(lends, |_, index| {
        let rows = three()?;
        index.put(&rows)?;
        index.take_out(&[])?;
        assert_eq!(held(index)?, facts(&rows), "an empty list takes nothing out");
        index.take_out(&["not-held", "task-a", "task-blank"])?;
        assert_eq!(held(index)?, facts(&rows[..1]));
        assert_eq!(index.held_for("task-a")?, None);
        index.take_out(&["task-a"])?;
        assert_eq!(held(index)?, facts(&rows[..1]), "one that was taken out is not held any more than another");
        Ok(())
    })
}

pub fn a_long_list_is_put_in_one_call_and_taken_out_in_one_call(lends: LendsFilled<'_>) -> Checked {
    on_the_filled(lends, |_, index| {
        let stays = row("a-task", HERE, SearchedKind::Task, 0)?;
        index.put(std::slice::from_ref(&stays))?;
        let long = (0..2_000_u16)
            .map(|number| row(&format!("task-{number:04}"), HERE, SearchedKind::Task, number % 1_000))
            .collect::<Result<Vec<_>, _>>()?;
        index.put(&long)?;
        let mut all = facts(std::slice::from_ref(&stays));
        all.extend(facts(&long));
        // Compared by whether they are the same, since two lists of this length say nothing when printed.
        assert!(held(index)? == all, "the whole list is held, and what was there before it");
        index.take_out(&long.iter().map(|row| row.facts.record.as_str()).collect::<Vec<_>>())?;
        assert_eq!(held(index)?, [stays.facts]);
        Ok(())
    })
}

pub fn it_may_be_prepared_while_it_is_empty_and_again_with_nothing_written_between(lends: LendsFilled<'_>) -> Checked {
    on_the_filled(lends, |_, index| {
        index.prepare()?;
        index.prepare()?;
        assert_eq!(index.held()?, []);
        let rows = three()?;
        index.put(&rows)?;
        index.prepare()?;
        index.prepare()?;
        assert_eq!(held(index)?, facts(&rows), "and that changes nothing of what it holds");
        Ok(())
    })
}
