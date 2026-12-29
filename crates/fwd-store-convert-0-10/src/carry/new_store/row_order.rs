//! The order that the records have in the old store's tables, as one order for all of them.
//!
//! Ankurah's engine writes a record's row in the table of each of its components anew at every write of the
//! record, so a table is in the order of its records' last writes, and a selection from it gives them in that
//! order. The events do not tell it: those of one transaction were written in the order of their ids. It is
//! read from the tables, and a new store has it once its records are written again in the order given here.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};

use crate::carry::c8df01cc::shapes::{Id32, ModelId};
use crate::carry::c8df01cc::survey::{Record, Survey};
use crate::carry::translation::Translation;

#[derive(Debug, Default)]
pub struct RowOrder {
    /// Every carried record, by its place in [`Translation::records`].
    pub records: Vec<usize>,
    pub contradicted: Vec<Contradicted>,
}

/// A record that was placed by its last event while others still stood before it in some of its tables, since no
/// record that was left was the first in each of its own.
#[derive(Debug, PartialEq, Eq)]
pub struct Contradicted {
    pub record: Id32,
    /// The components in whose tables it is.
    pub tables: Vec<ModelId>,
    /// Those of them in whose tables a record stands before it that is placed after it.
    pub left: Vec<ModelId>,
}

impl RowOrder {
    pub fn of(survey: &Survey, translation: &Translation) -> Self {
        let records = &translation.records;
        let places: HashMap<Id32, usize> = records.iter().enumerate().map(|(nth, record)| (record.old, nth)).collect();
        let tables = survey.tables.iter();
        let tables: Vec<Vec<usize>> =
            tables.map(|table| table.rows.iter().filter_map(|id| places.get(id).copied()).collect()).collect();
        let last_event = |record: &Record| record.events.iter().map(|event| event.row).max();
        let last_events: Vec<_> =
            records.iter().map(|record| survey.record(&record.old).and_then(last_event)).collect();

        let InOneOrder { order, contradicted } = in_one_order(&tables, &last_events);
        let components = |tables: Vec<usize>| tables.into_iter().map(|table| survey.tables[table].component).collect();
        let contradicted = contradicted.into_iter().map(|(nth, tables, left)| Contradicted {
            record: records[nth].old,
            tables: components(tables),
            left: components(left),
        });
        Self { records: order, contradicted: contradicted.collect() }
    }
}

#[derive(Debug, PartialEq, Eq)]
struct InOneOrder {
    order: Vec<usize>,
    /// Each with its tables, and with those of them that had another before it when it was placed.
    contradicted: Vec<(usize, Vec<usize>, Vec<usize>)>,
}

/// The numbers below the length of `last_written` in one order that is also that of each of `tables`. Of
/// several that can go next the one that was `last_written` first goes, and where the tables contradict each
/// other, so that none can, that one of all that are left.
fn in_one_order<T: Ord + Copy>(tables: &[Vec<usize>], last_written: &[T]) -> InOneOrder {
    let mut tables_of = vec![Vec::new(); last_written.len()];
    for (table, rows) in tables.iter().enumerate() {
        rows.iter().for_each(|one| tables_of[*one].push(table));
    }
    // One can go next once it is the first that is left in each of its tables.
    let mut waits_in: Vec<usize> = tables_of.iter().map(Vec::len).collect();
    let mut first_left = vec![0; tables.len()];
    let mut free = BinaryHeap::new();
    let mut is_first = |one: usize, free: &mut BinaryHeap<_>| {
        waits_in[one] -= 1;
        if waits_in[one] == 0 {
            free.push(Reverse((last_written[one], one)));
        }
    };
    free.extend(
        (0..last_written.len()).filter(|one| tables_of[*one].is_empty()).map(|one| Reverse((last_written[one], one))),
    );
    tables.iter().filter_map(|rows| rows.first()).for_each(|one| is_first(*one, &mut free));

    let mut by_last_written: Vec<usize> = (0..last_written.len()).collect();
    by_last_written.sort_by_key(|one| last_written[*one]);
    let mut by_last_written = by_last_written.into_iter();
    let mut placed = vec![false; last_written.len()];
    let (mut order, mut contradicted) = (Vec::with_capacity(last_written.len()), Vec::new());
    while order.len() < last_written.len() {
        let next = match free.pop() {
            Some(Reverse((_, next))) => next,
            None => {
                let next = by_last_written.find(|one| !placed[*one]).expect("one that is left");
                let not_first = |table: &usize| tables[*table][first_left[*table]] != next;
                let left = tables_of[next].iter().copied().filter(not_first).collect();
                contradicted.push((next, tables_of[next].clone(), left));
                next
            }
        };
        placed[next] = true;
        order.push(next);
        for table in &tables_of[next] {
            let (rows, first) = (&tables[*table], &mut first_left[*table]);
            if rows[*first] == next {
                // Those that were placed before their turn are not waited for.
                *first += rows[*first..].iter().take_while(|one| placed[**one]).count();
                rows.get(*first).into_iter().for_each(|one| is_first(*one, &mut free));
            }
        }
    }
    InOneOrder { order, contradicted }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(tables: &[&[usize]], last_written: &[i32]) -> InOneOrder {
        in_one_order(&tables.iter().map(|rows| rows.to_vec()).collect::<Vec<_>>(), last_written)
    }

    #[test]
    fn an_order_agrees_with_every_table_and_goes_by_the_last_write_where_they_leave_it_open() {
        assert_eq!(
            of(&[&[3, 0], &[0, 4]], &[0, 2, 1, 9, 8]),
            InOneOrder { order: vec![2, 1, 3, 0, 4], contradicted: vec![] }
        );
    }

    #[test]
    fn one_that_two_tables_contradict_each_other_on_is_placed_by_its_last_write_and_told_with_the_table_it_leaves() {
        // 0 before 1, and 1 before 0. The last write of 1 is the earlier one.
        assert_eq!(
            of(&[&[0, 1], &[1, 0]], &[6, 5]),
            InOneOrder { order: vec![1, 0], contradicted: vec![(1, vec![0, 1], vec![0])] }
        );
    }

    #[test]
    fn those_after_one_that_was_placed_before_its_turn_still_wait_for_those_before_it() {
        // 1 is placed first, against the first table alone, and 2 must not come before 0 for that.
        assert_eq!(
            of(&[&[0, 1, 2], &[1, 0]], &[7, 5, 6]),
            InOneOrder { order: vec![1, 0, 2], contradicted: vec![(1, vec![0, 1], vec![0])] }
        );
    }
}
