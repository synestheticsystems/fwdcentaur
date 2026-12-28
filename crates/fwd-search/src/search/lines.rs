//! An answer as the lines an agent reads.
//!
//! The first line says how many lines there are, where the search looked, whom it took the searcher to
//! be and what of the session it started from, and what is degraded, so that a mistake about the
//! searcher shows at once. Then comes a line for each result:
//!
//! ```text
//! <reference> <kind> <state> · <where it holds, and why it is here>: <title>
//! ```
//!
//! Where a record holds comes before what it says, so that a reader does not take it to apply
//! everywhere. The last line begins `fwd:`, and is there only when there is something to say.
//!
//! The crate has no text of a record, so what is printed of one is read by whoever prints an answer,
//! through a [`RecordReader`]. Why a line is there is said in words (`lines/reasons.rs`, which chooses
//! them, and `lines/phrases.rs`, which has them all). The numbers behind it are printed only when they
//! are asked for (`lines/explained.rs`).

mod excerpt;
mod explained;
#[cfg(test)]
mod made_up;
mod phrases;
mod reasons;
mod scope_vote;

use crate::search::answer::{Answer, AnswerLine};
use crate::search_index::{ExcerptError, Excerpts};
use crate::SearchedKind;
use phrases::on_one_line;
pub use scope_vote::printed_vote;
use std::error::Error;

/// How many characters of its id name a record in a line, as in fwd's short reference. The core's rule
/// (`fwd_core::rules::short_id`) takes an id that was decoded, and here it is a text.
const SHORT_ID: usize = 8;

/// Reads what is printed of a record, from the store its caller searches.
pub trait RecordReader {
    /// The record with the id `record`, and none when it is not there for this reader.
    fn record(&self, record: &str) -> Result<Option<PrintedRecord>, ReadError>;

    /// The title of the project with the id `project`, and none when it is not there for this reader.
    fn project_title(&self, project: &str) -> Result<Option<String>, ReadError>;
}

/// Why a read failed, by the reader's own error.
pub type ReadError = Box<dyn Error + Send + Sync>;

/// What is printed of a record. Its texts are as fwd shows them, each reference in them written out by
/// name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrintedRecord {
    pub kind: SearchedKind,
    /// The project it is of, by its id.
    pub project: String,
    /// A decision's number in its project.
    pub number: Option<i64>,
    /// Its title, and nothing for a message, which has none.
    pub title: String,
    /// Its state, by fwd's word.
    pub state: String,
    /// The scopes it holds in, in the order fwd lists them. A message holds where what it is on holds, and
    /// in the scope it names.
    pub scopes: Vec<PrintedScope>,
    /// What a message says, and none for any other record.
    pub said: Option<Said>,
}

/// A scope a record holds in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrintedScope {
    pub id: String,
    pub title: String,
}

/// A message's text, and the day it was written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Said {
    pub day: String,
    pub text: String,
}

/// Why an answer could not be printed.
#[derive(Debug, thiserror::Error)]
pub enum LinesError {
    #[error("{record} could not be read to be printed: {source}")]
    Read { record: String, source: ReadError },

    #[error("the words to print of a message could not be cut: {0}")]
    Excerpt(#[from] ExcerptError),
}

/// Prints `answer`, one line after another, reading each record it names with `reader`. With `explain`
/// the numbers that placed a line stand under it.
///
/// Each is printed as the reader has it, since the search index may be behind the store. A record that is
/// not there for the reader has no line, nor has one that has left the one project that was searched, and
/// none moves up in its place: the last line counts it.
pub fn printed(answer: &Answer, reader: &dyn RecordReader, explain: bool) -> Result<String, LinesError> {
    let printing = Printing { answer, reader, excerpts: Excerpts::new()? };
    let (mut results, mut not_there) = (Vec::new(), 0);
    for line in &answer.lines {
        match printing.in_reach(&line.record)? {
            Some(record) => {
                results.push(printing.result(line, &record)?);
                if explain {
                    results.extend(explained::placing(&printing, line)?);
                }
            }
            None => not_there += 1,
        }
    }
    let mut lines = vec![printing.first_line(answer.lines.len() - not_there)?];
    if explain {
        lines.extend(explained::leaning(&answer.asked));
    }
    lines.append(&mut results);
    lines.extend(phrases::last_line(answer.lines.len(), answer.beyond, not_there));
    Ok(lines.join("\n") + "\n")
}

/// An answer on its way to be printed.
struct Printing<'a> {
    answer: &'a Answer,
    reader: &'a dyn RecordReader,
    excerpts: Excerpts,
}

