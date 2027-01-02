//! An answer as the lines an agent reads.
//!
//! The first line says how many lines there are and whether more records match, where the search looked and
//! for which kinds, whom it took the searcher to be and what of the session it started from, and what is
//! degraded, so that a mistake about the searcher shows at once. Then comes a line for each result:
//!
//! ```text
//! <reference> <kind> <state> · <where it holds, and why it is here>: <title>
//! ```
//!
//! Where a record holds comes before what it says, so that a reader does not take it to apply
//! everywhere. What is to be said after the results stands in lines that begin `fwd:`: what has no line and why,
//! and, of an answer without a result, why this is not to be taken for there being nothing.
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

use crate::keeping::search_index::{ExcerptError, Excerpts};
use crate::search::answer::{Answer, AnswerLine};
use crate::SearchedKind;
use phrases::on_one_line;
pub use phrases::why_not_level;
pub use scope_vote::printed_vote;
use std::error::Error;

/// How many characters of its id name a record in a line, as in fwd's short reference. The core's rule
/// (`fwd_core::rules::short_id`) takes an id that was decoded, and here it is a text.
const SHORT_ID: usize = 8;

/// Reads what is printed of a record, from the store its caller searches.
pub trait RecordReader {
    /// The record with the id `record`. An error is a read that failed, which each other record would meet too.
    fn record(&self, record: &str) -> Result<RecordRead, ReadError>;

    /// The title of the project with the id `project`, and none when it is not there for this reader.
    fn project_title(&self, project: &str) -> Result<Option<String>, ReadError>;
}

/// What a reader found of a record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecordRead {
    There(PrintedRecord),
    /// It is not there for this reader.
    NotThere,
    /// It is there, and something that is stored of it is no value it can have, so it cannot be printed. This costs
    /// the record its own line and not the whole answer: the search index keeps the words of such a record, and
    /// each search that reaches it would end in an error for as long as it stands so.
    DoesNotRead,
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
    /// in the scope it names. None where that could not be read, as of a comment on a decision whose scope is no
    /// value it can have.
    pub scopes: Option<Vec<PrintedScope>>,
    /// What a message says, and none for any other record.
    pub said: Option<Said>,
}

/// A scope a record holds in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrintedScope {
    pub id: String,
    /// What is read of it, and none where it does not read.
    pub read: Option<ReadScope>,
}

/// What is read of a scope that a record holds in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadScope {
    /// The project it is of, by its id, which may be another than that of the record.
    pub project: String,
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
/// none moves up in its place: what is said after the results counts it. Nor has one a line whose value does not
/// read, and it is named there.
pub fn printed(answer: &Answer, reader: &dyn RecordReader, explain: bool) -> Result<String, LinesError> {
    let printing = Printing { answer, reader, excerpts: Excerpts::new()? };
    let (mut results, mut not_there, mut do_not_read) = (Vec::new(), 0, Vec::new());
    for line in &answer.lines {
        match printing.in_reach(&line.record)? {
            RecordRead::There(record) => {
                results.push(printing.result(line, &record)?);
                if explain {
                    results.extend(explained::placing(&printing, line)?);
                }
            }
            RecordRead::NotThere => not_there += 1,
            RecordRead::DoesNotRead => do_not_read.push(short(&line.record).to_owned()),
        }
    }
    let shown = answer.lines.len() - not_there - do_not_read.len();
    let mut lines = vec![printing.first_line(shown)?];
    if explain {
        lines.extend(explained::leaning(&answer.asked));
    }
    lines.append(&mut results);
    lines.extend(phrases::what_has_no_line(answer.lines.len(), answer.beyond, not_there, &do_not_read));
    if shown == 0 && answer.beyond == 0 {
        lines.extend(phrases::there_may_be_something(
            &answer.words_state,
            answer.filled_whole,
            !do_not_read.is_empty(),
            not_there > 0,
        ));
    }
    Ok(lines.join("\n") + "\n")
}

/// An answer on its way to be printed.
struct Printing<'a> {
    answer: &'a Answer,
    reader: &'a dyn RecordReader,
    excerpts: Excerpts,
}

