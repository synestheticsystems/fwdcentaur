//! The order of the rows in the table that an engine keeps for a component. No read of fwd's promises an
//! order, but one that asks for none gets the table's, so carrying a store over keeps it. A row out of its
//! place loses nothing: it is counted and listed, and fails nothing.

use std::collections::{BTreeMap, HashMap};

use super::pairing::Pairing;
use crate::definitions::Translation;
use crate::store::{Id, Store};

/// The rows of one component's table that have partners, held against the old table's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableOrder {
    pub component: String,
    pub rows: usize,
    /// The fewest rows that would have to move for the partners to stand in the old order, by their old and
    /// new ids.
    pub out_of_place: Vec<(Id, Id)>,
}

/// Compares the tables that a component has in both stores, found through each engine's own map. A table
/// that is missing, or that lacks a row, is found where the new store is looked at by itself.
pub fn compare(old: &Store, new: &Store, pairing: &Pairing, translation: &Translation<'_>) -> Vec<TableOrder> {
    let olds: HashMap<Id, Id> = pairing.records.iter().map(|(old, new)| (*new, *old)).collect();
    let mut orders = Vec::new();
    for (component, table) in &old.tables {
        let Some(new_table) = translation.component(*component).and_then(|component| new.tables.get(&component)) else {
            continue;
        };
        let place_of: HashMap<Id, usize> = table.ids.iter().enumerate().map(|(place, id)| (*id, place)).collect();
        // The rows of the new table that have a partner in the old one, each with the partner's place.
        let partners = new_table.ids.iter().filter_map(|new| Some((*olds.get(new)?, *new)));
        let rows: Vec<(usize, (Id, Id))> =
            partners.filter_map(|(old, new)| Some((*place_of.get(&old)?, (old, new)))).collect();
        let places: Vec<usize> = rows.iter().map(|(place, _)| *place).collect();
        let kept = longest_rising_run(&places);
        let mut out_of_place: BTreeMap<usize, (Id, Id)> = rows.iter().copied().collect();
        for at in kept {
            out_of_place.remove(&rows[at].0);
        }
        orders.push(TableOrder {
            component: old.catalog.name_of_component(*component),
            rows: rows.len(),
            out_of_place: out_of_place.into_values().collect(),
        });
    }
    orders
}

/// Where the elements of a longest strictly rising subsequence of `numbers` stand.
fn longest_rising_run(numbers: &[usize]) -> Vec<usize> {
    // For each length, where the subsequence of that length with the smallest last number ends.
    let mut ends: Vec<usize> = Vec::new();
    let mut before: Vec<Option<usize>> = Vec::with_capacity(numbers.len());
    for (at, number) in numbers.iter().enumerate() {
        let length = ends.partition_point(|end| numbers[*end] < *number);
        before.push(length.checked_sub(1).map(|shorter| ends[shorter]));
        if length == ends.len() {
            ends.push(at);
        } else {
            ends[length] = at;
        }
    }
    let mut run: Vec<usize> = std::iter::successors(ends.last().copied(), |at| before[*at]).collect();
    run.reverse();
    run
}

#[cfg(test)]
mod tests;
