//! The judgement on two stores: what was checked, what does not hold, and what was counted.

use std::collections::BTreeMap;
use std::fmt;

use crate::comparison::{compare, Comparison};
use crate::definitions::Table;
use crate::findings::{Check, Finding, Findings, Side};
use crate::soundness;
use crate::store::{read, FileError, Former, Id, Published, StoreFile};

pub struct Judgement {
    findings: Vec<Finding>,
    counts: BTreeMap<String, u64>,
    /// Missing where the old store does not hold together: then the judge does not read it rightly, and
    /// nothing said of the new one would mean anything.
    comparison: Option<Comparison>,
}

/// Judges the store in the new format in `new` against the one in the former format in `old`.
pub fn judge(old: &StoreFile, new: &StoreFile, table: &Table) -> Result<Judgement, FileError> {
    let mut findings = Findings::default();
    let old_store = read::<Former>(old, Side::Old, &mut findings)?;
    soundness::check(&old_store, Side::Old, &mut findings);
    soundness::check_tables(&old_store, old, Side::Old, &mut findings)?;
    if !findings.are_none() {
        let (findings, counts) = findings.into_parts();
        return Ok(Judgement { findings, counts, comparison: None });
    }
    let new_store = read::<Published>(new, Side::New, &mut findings)?;
    soundness::check(&new_store, Side::New, &mut findings);
    soundness::check_new(&new_store, new, &mut findings)?;
    soundness::check_tables(&new_store, new, Side::New, &mut findings)?;
    soundness::check_rows(&new_store, new, &mut findings)?;
    findings.count("old records", old_store.records.len() as u64);
    findings.count("old events", old_store.events.len() as u64);
    findings.count("new records", new_store.records.len() as u64);
    findings.count("new events", new_store.events.len() as u64);
    let comparison = compare(&old_store, &new_store, table, &mut findings);
    let (findings, counts) = findings.into_parts();
    Ok(Judgement { findings, counts, comparison: Some(comparison) })
}

impl Judgement {
    pub fn passes(&self) -> bool {
        self.findings.is_empty() && self.comparison.is_some()
    }
}

/// Everything the judge has to say, a line for each thing, the same for the same two stores. It names records,
/// events and properties, and never a value.
impl fmt::Display for Judgement {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "Counts")?;
        for (what, number) in &self.counts {
            writeln!(f, "  {number}\t{what}")?;
        }
        writeln!(f, "Checks, with the places where each does not hold")?;
        for check in Check::ALL {
            let number = self.findings.iter().filter(|finding| finding.check == *check).count();
            writeln!(f, "  {number}\t{}", check.says())?;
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
        writeln!(f, "Old records without a partner: the old id, the reason")?;
        for (id, reason) in &self.left {
            writeln!(f, "  {id}\t{reason}")?;
        }
        writeln!(f, "References to records that the old store does not hold: the old event, the new event, the property, whether a former id knows the record")?;
        for reference in &self.absent_references {
            let known = if reference.known_by_a_former_id { "known" } else { "not known" };
            writeln!(f, "  {}\t{}\t{}\t{known}", reference.old_event, reference.new_event, reference.property)?;
        }
        writeln!(f, "Old messages that are resolved by their status and at no time, carried so")?;
        for id in &self.resolved_at_no_time {
            writeln!(f, "  {id}")?;
        }
        writeln!(f, "Rows out of the old order, which fail nothing: the component, how many of its rows")?;
        for order in &self.row_order {
            writeln!(f, "  {}\t{} of {}", order.component, order.out_of_place.len(), order.rows)?;
            for (old, new) in &order.out_of_place {
                writeln!(f, "    {old}\t{new}")?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
