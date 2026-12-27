//! The judge's report on two data folders, in a folder of its own. The program that carries a store over goes by
//! its verdict, and writes four of its files too, in the same form, so that what the two say can be held to each
//! other.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde_json::json;

use super::Judgement;
use crate::comparison::EventPair;
use crate::definitions::DefinitionTable;
use crate::folder::DataFolder;

mod text;

const VERDICT: &str = "verdict.json";

#[derive(Debug, thiserror::Error)]
pub enum ReportError {
    #[error("the report cannot stand in {0}, which is judged and only read")]
    InAJudgedFolder(PathBuf),
    #[error("{0} is there already, and the report is written into a folder that is made for it")]
    AlreadyThere(PathBuf),
    #[error("{path}: {source}")]
    File { path: PathBuf, source: io::Error },
}

fn of(path: &Path) -> impl FnOnce(io::Error) -> ReportError + '_ {
    move |source| ReportError::File { path: path.to_owned(), source }
}

/// The folder that a report is written into, by the real path that it was made at: the path as it was given may go over
/// a link, which can lead elsewhere by the time the report is written.
pub struct ReportFolder(PathBuf);

impl ReportFolder {
    /// Makes the folder, for which the one above it must be there. A folder that is there already is refused and not
    /// touched: a link in it, by the name of one of the report's files, could lead the writing into a judged store.
    pub fn make(path: &Path, judged: [&Path; 2]) -> Result<Self, ReportError> {
        let real = |path: &Path| path.canonicalize().map_err(of(path));
        let absolute = std::path::absolute(path).map_err(of(path))?;
        let parent = real(absolute.parent().unwrap_or(&absolute))?;
        // A path that ends in no name is the root or ends in `..`, which are folders that are there.
        let name = absolute.file_name().ok_or_else(|| ReportError::AlreadyThere(path.to_owned()))?;
        let place = parent.join(name);
        for folder in judged {
            if place.starts_with(real(folder)?) {
                return Err(ReportError::InAJudgedFolder(folder.to_owned()));
            }
        }
        fs::create_dir(&place).map_err(|source| match source.kind() {
            io::ErrorKind::AlreadyExists => ReportError::AlreadyThere(path.to_owned()),
            _ => ReportError::File { path: path.to_owned(), source },
        })?;
        Ok(Self(place))
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    /// Writes the report, its verdict last.
    pub fn write(
        &self,
        judgement: &Judgement,
        (old, new): (&DataFolder, &DataFolder),
        table: &DefinitionTable,
    ) -> Result<(), ReportError> {
        let (old_sha256, new_sha256) = (old.store_sha256(), new.store_sha256());
        let stores = format!("The old store's SHA-256: {old_sha256}\nThe new store's SHA-256: {new_sha256}");
        self.file("report.txt", &format!("{}\n{stores}\n{judgement}", judgement.verdict()))?;
        self.file("record-map.tsv", &record_map(judgement))?;
        self.file("event-map.tsv", &event_map(judgement))?;
        self.file("not-carried.tsv", &not_carried(judgement, table))?;
        self.file("counts.tsv", &counts(judgement))?;
        let verdict =
            json!({ "passed": judgement.passes(), "old_store_sha256": old_sha256, "new_store_sha256": new_sha256 });
        self.file(VERDICT, &format!("{verdict}\n"))
    }

    /// Makes the file anew. One that is there by now is an error and is left as it is, since it could be a judged store
    /// by another name.
    fn file(&self, name: &str, text: &str) -> Result<(), ReportError> {
        let path = self.0.join(name);
        File::create_new(&path).and_then(|mut file| file.write_all(text.as_bytes())).map_err(of(&path))
    }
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
fn not_carried(judgement: &Judgement, table: &DefinitionTable) -> String {
    let not_carried = judgement.comparison.iter().flat_map(|comparison| &comparison.not_carried);
    let new_id = |old| table.line_of(old).and_then(|line| line.new_id).map(|id| id.to_string()).unwrap_or_default();
    tsv(
        &["old record", "reason", "new id"],
        not_carried.map(|(old, reason)| format!("{old}\t{reason}\t{}", new_id(*old))),
    )
}

/// The counts that both programs make, of which one that is 0 has its line too. And where there are any, the old
/// records and events that should have a partner and have none, which the judge alone counts.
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
