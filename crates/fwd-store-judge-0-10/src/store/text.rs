//! Collaborative text: one edit of a record's texts as the items it adds and the ranges it deletes,
//! and the texts that a run of edits gives.
//!
//! `yrs` hands out no items of an update, so they are read from its plain encoding (its version 1),
//! which `yrs` itself writes from the stored one (its version 2). An edit is compared by its items and
//! its deletions and never by its bytes: `yrs` writes the writers of a deletion list in no fixed order.

use std::collections::{BTreeMap, BTreeSet};

use yrs::updates::decoder::Decode;
use yrs::updates::encoder::Encode;
use yrs::{GetString, ReadTxn, StateVector, Transact, Update};

use super::id::Id;

/// Why a stored text cannot be read. No message says anything of the text.
#[derive(Debug, thiserror::Error)]
pub enum TextError {
    #[error("yrs does not read the edit")]
    Unreadable(#[from] yrs::encoding::read::Error),
    #[error("yrs does not apply the edit")]
    NotApplied(#[from] yrs::error::UpdateError),
    #[error("the plain encoding of the edit is not what it should be")]
    Encoding,
    #[error("an item of the edit holds content that is no text")]
    Content,
    #[error("a text stands under a key that is no id")]
    Key,
    #[error("the edit builds on one that is not there")]
    Pending,
}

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
type ItemId = (u64, u32);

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
struct Run {
    clock: u32,
    length: u32,
    left: Option<ItemId>,
    right: Option<ItemId>,
    /// Said by an item with no neighbour alone; every other is in its neighbour's text.
    parent: Option<Parent>,
    content: Content,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Parent {
    /// The text of the property whose definition has this id.
    Text(Id),
    Item(ItemId),
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Content {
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
        let mut rest = Plain(&plain);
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
        if !rest.0.is_empty() {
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

/// What is left to read of an update in the plain encoding.
struct Plain<'a>(&'a [u8]);

impl Plain<'_> {
    fn byte(&mut self) -> Result<u8, TextError> {
        let (first, rest) = self.0.split_first().ok_or(TextError::Encoding)?;
        self.0 = rest;
        Ok(*first)
    }

    /// A number in groups of seven bits, the lowest first.
    fn number(&mut self) -> Result<u64, TextError> {
        let mut number = 0u64;
        for shift in (0..64).step_by(7) {
            let byte = self.byte()?;
            number |= u64::from(byte & 0x7f) << shift;
            if byte < 0x80 {
                return Ok(number);
            }
        }
        Err(TextError::Encoding)
    }

    fn clock(&mut self) -> Result<u32, TextError> {
        self.number()?.try_into().map_err(|_| TextError::Encoding)
    }

    fn item_id(&mut self) -> Result<ItemId, TextError> {
        Ok((self.number()?, self.clock()?))
    }

    fn text(&mut self) -> Result<String, TextError> {
        let length = self.number()?.try_into().map_err(|_| TextError::Encoding)?;
        let (text, rest) = self.0.split_at_checked(length).ok_or(TextError::Encoding)?;
        self.0 = rest;
        String::from_utf8(text.to_vec()).map_err(|_| TextError::Encoding)
    }

    fn run(&mut self, clock: u32) -> Result<Run, TextError> {
        // The low bits say the kind of content, the high ones which neighbours are named.
        const KIND: u8 = 0b0000_1111;
        const KEY_IN_A_MAP: u8 = 0b0010_0000;
        const RIGHT: u8 = 0b0100_0000;
        const LEFT: u8 = 0b1000_0000;
        let info = self.byte()?;
        let bare = |length, content| Run { clock, length, left: None, right: None, parent: None, content };
        match info {
            0 => return Ok(bare(self.clock()?, Content::Collected)),
            10 => return Ok(bare(self.clock()?, Content::Missing)),
            _ if info & KEY_IN_A_MAP != 0 => return Err(TextError::Content),
            _ => {}
        }
        let left = if info & LEFT != 0 { Some(self.item_id()?) } else { None };
        let right = if info & RIGHT != 0 { Some(self.item_id()?) } else { None };
        let parent = match (left, right) {
            (None, None) if self.byte()? == 1 => {
                Some(Parent::Text(Id::from_text(&self.text()?).ok_or(TextError::Key)?))
            }
            (None, None) => Some(Parent::Item(self.item_id()?)),
            _ => None,
        };
        let (length, content) = match info & KIND {
            1 => (self.clock()?, Content::Deleted),
            4 => {
                let text = self.text()?;
                // `yrs` counts a text in the units of UTF-16.
                let units = text.encode_utf16().count().try_into().map_err(|_| TextError::Encoding)?;
                (units, Content::Characters(text))
            }
            _ => return Err(TextError::Content),
        };
        Ok(Run { clock, length, left, right, parent, content })
    }
}

/// The texts of one record, as the edits applied so far give them.
pub struct Texts(yrs::Doc);

impl Texts {
    pub fn new() -> Self {
        Self(yrs::Doc::new())
    }

    pub fn of_state(buffer: &[u8]) -> Result<Self, TextError> {
        let texts = Self::new();
        texts.apply(buffer)?;
        Ok(texts)
    }

    pub fn apply(&self, bytes: &[u8]) -> Result<(), TextError> {
        let update = Update::decode_v2(bytes)?;
        let mut transaction = self.0.transact_mut();
        transaction.apply_update(update)?;
        transaction.commit();
        drop(transaction);
        let transaction = self.0.transact();
        // An edit that builds on one that was not applied is kept aside by `yrs` without a word.
        if transaction.has_missing_updates() {
            return Err(TextError::Pending);
        }
        Ok(())
    }

    /// Every text by its key.
    pub fn read(&self) -> Result<BTreeMap<Id, String>, TextError> {
        let transaction = self.0.transact();
        let names: Vec<String> = transaction.root_refs().map(|(name, _)| name.to_owned()).collect();
        let mut texts = BTreeMap::new();
        for name in names {
            let key = Id::from_text(&name).ok_or(TextError::Key)?;
            let text = transaction.get_text(name.as_str()).ok_or(TextError::Key)?;
            texts.insert(key, text.get_string(&transaction));
        }
        Ok(texts)
    }

    /// All the edits applied, as the one that a state keeps.
    pub fn state(&self) -> Vec<u8> {
        self.0.transact().encode_state_as_update_v2(&StateVector::default())
    }
}

#[cfg(test)]
mod tests;
