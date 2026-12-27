//! The text of `report.txt`: the counts, every check and each place where one does not hold, and what the comparison
//! made on the way.

use std::fmt;

use crate::comparison::{Account, CarriedAsItIs, Comparison, TableOrder};
use crate::findings::Check;
use crate::judgement::Judgement;
use crate::store::Id;

/// Everything the judge has to say, a line for each thing, the same for the same two folders. It names records,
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
        for (id, reason) in &self.not_carried {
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
