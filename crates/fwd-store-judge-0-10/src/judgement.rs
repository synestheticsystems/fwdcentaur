//! The judgement on two stores, or on two data folders: what was checked, what does not hold, and what was
//! counted.

use std::collections::BTreeMap;
use std::fmt;

use crate::comparison::{compare, Account, CarriedAsItIs, Comparison, JsonIds, Stage, TableOrder};
use crate::definitions::Table;
use crate::findings::{Check, Finding, Findings, Side};
use crate::folder::{self, DataFolder, FolderError, NEW_STORE, OLD_STORE};
use crate::soundness;
use crate::store::{read, FileError, Former, Id, Published, Store, StoreFile};

mod census;
pub mod report;

use census::Census;

pub struct Judgement {
    findings: Vec<Finding>,
    counts: BTreeMap<String, u64>,
    /// Missing where the old store does not hold together: then the judge does not read it rightly, and
    /// nothing said of the new one would mean anything.
    comparison: Option<Comparison>,
    /// Missing there too, and where two stores were judged and not two folders.
    census: Option<Census>,
}

/// Judges the store in the new format in `new` against the one in the former format in `old`, as a store that
/// every record was carried to and nothing added to yet.
pub fn judge_stores(old: &StoreFile, new: &StoreFile, table: &Table) -> Result<Judgement, FileError> {
    let mut findings = Findings::default();
    let compared = compare_stores(old, new, table, Stage::Carried, &mut findings)?;
    Ok(Judgement::new(findings, compared.map(|compared| compared.comparison), None))
}

/// Judges the data folder `new` as the one that `old` was carried over to.
pub fn judge_folders(old: &DataFolder, new: &DataFolder, table: &Table) -> Result<Judgement, FolderError> {
    let mut findings = Findings::default();
    let (old_store, new_store) = (StoreFile::open(&old.path_of(OLD_STORE))?, StoreFile::open(&new.path_of(NEW_STORE))?);
    let compared = compare_stores(&old_store, &new_store, table, Stage::Finished, &mut findings)?;
    let ids = compared.as_ref().map(|compared| JsonIds::new(&compared.old, &compared.comparison.pairing.records));
    folder::check(old, new, ids.as_ref(), &mut findings)?;
    let census = compared
        .as_ref()
        .map(|compared| census::take(&compared.old, &compared.new, &compared.comparison.pairing, &mut findings));
    Ok(Judgement::new(findings, compared.map(|compared| compared.comparison), census))
}

/// Two stores that were read, and how they compare.
struct Compared {
    old: Store,
    new: Store,
    comparison: Comparison,
}

/// Proves each store by itself and compares the two, unless the old one does not hold together.
fn compare_stores(
    old: &StoreFile,
    new: &StoreFile,
    table: &Table,
    stage: Stage,
    findings: &mut Findings,
) -> Result<Option<Compared>, FileError> {
    let old_store = read::<Former>(old, Side::Old, findings)?;
    soundness::check(&old_store, Side::Old, findings);
    soundness::check_tables(&old_store, old, Side::Old, findings)?;
    if !findings.are_none() {
        return Ok(None);
    }
    let new_store = read::<Published>(new, Side::New, findings)?;
    soundness::check(&new_store, Side::New, findings);
    soundness::check_new(&new_store, new, findings)?;
    soundness::check_tables(&new_store, new, Side::New, findings)?;
    soundness::check_rows(&new_store, new, findings)?;
    findings.count("old records", old_store.records.len() as u64);
    findings.count("old events", old_store.events.len() as u64);
    findings.count("new records", new_store.records.len() as u64);
    findings.count("new events", new_store.events.len() as u64);
    let comparison = compare(&old_store, &new_store, table, stage, findings);
    Ok(Some(Compared { old: old_store, new: new_store, comparison }))
}

impl Judgement {
    fn new(findings: Findings, comparison: Option<Comparison>, census: Option<Census>) -> Self {
        let (findings, counts) = findings.into_parts();
        Self { findings, counts, comparison, census }
    }

    pub fn passes(&self) -> bool {
        self.findings.is_empty() && self.comparison.is_some()
    }

    /// Each check that does not hold, with the number of places where it does not.
    pub fn failed_checks(&self) -> BTreeMap<Check, usize> {
        let mut failed = BTreeMap::new();
        for finding in &self.findings {
            *failed.entry(finding.check).or_default() += 1;
        }
        failed
    }
}

/// Everything the judge has to say, a line for each thing, the same for the same two stores. It names records,
/// events, properties and files, and never a value.
impl fmt::Display for Judgement {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "Counts")?;
        for (what, number) in &self.counts {
            writeln!(f, "  {number}\t{what}")?;
        }
        writeln!(f, "Checks, with the places where each does not hold")?;
        let failed = self.failed_checks();
        for check in Check::ALL {
            writeln!(f, "  {}\t{}", failed.get(check).unwrap_or(&0), check.says())?;
        }
        if !self.findings.is_empty() {
            writeln!(f, "What does not hold: the old id, the new id, the name, the check")?;
            for finding in &self.findings {
                let id = |id: Option<Id>| id.map_or_else(|| "-".to_owned(), |id| id.to_string());
                let name = finding.name.as_deref().unwrap_or("-");
                writeln!(f, "  {}\t{}\t{name}\t{}", id(finding.old), id(finding.new), finding.check.says())?;
            }
        }
        match &self.comparison {
            Some(comparison) => comparison.fmt(f),
            None => writeln!(f, "The old store does not hold together as the judge reads it, so nothing was compared"),
        }
    }
}

impl fmt::Display for Comparison {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.account.fmt(f)?;
        writeln!(f, "Old records without a partner: the old id, the reason")?;
        for (id, reason) in &self.left {
            writeln!(f, "  {id}\t{reason}")?;
        }
        if let Some(time) = self.time_of_additions {
            writeln!(f, "The time of what was added, but for the comments of holds, in milliseconds: {time}")?;
        }
        self.carried_as_it_is.fmt(f)?;
        writeln!(f, "Rows out of the old order, which fail nothing: the component, how many of its rows")?;
        self.row_order.iter().try_for_each(|order| order.fmt(f))
    }
}

impl fmt::Display for Account {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "The old store's records and events: records, events, what became of them")?;
        for (what, tally) in self.lines() {
            writeln!(f, "  {}\t{}\t{what}", tally.records, tally.events)?;
        }
        Ok(())
    }
}

impl fmt::Display for CarriedAsItIs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "References to records that the old store does not hold: the old event, the new event, the property, whether a former id knows the record")?;
        for reference in &self.absent_references {
            let known = if reference.known_by_a_former_id { "known" } else { "not known" };
            writeln!(f, "  {}\t{}\t{}\t{known}", reference.old_event, reference.new_event, reference.property)?;
        }
        writeln!(f, "Old messages that are resolved by their status and at no time")?;
        self.resolved_at_no_time.iter().try_for_each(|id| writeln!(f, "  {id}"))
    }
}

impl fmt::Display for TableOrder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "  {}\t{} of {}", self.component, self.out_of_place.len(), self.rows)?;
        for (old, new) in &self.out_of_place {
            writeln!(f, "    {old}\t{new}")?;
        }
        if let Some(before) = &self.added_before {
            writeln!(f, "  {}\t{} added rows before one that was there", self.component, before.len())?;
            before.iter().try_for_each(|new| writeln!(f, "    -\t{new}"))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
