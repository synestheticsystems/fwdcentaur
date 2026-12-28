//! An edit as the items it adds and the ranges it deletes. It is compared by these and never by its bytes: `yrs`
//! writes the writers of a deletion list in no fixed order.

use std::collections::{BTreeMap, BTreeSet};

use yrs::updates::decoder::Decode;
use yrs::updates::encoder::Encode;
use yrs::Update;

use super::plain::Plain;
use super::TextError;
use crate::store::Id;

/// A change to a record's texts as it is stored, and what it does.
#[derive(Clone, Debug)]
pub struct TextChange {
    pub bytes: Vec<u8>,
    pub edit: Edit,
}

impl TextChange {
    pub fn read(bytes: Vec<u8>) -> Result<Self, TextError> {
        Ok(Self { edit: Edit::read(&bytes)?, bytes })
    }
}

/// Where an item stands in its writer's own count.
pub(super) type ItemId = (u64, u32);

/// The items an edit adds and the ranges it deletes, by their writers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Edit {
    runs: BTreeMap<u64, Vec<Run>>,
    /// Ranges of clocks, from the first to the one after the last, in order and never touching.
    deletions: BTreeMap<u64, Vec<(u32, u32)>>,
}

/// Neighbouring items of one writer that were written one after another. How an encoder cut a run into
/// pieces is no part of the edit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Run {
    pub clock: u32,
    pub length: u32,
    pub left: Option<ItemId>,
    pub right: Option<ItemId>,
    /// Said by an item with no neighbour alone; every other is in its neighbour's text.
    pub parent: Option<Parent>,
    pub content: Content,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Parent {
    /// The text of the property whose definition has this id.
    Text(Id),
    Item(ItemId),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Content {
    Characters(String),
    /// Characters whose text is gone since they were deleted.
    Deleted,
    /// Characters of which nothing but their number is left.
    Collected,
    /// A gap the edit says it does not hold.
    Missing,
}

impl Edit {
    pub fn read(bytes: &[u8]) -> Result<Self, TextError> {
        let plain = Update::decode_v2(bytes)?.encode_v1();
        let mut rest = Plain::of(&plain);
        let mut edit = Edit::default();
        for _ in 0..rest.number()? {
            let pieces = rest.number()?;
            let writer = rest.number()?;
            let mut clock = rest.clock()?;
            let runs = edit.runs.entry(writer).or_default();
            for _ in 0..pieces {
                let run = rest.run(clock)?;
                clock = clock.checked_add(run.length).ok_or(TextError::Encoding)?;
                add_run(writer, runs, run);
            }
        }
        for _ in 0..rest.number()? {
            let writer = rest.number()?;
            let ranges = edit.deletions.entry(writer).or_default();
            for _ in 0..rest.number()? {
                let start = rest.clock()?;
                let length = rest.clock()?;
                ranges.push((start, start.checked_add(length).ok_or(TextError::Encoding)?));
            }
            join_ranges(ranges);
        }
        if !rest.is_read() {
            return Err(TextError::Encoding);
        }
        Ok(edit)
    }

    /// The same edit of texts under other keys, or the first key that `key_of` has no answer for.
    pub fn with_keys(&self, key_of: impl Fn(Id) -> Option<Id>) -> Result<Edit, Id> {
        let mut edit = self.clone();
        for run in edit.runs.values_mut().flatten() {
            if let Some(Parent::Text(key)) = &mut run.parent {
                *key = key_of(*key).ok_or(*key)?;
            }
        }
        Ok(edit)
    }

    /// The keys of the texts the edit names. An edit inside a text names it only where an item has no
    /// neighbour in it.
    pub fn keys(&self) -> BTreeSet<Id> {
        let parents = self.runs.values().flatten().filter_map(|run| run.parent.as_ref());
        parents.filter_map(|parent| if let Parent::Text(key) = parent { Some(*key) } else { None }).collect()
    }

    /// This edit in two: what stands under the writers that `other` has, and the rest.
    pub fn split_by_writers_of(self, other: &Edit) -> (Edit, Edit) {
        let known = |writer: &u64| other.runs.contains_key(writer) || other.deletions.contains_key(writer);
        let (known_runs, runs) = self.runs.into_iter().partition(|(writer, _)| known(writer));
        let (known_deletions, deletions) = self.deletions.into_iter().partition(|(writer, _)| known(writer));
        (Edit { runs: known_runs, deletions: known_deletions }, Edit { runs, deletions })
    }
}

fn add_run(writer: u64, runs: &mut Vec<Run>, run: Run) {
    if let Some(last) = runs.last_mut() {
        let end = last.clock + last.length;
        // An item written straight after the one before it stands to its right and keeps its right
        // neighbour; what has no text left has no neighbours either.
        let follows = end == run.clock && run.left == Some((writer, end - 1)) && run.right == last.right;
        match (&mut last.content, &run.content) {
            (Content::Characters(text), Content::Characters(more)) if follows => text.push_str(more),
            (Content::Deleted, Content::Deleted) if follows => {}
            (Content::Collected, Content::Collected) | (Content::Missing, Content::Missing) if end == run.clock => {}
            _ => return runs.push(run),
        }
        last.length += run.length;
        return;
    }
    runs.push(run);
}

fn join_ranges(ranges: &mut Vec<(u32, u32)>) {
    ranges.sort_unstable();
    ranges.dedup_by(|next, last| {
        let touch = next.0 <= last.1;
        if touch {
            last.1 = last.1.max(next.1);
        }
        touch
    });
}

#[cfg(test)]
mod tests;
