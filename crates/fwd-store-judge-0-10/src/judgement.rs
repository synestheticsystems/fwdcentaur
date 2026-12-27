//! The judgement on two data folders: what was checked, what does not hold, and what was counted.

use std::collections::BTreeMap;

use crate::comparison::{compare, Comparison, JsonIds};
use crate::definitions::DefinitionTable;
use crate::findings::{Check, Finding, Findings, Side};
use crate::folder::{self, DataFolder, FolderError};
use crate::soundness;
use crate::store::{read, FileError, NewFormat, OldFormat, Store, StoreFile};

mod census;
pub mod report;

use census::Census;

pub struct Judgement {
    findings: Vec<Finding>,
    counts: BTreeMap<String, u64>,
    /// Missing where the old store does not hold together: then the judge does not read it rightly, and
    /// nothing said of the new one would mean anything.
    comparison: Option<Comparison>,
    /// Missing there too.
    census: Option<Census>,
}

/// Judges the data folder `new` as the one that `old` was carried over to. There is no judgement on folders that did
/// not stay as they were until everything was read.
pub fn judge(old: &DataFolder, new: &DataFolder, table: &DefinitionTable) -> Result<Judgement, FolderError> {
    let mut findings = Findings::default();
    let (old_store, new_store) = (StoreFile::open(&old.store())?, StoreFile::open(&new.store())?);
    let compared = compare_stores(&old_store, &new_store, table, &mut findings)?;
    let ids = compared.as_ref().map(|compared| JsonIds::new(&compared.old, &compared.comparison.pairing.records));
    folder::check(old, new, ids.as_ref(), &mut findings)?;
    let census = compared
        .as_ref()
        .map(|compared| census::take(&compared.old, &compared.new, &compared.comparison.pairing, &mut findings));
    old.check_unchanged()?;
    new.check_unchanged()?;
    let (findings, counts) = findings.into_parts();
    Ok(Judgement { findings, counts, comparison: compared.map(|compared| compared.comparison), census })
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
    table: &DefinitionTable,
    findings: &mut Findings,
) -> Result<Option<Compared>, FileError> {
    let old_store = read::<OldFormat>(old, Side::Old, findings)?;
    soundness::check(&old_store, Side::Old, findings);
    soundness::check_tables(&old_store, old, Side::Old, findings)?;
    if !findings.are_none() {
        return Ok(None);
    }
    let new_store = read::<NewFormat>(new, Side::New, findings)?;
    soundness::check(&new_store, Side::New, findings);
    soundness::check_new(&new_store, new, findings)?;
    soundness::check_tables(&new_store, new, Side::New, findings)?;
    soundness::check_rows(&new_store, new, findings)?;
    findings.count("old records", old_store.records.len() as u64);
    findings.count("old events", old_store.events.len() as u64);
    findings.count("new records", new_store.records.len() as u64);
    findings.count("new events", new_store.events.len() as u64);
    let comparison = compare(&old_store, &new_store, table, findings);
    Ok(Some(Compared { old: old_store, new: new_store, comparison }))
}

impl Judgement {
    pub fn passes(&self) -> bool {
        self.findings.is_empty() && self.comparison.is_some()
    }

    pub fn verdict(&self) -> &'static str {
        if self.passes() {
            "The new folder passes"
        } else {
            "The new folder does not pass"
        }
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

#[cfg(test)]
mod tests;
