//! The definitions that the Commons had minted at an earlier commit, with what each is called at the commit fwd
//! is pinned to now. A minted definition has one id in every store, and that id changes with the stored format,
//! so nothing in an old store says what the new one is: a table does. [`TABLE`] is the one for the commit fwd was
//! pinned to before. It was made by comparing the two commits' mints, holds for these two commits and no others,
//! and is not edited by hand. A store that was written at a third commit needs a table of its own.

use ankurah::EntityId;

use crate::carry::c8df01cc::shapes::Id32;

/// Tab-separated, with a header.
pub const TABLE: &str = include_str!("definitions.tsv");

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub old: Id32,
    pub of: Sort,
    /// The old label of the component, or of the one that the property or the declaration is of.
    pub label: String,
    /// The name of the component, the property or the kind of edge.
    pub name: String,
    /// None where the definition was dropped.
    pub new: Option<EntityId>,
    pub road: Road,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Sort {
    Component,
    Property,
    /// That a component declares a property.
    Declaration,
    /// A record of the component `graph.edge_kind`, which the Commons minted along with it.
    EdgeKind,
}

/// How the definition came to its new id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Road {
    /// The new mint has one of the same label and name.
    LabelAndName,
    /// The new mint has it under another label.
    AnotherLabelAndName,
    /// The property is another component's now.
    Moved,
    /// The new mint has none for it.
    Dropped,
}

/// Every line of `table`. That one is missing is not seen here, nor by [`Minted::of_lines`](super::Minted::of_lines):
/// [`known`](crate::fwd::former::known::known), [`Kinds::of`](crate::fwd::former::kinds::Kinds::of) and
/// [`plan`](crate::fwd::plan::plan) each say which lines they look up without asking whether they are there.
///
/// # Panics
/// Where a line of `table` is not of the form that [`TABLE`] has. A test here reads every line of [`TABLE`]. None
/// can read a table that is kept elsewhere, so whoever brings one needs such a test.
pub fn lines(table: &str) -> Vec<Line> {
    table.lines().skip(1).map(|text| line(text).unwrap_or_else(|| panic!("no line of the table: {text:?}"))).collect()
}

fn line(text: &str) -> Option<Line> {
    let columns: Vec<&str> = text.split('\t').collect();
    let [old, of, label, name, new, road] = columns.as_slice() else { return None };
    let of = match *of {
        "component" => Sort::Component,
        "property" => Sort::Property,
        "declaration" => Sort::Declaration,
        "edge kind" => Sort::EdgeKind,
        _ => return None,
    };
    let road = match *road {
        "label and name" => Road::LabelAndName,
        "another label and name" => Road::AnotherLabelAndName,
        "moved" => Road::Moved,
        "dropped" => Road::Dropped,
        _ => return None,
    };
    let new = match *new {
        "" => None,
        id => Some(EntityId::from_base64(id).ok()?),
    };
    // One that was dropped has no new id, and every other has one.
    if new.is_none() != (road == Road::Dropped) {
        return None;
    }
    let (old, label, name) = (Id32::from_base64(old).ok()?, label.to_string(), name.to_string());
    Some(Line { old, of, label, name, new, road })
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use sha2::{Digest, Sha256};

    use super::*;

    #[test]
    fn the_table_is_the_one_that_was_made_from_the_two_mints() {
        let sum: String = Sha256::digest(TABLE).iter().map(|byte| format!("{byte:02x}")).collect();
        assert_eq!(sum, "76015263db7c88de3cebca9bda8d309e609769d0134006d5105e8a8d1b2509fc");
    }

    #[test]
    fn every_line_of_the_table_is_read_with_its_sort_and_its_road() {
        let lines = lines(TABLE);
        let mut counts: BTreeMap<(Road, Sort), usize> = BTreeMap::new();
        for line in &lines {
            *counts.entry((line.road, line.of)).or_default() += 1;
        }
        let expected = [
            ((Road::LabelAndName, Sort::Component), 32),
            ((Road::LabelAndName, Sort::Property), 75),
            ((Road::LabelAndName, Sort::Declaration), 75),
            ((Road::LabelAndName, Sort::EdgeKind), 20),
            ((Road::AnotherLabelAndName, Sort::Component), 1),
            ((Road::Moved, Sort::Property), 2),
            ((Road::Moved, Sort::Declaration), 2),
            ((Road::Dropped, Sort::Property), 11),
            ((Road::Dropped, Sort::Declaration), 11),
        ];
        assert_eq!(counts, expected.into());
        assert_eq!(lines.len(), 229);
        assert_eq!(lines.iter().map(|line| line.old).collect::<BTreeSet<_>>().len(), 229, "an old id twice");
    }

    #[test]
    fn a_line_without_a_new_id_that_was_not_dropped_is_no_line() {
        let dropped = TABLE.lines().find(|line| line.ends_with("\tdropped")).unwrap();
        assert!(line(dropped).is_some());
        assert_eq!(line(&dropped.replace("dropped", "moved")), None);
    }
}