impl Printing<'_> {
    fn record(&self, record: &str) -> Result<RecordRead, LinesError> {
        self.reader.record(record).map_err(|source| LinesError::Read { record: record.to_owned(), source })
    }

    /// The record `record`. One that is of a project out of reach by now is not there either.
    fn in_reach(&self, record: &str) -> Result<RecordRead, LinesError> {
        let reach = self.answer.asked.reach();
        Ok(match self.record(record)? {
            RecordRead::There(record) if !reach.holds(&record.project) => RecordRead::NotThere,
            read => read,
        })
    }

    fn first_line(&self, shown: usize) -> Result<String, LinesError> {
        let Answer { asked, lines, beyond, more_match, .. } = self.answer;
        let mut scopes = Vec::new();
        for scope in &asked.scopes {
            scopes.push(self.scope_of_the_searcher(scope)?);
        }
        let project = project_called(self.reader, &asked.project)?;
        let mut line = phrases::how_many(shown, lines.len() + beyond, *more_match);
        line += &phrases::where_it_looked(&project, asked.every_project);
        line += &phrases::for_which_kinds(&asked.narrowed_to);
        line += &phrases::for_whom(&asked.by, &scopes);
        if asked.by.what_is_active_is_known() {
            line += &phrases::with_what(&asked.by, &asked.active, &asked.waits_on_the_person_for);
        }
        line += &phrases::degraded(self.answer);
        Ok(line)
    }

    /// What the scope `scope` of the searcher is called: its title, or its reference where that is not there for the
    /// reader or does not read. It is named all the same, or a mistake about it would not show.
    fn scope_of_the_searcher(&self, scope: &str) -> Result<String, LinesError> {
        Ok(match self.record(scope)? {
            RecordRead::There(scope) => on_one_line(&scope.title),
            RecordRead::NotThere | RecordRead::DoesNotRead => short(scope).to_owned(),
        })
    }

    /// The line of one result.
    fn result(&self, line: &AnswerLine, record: &PrintedRecord) -> Result<String, LinesError> {
        // The id of what a comment is on, with what is printed of it unless it does not read. Of one that is out of
        // reach by now nothing is printed here but its reference.
        let reach = self.answer.asked.reach();
        let on = match &line.on_record {
            Some(on) if record.kind == SearchedKind::Comment => match self.record(on)? {
                RecordRead::There(record) if reach.holds(&record.project) => Some((on.as_str(), Some(record))),
                RecordRead::There(_) | RecordRead::DoesNotRead => Some((on.as_str(), None)),
                RecordRead::NotThere => None,
            },
            _ => None,
        };
        let head = match (&record.said, &on) {
            (Some(said), Some((id, Some(on)))) if record.kind == SearchedKind::Comment => {
                phrases::comment_on(Some(on.kind), &self.reference(id, on), &said.day)
            }
            (Some(said), Some((id, None))) if record.kind == SearchedKind::Comment => {
                phrases::comment_on(None, short(id), &said.day)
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
                if let Some((_, Some(on))) = &on {
                    text += &format!("{} · ", self.title(on)?);
                }
                text += &excerpt::of(&self.excerpts, &said.text, words)?;
            }
        }
        if let Some(comment) = &line.comment {
            match self.in_reach(comment)? {
                RecordRead::There(PrintedRecord { said: Some(said), .. }) => {
                    text += &phrases::folded_comment(short(comment), &excerpt::of(&self.excerpts, &said.text, words)?);
                }
                RecordRead::There(_) | RecordRead::NotThere => {}
                RecordRead::DoesNotRead => text += &phrases::folded_comment_that_does_not_read(short(comment)),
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

    /// What a scope of `project` with the title `title` is called: by its title, and by its reference alone where its
    /// project is out of reach, which is said of it. A search in one project prints nothing of what another holds, and
    /// that one may have a scope of the same title as one of this project's.
    fn scope_called(&self, id: &str, project: &str, title: &str) -> String {
        match self.answer.asked.reach().holds(project) {
            true => on_one_line(title),
            false => phrases::of_a_project_out_of_reach(short(id)),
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
