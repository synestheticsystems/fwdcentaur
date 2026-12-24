//! The judge's report on two data folders, in a folder of its own. The program that carries a store over goes by
//! its verdict, and writes four of its files too, in the same form, so that what the two say can be held to each
//! other.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::json;
use sha2::{Digest, Sha256};

use super::Judgement;
use crate::comparison::EventPair;
use crate::definitions::Table;
use crate::folder::{DataFolder, NEW_STORE, OLD_STORE};

const VERDICT: &str = "verdict.json";

#[derive(Debug, thiserror::Error)]
pub enum ReportError {
    #[error("the report cannot stand in {0}, which is judged and only read")]
    InAJudgedFolder(PathBuf),
    #[error("{path}: {source}")]
    File { path: PathBuf, source: io::Error },
}

fn of(path: &Path) -> impl FnOnce(io::Error) -> ReportError + '_ {
    move |source| ReportError::File { path: path.to_owned(), source }
}

/// The folder that a report is written into.
pub struct ReportFolder(PathBuf);

impl ReportFolder {
    /// Makes the folder. The verdict of an earlier report in it is taken away, so that none stands there if this
    /// judgement does not come to an end.
    pub fn make(path: &Path, judged: [&Path; 2]) -> Result<Self, ReportError> {
        for folder in judged {
            if is_within(path, folder)? {
                return Err(ReportError::InAJudgedFolder(folder.to_owned()));
            }
        }
        fs::create_dir_all(path).map_err(of(path))?;
        let verdict = path.join(VERDICT);
        match fs::remove_file(&verdict) {
            Err(source) if source.kind() != io::ErrorKind::NotFound => Err(ReportError::File { path: verdict, source }),
            _ => Ok(Self(path.to_owned())),
        }
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    /// Writes the report, its verdict last.
    pub fn write(
        &self,
        judgement: &Judgement,
        (old, new): (&DataFolder, &DataFolder),
        table: &Table,
    ) -> Result<(), ReportError> {
        let old_sha256 = sha256_of(&old.path_of(OLD_STORE))?;
        let new_sha256 = sha256_of(&new.path_of(NEW_STORE))?;
        let passed = judgement.passes();
        let heading = if passed { "The new folder passes" } else { "The new folder does not pass" };
        let stores = format!("The old store's SHA-256: {old_sha256}\nThe new store's SHA-256: {new_sha256}");
        self.file("report.txt", &format!("{heading}\n{stores}\n{judgement}"))?;
        self.file("record-map.tsv", &record_map(judgement))?;
        self.file("event-map.tsv", &event_map(judgement))?;
        self.file("not-carried.tsv", &not_carried(judgement, table))?;
        self.file("counts.tsv", &counts(judgement))?;
        let verdict = json!({ "passed": passed, "old_store_sha256": old_sha256, "new_store_sha256": new_sha256 });
        self.file(VERDICT, &format!("{verdict}\n"))
    }

    fn file(&self, name: &str, text: &str) -> Result<(), ReportError> {
        let path = self.0.join(name);
        fs::write(&path, text).map_err(of(&path))
    }
}

/// Whether `path`, which need not be there yet, is `folder` or stands somewhere in it.
fn is_within(path: &Path, folder: &Path) -> Result<bool, ReportError> {
    let absolute = std::path::absolute(path).map_err(of(path))?;
    let there = absolute.ancestors().find(|ancestor| ancestor.exists()).unwrap_or(&absolute);
    let real = |path: &Path| path.canonicalize().map_err(of(path));
    Ok(real(there)?.starts_with(real(folder)?))
}

fn sha256_of(path: &Path) -> Result<String, ReportError> {
    let mut hasher = Sha256::new();
    let mut file = fs::File::open(path).map_err(of(path))?;
    io::copy(&mut file, &mut hasher).map_err(of(path))?;
    Ok(hasher.finalize().iter().map(|byte| format!("{byte:02x}")).collect())
}

/// Lines of columns under a heading, in the order of their bytes.
fn tsv(columns: &[&str], rows: impl Iterator<Item = String>) -> String {
    let mut rows: Vec<String> = rows.collect();
    rows.sort_unstable();
    let mut text = columns.join("\t") + "\n";
    for row in rows {
        text += &row;
        text += "\n";
    }
    text
}

/// Every old record that has a partner, with it.
fn record_map(judgement: &Judgement) -> String {
    let pairs = judgement.comparison.iter().flat_map(|comparison| &comparison.pairing.records);
    tsv(&["old record", "new record"], pairs.map(|(old, new)| format!("{old}\t{new}")))
}

/// Every old event that has a partner, with it, the generation that both stand at, and their records.
fn event_map(judgement: &Judgement) -> String {
    let pairs = judgement.comparison.iter().flat_map(|comparison| &comparison.event_pairs);
    let row = |pair: &EventPair| {
        format!("{}\t{}\t{}\t{}\t{}", pair.old, pair.new, pair.generation, pair.old_record, pair.new_record)
    };
    tsv(&["old event", "new event", "generation", "old record", "new record"], pairs.map(row))
}

/// Every old record that is not carried, with the reason and the id that the table gives a definition now.
fn not_carried(judgement: &Judgement, table: &Table) -> String {
    let left = judgement.comparison.iter().flat_map(|comparison| &comparison.left);
    let new_id = |old| table.line_of(old).and_then(|line| line.new_id).map(|id| id.to_string()).unwrap_or_default();
    tsv(&["old record", "reason", "new id"], left.map(|(old, reason)| format!("{old}\t{reason}\t{}", new_id(*old))))
}

/// The counts that both programs make. One that is 0 has its line too.
fn counts(judgement: &Judgement) -> String {
    let row = |count: &str, kind: &str, project: &str, number: u64| format!("{count}\t{kind}\t{project}\t{number}");
    let census = judgement.census.iter();
    let by_project = census.clone().flat_map(|census| &census.by_project);
    let by_project = by_project.map(|((kind, project), number)| row("new records", kind, project, *number));
    let whole = census.flat_map(|census| &census.over_the_node);
    let whole = whole.map(|(kind, number)| row("new records over the node", kind, "", *number));
    let old = judgement.comparison.iter().flat_map(|comparison| comparison.account.lines());
    let old = old.flat_map(|(what, tally)| {
        [row("old records", &what, "", tally.records), row("old events", &what, "", tally.events)]
    });
    tsv(&["count", "kind", "project", "number"], by_project.chain(whole).chain(old))
}

#[cfg(test)]
mod tests;
