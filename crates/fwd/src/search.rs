//! Searching fwd's records by their words and by what they are tied to, from where whoever asks works.
//!
//! The crate `fwd-search` finds and prints, and knows neither a session nor the store. What it must be told of the two
//! is read here: who searches and what is active for them (`who`), and which records had an id before that the query
//! names (`former_ids`).
//!
//! The daemon keeps the search index, and a search only reads it (`file_of_words`): where it is the file of the daemon
//! that the command joined, or that runs the command for an MCP caller (`words_keeper`), or else the search ends and
//! says why there is no answer (`ended`). One whole search, from who asks to the printed lines, is `answering`.

mod answering;
mod ended;
mod file_of_words;
mod former_ids;
#[cfg(test)]
pub(crate) mod made_up;
mod who;
mod words_keeper;

use crate::{App, Format};
use anyhow::{bail, Result};
use clap::builder::{PossibleValuesParser, RangedU64ValueParser, TypedValueParser};
pub(crate) use ended::Ended;
use fwd_search::search::SearchOptions;
use fwd_search::SearchedKind;
use serde_json::json;

/// The command line, with the quotes that several words need: without them the parser takes the second for a
/// value too many, and this is what it then shows.
pub(crate) const USAGE: &str = "fwd search '<words>' [--limit <N>] [--kind <KIND>]... [--all-projects] [--explain]";

/// The command's short help, which is all that the tool's catalog shows of it.
pub(crate) const ABOUT: &str =
    "Find records by their words, in any state, a rejected or repealed one too. Use it before \
     you file or ask: it may be there already";

/// The command's whole help, which names the number of records that a search brings forward as the crate has it.
pub(crate) fn long_about() -> String {
    format!(
        "{ABOUT}.\n\n\
         It finds tasks, decisions, questions, comments, intentions and scopes. Any of the words may match, and a \
         rarer one counts for more. Words that more than half of all records hold are looked for only where the \
         others find nothing. A phrase goes between double quotes. A decision's number (`D35`) and an id, or its \
         first six characters or more, are looked up. What your session works on moves records up. A search brings \
         the best {most} matches forward at the most. The first line says how many there are, or how many at least \
         where more match than that, and what may be missing. Nothing found means that no record there, of the kinds \
         asked for, holds any of the words, in any of their forms: try other words for the same thing, \
         `--all-projects`, or no `--kind`. Where a last line says not to take it that there is nothing, \
         do as it says.\n\n\
         Example:\n  fwd search 'lanterns \"at the quay\"' --kind decision",
        most = SearchOptions::default().candidates
    )
}

/// The whole help of `--limit`, which says how far it reaches.
fn limit_help() -> String {
    format!(
        "How many records are printed at the most, from 1 up. A search brings the best {most} matches forward at the \
         most, so a higher number prints no more of them",
        most = SearchOptions::default().candidates
    )
}

/// What a search is asked for, which is all that a caller may say: who asks is never an argument.
///
/// The short help of each is all that the tool's catalog shows of it. An option's is a few words, since its name says
/// what it does, and the long one says the rest.
#[derive(clap::Args, Clone, Debug)]
pub(crate) struct SearchArgs {
    /// What to look for: words, a phrase between double quotes, a decision's number, or the start of an id.
    ///
    /// On the command line all of it goes between quotes where it is more than one word.
    #[arg(value_name = "WORDS", allow_hyphen_values = true)]
    query: String,
    /// At most.
    #[arg(
        long,
        long_help = limit_help(),
        value_name = "N",
        default_value_t = SearchOptions::default().limit,
        value_parser = from_one_up()
    )]
    limit: usize,
    /// Only these.
    ///
    /// Only records of this kind; once for each. All six unless given.
    #[arg(long = "kind", value_name = "KIND", value_parser = a_kind())]
    kinds: Vec<SearchedKind>,
    /// Anywhere.
    ///
    /// Look in every project of this machine, and not in this one alone. The answer still leans on the project it is
    /// asked from.
    #[arg(long)]
    all_projects: bool,
    /// Show why.
    ///
    /// Print under each line the numbers that placed it.
    #[arg(long)]
    explain: bool,
}

fn from_one_up() -> RangedU64ValueParser<usize> {
    RangedU64ValueParser::new().range(1..)
}

/// A kind by its word, so that the help lists the words, and the tool's schema with it.
fn a_kind() -> impl TypedValueParser<Value = SearchedKind> {
    let kind = |word: String| SearchedKind::of_word(&word).expect("the parser lets through the kinds' own words alone");
    PossibleValuesParser::new(SearchedKind::ALL.map(SearchedKind::word)).map(kind)
}

/// `fwd search`: prints the answer to what was `asked`. In JSON its lines are the same ones, so that whoever reads that
/// has each caution the text has. The tool `search` of an MCP endpoint is this command too, and its answer the JSON.
pub(crate) async fn search(app: &App, asked: &SearchArgs) -> Result<()> {
    let answer = match (&app.client, &app.kept_search_index) {
        (Some(joined), _) => answering::answer(app, joined, asked).await?,
        (None, Some(kept)) => answering::answer(app, kept, asked).await?,
        (None, None) => bail!("this host keeps no search index, so nothing can be searched here"),
    };
    if app.format == Format::Text {
        print!("{answer}");
        return Ok(());
    }
    app.print(json!({ "lines": answer.lines().collect::<Vec<_>>() }))
}