impl Printing<'_> {
    fn record(&self, record: &str) -> Result<Option<PrintedRecord>, LinesError> {
        self.reader.record(record).map_err(|source| LinesError::Read { record: record.to_owned(), source })
    }

    /// The record `record`, and none for one that is not there or that is of a project out of reach by now.
    fn in_reach(&self, record: &str) -> Result<Option<PrintedRecord>, LinesError> {
        let reach = self.answer.asked.reach();
        Ok(self.record(record)?.filter(|record| reach.holds(&record.project)))
    }

    fn first_line(&self, shown: usize) -> Result<String, LinesError> {
        let Answer { asked, lines, beyond, .. } = self.answer;
        let mut scopes = Vec::new();
        for scope in &asked.scopes {
            let title = self.record(scope)?.map(|scope| on_one_line(&scope.title));
            // One that is not there for the reader is named all the same, or a mistake about it would not show.
            scopes.push(title.unwrap_or_else(|| short(scope).to_owned()));
        }
        let project = project_called(self.reader, &asked.project)?;
        let mut line = phrases::how_many(shown, lines.len() + beyond, &project, asked.every_project);
        line += &phrases::for_whom(asked.searcher.as_deref(), &scopes);
        if asked.searcher.is_some() {
            line += &phrases::with_what(&asked.active, &asked.waits_on_the_person_for);
        }
        line += &phrases::degraded(self.answer);
        Ok(line)
    }

    /// The line of one result.
    fn result(&self, line: &AnswerLine, record: &PrintedRecord) -> Result<String, LinesError> {
        let on = match &line.on_record {
            Some(on) if record.kind == SearchedKind::Comment => self.record(on)?.map(|record| (on.as_str(), record)),
            _ => None,
        };
        let head = match (&record.said, &on) {
            (Some(said), Some((id, on))) if record.kind == SearchedKind::Comment => {
                phrases::comment_on(on.kind, &self.reference(id, on), &said.day)
            }
            (Some(said), None) if record.kind == SearchedKind::Comment => phrases::comment(&said.day),
            _ => phrases::kind_and_state(record.kind, &record.state),
        };
        let mut text = format!("{} {head}", self.reference(&line.record, record));
        let reasons = reasons::of(self, line, record)?;
        if !reasons.is_empty() {
            text += &format!(" · {}", reasons.join("; "));
        }
        text += ": ";
        let words = self.answer.asked.words_asked.as_deref();
        match &record.said {
            None => text += &on_one_line(&record.title),
            Some(said) => {
                if let Some((_, on)) = &on {
                    text += &format!("{} · ", self.title(on)?);
                }
                text += &excerpt::of(&self.excerpts, &said.text, words)?;
            }
        }
        if let Some(comment) = &line.comment {
            if let Some(said) = self.in_reach(comment)?.and_then(|record| record.said) {
                text += &phrases::folded_comment(short(comment), &excerpt::of(&self.excerpts, &said.text, words)?);
            }
        }
        Ok(text)
    }

    /// What stands for a record's title: a message has none, and a few of its words stand there.
    fn title(&self, record: &PrintedRecord) -> Result<String, LinesError> {
        match &record.said {
            Some(said) => Ok(excerpt::of(&self.excerpts, &said.text, None)?),
            None => Ok(on_one_line(&record.title)),
        }
    }

    /// The reference any command takes for a record: a decision's number in the searcher's project,
    /// which means another decision anywhere else, and the start of the id for every other record.
    fn reference(&self, id: &str, record: &PrintedRecord) -> String {
        match record.number {
            Some(number) if record.project == self.answer.asked.project => format!("D{number}"),
            _ => short(id).to_owned(),
        }
    }
}

/// How the project with the id `project` is called: by its title, and by the start of its id when it is not
/// there for the reader.
fn project_called(reader: &dyn RecordReader, project: &str) -> Result<String, LinesError> {
    let title = reader.project_title(project);
    let title = title.map_err(|source| LinesError::Read { record: project.to_owned(), source })?;
    Ok(title.map_or_else(|| short(project).to_owned(), |title| on_one_line(&title)))
}

/// The start of an id, by which fwd names a record for short.
fn short(id: &str) -> &str {
    id.char_indices().nth(SHORT_ID).map_or(id, |(end, _)| &id[..end])
}

#[cfg(test)]
mod tests;
