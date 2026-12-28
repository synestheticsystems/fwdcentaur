//! Ordering what was brought forward for whoever searches.
//!
//! What was looked up stands first. Below it each step moves lines, and another order of the steps would
//! give another answer, so they stand in this one: the dial, by which a record rises for what it shares with
//! the searcher (`SearchOptions::dial`), folding (`placing/folding.rs`), decisions that were replaced
//! (`placing/replaced.rs`), the line of the best match without the session, and the cut.

mod folding;
pub mod replaced;

use super::lift::{lift, StandsOn};
use crate::search::answer::{AnswerLine, Placing};
use crate::search::candidates::joining::{best_without_the_session, Joined};
use crate::search::candidates::LookedUp;
use crate::search::searcher::Searcher;
use crate::search::{SearchError, SearchOptions};
use crate::{SearchIndex, SearchIndexError, SearchedKind};
use replaced::Replaced;
use std::collections::HashSet;

/// What was brought forward for a query, which is what is ordered.
#[derive(Debug, Default)]
pub struct BroughtForward {
    /// The records the query names by their address, in its order.
    pub looked_up: Vec<LookedUp>,
    /// The candidates of words and of likeness, in the order by text.
    pub joined: Vec<Joined>,
}

/// The lines of an answer in their order, cut at the limit.
#[derive(Debug, Default)]
pub struct Ordered {
    pub lines: Vec<AnswerLine>,
    /// How many there are beyond the cut.
    pub beyond: usize,
    /// The scopes that the tasks of the searcher's session are worked in, by their ids. What it waits on the
    /// person for is none of its tasks.
    pub scopes_of_its_tasks: Vec<String>,
}

impl SearchIndex {
    /// Orders what was brought forward for `searcher`, and cuts it at the limit.
    ///
    /// What was looked up stands first, in the query's order, and nothing moves it. A decision among it
    /// that was replaced is followed by the one in force, and the cut does not part the two.
    /// `held_and_on_it` is what the session holds and the messages on it ([`Self::held_and_on_it`]), which take
    /// no lift, or it would rise by its own comments. `options` out of their range are refused.
    pub fn order(
        &self,
        found: &BroughtForward,
        searcher: &Searcher<'_>,
        held_and_on_it: &HashSet<String>,
        options: &SearchOptions<'_>,
    ) -> Result<Ordered, SearchError> {
        options.check()?;
        self.reading_one_state(|| {
            let mut stands_on = StandsOn::of(self, searcher, searcher.reach(options.every_project))?;
            let mut looked_up = self.lines_looked_up(&found.looked_up, searcher, &mut stands_on)?;
            let mut placed =
                self.placed_by_the_dial(&found.joined, searcher, held_and_on_it, &mut stands_on, options.dial)?;
            // What was looked up has its line, and so has the decision in force that comes with it.
            // They go before anything folds: a comment on one of them keeps a line of its own.
            placed.retain(|line| !looked_up.iter().any(|up| up.record == line.record));
            let folded = folding::folded(placed);
            let mut lines = self.with_decisions_in_force(folded, &mut looked_up, searcher, &mut stands_on)?;

            let mut cut = options.limit.min(looked_up.len());
            let parted =
                |cut: usize| looked_up.get(cut)?.replaces.first().filter(|old| **old == looked_up[cut - 1].record);
            if cut > 0 && parted(cut).is_some() {
                cut += 1;
            }
            let printed = options.limit.saturating_sub(cut);
            keep_a_line(&mut lines, printed, best_without_the_session(&found.joined));

            let beyond = looked_up.len() - cut + lines.len().saturating_sub(printed);
            looked_up.truncate(cut);
            lines.truncate(printed);
            looked_up.append(&mut lines);
            for line in &mut looked_up {
                if let Some(on) = &line.on_record {
                    line.what_became_of_its_decision = replaced::what_became_of(self, on)?;
                }
            }
            Ok(Ordered { lines: looked_up, beyond, scopes_of_its_tasks: stands_on.scopes_of_its_tasks() })
        })
    }

    /// A line for each record looked up, and after a decision that was replaced one for the decision in
    /// force. None has two.
    fn lines_looked_up<'a>(
        &'a self,
        looked_up: &[LookedUp],
        searcher: &Searcher<'a>,
        stands_on: &mut StandsOn<'a>,
    ) -> Result<Vec<AnswerLine>, SearchIndexError> {
        let mut lines: Vec<AnswerLine> = Vec::new();
        for LookedUp { record, named_by } in looked_up {
            // Its line may be there already, as that of the decision in force after one named before it.
            if let Some(line) = lines.iter_mut().find(|line| line.record == *record) {
                line.asked_for = line.asked_for.or(Some(*named_by));
                continue;
            }
            let Some(line) = self.line_for(record, searcher, stands_on)? else { continue };
            let became = self.what_became_of_it(&line)?;
            let replacements_go_round = became == Some(Replaced::GoesRound);
            lines.push(AnswerLine { asked_for: Some(*named_by), replacements_go_round, ..line });
            let Some(Replaced::By(in_force)) = became else { continue };
            if let Some(line) = lines.iter_mut().find(|line| line.record == in_force) {
                line.replaces.push(record.clone());
            } else if let Some(line) = self.line_for(&in_force, searcher, stands_on)? {
                lines.push(AnswerLine { replaces: vec![record.clone()], ..line });
            }
        }
        Ok(lines)
    }

    /// A line for each of `joined`, in the order of its rank by text less `dial` times its lift. What is
    /// among `held_and_on_it` takes no lift.
    fn placed_by_the_dial<'a>(
        &'a self,
        joined: &[Joined],
        searcher: &Searcher<'a>,
        held_and_on_it: &HashSet<String>,
        stands_on: &mut StandsOn<'a>,
        dial: f64,
    ) -> Result<Vec<AnswerLine>, SearchIndexError> {
        let mut placed = Vec::new();
        for (rank_by_text, found) in (1..).zip(joined) {
            // One that was taken out since it was brought forward has no line.
            let Some(line) = self.line_for(&found.record, searcher, stands_on)? else { continue };
            let lift = if held_and_on_it.contains(&found.record) { 0.0 } else { lift(&line.shares) };
            let position = rank_by_text as f64 - dial * lift;
            let placing = Placing {
                record: found.record.clone(),
                by_words: found.by_words,
                plain: found.plain,
                leaning: found.leaning,
                score: found.score,
                rank_by_text,
                shares: line.shares.clone(),
                lift,
                position,
            };
            placed.push((position, AnswerLine { placing: Some(placing), ..line }));
        }
        // The sort keeps those of one position in their order by text.
        placed.sort_by(|a, b| a.0.total_cmp(&b.0));
        Ok(placed.into_iter().map(|(_, line)| line).collect())
    }

    /// `lines` with each decision that was replaced yielding its line to the one in force, which has
    /// one line at the better place of the two. One that already has a line among `looked_up` takes no
    /// second. Where none is in force, since the replacements go round, each keeps its own.
    fn with_decisions_in_force<'a>(
        &'a self,
        lines: Vec<AnswerLine>,
        looked_up: &mut [AnswerLine],
        searcher: &Searcher<'a>,
        stands_on: &mut StandsOn<'a>,
    ) -> Result<Vec<AnswerLine>, SearchIndexError> {
        let mut yielded: Vec<AnswerLine> = Vec::new();
        for line in lines {
            let (line, in_force) = match self.what_became_of_it(&line)? {
                Some(Replaced::By(in_force)) => (line, Some(in_force)),
                Some(Replaced::GoesRound) => (AnswerLine { replacements_go_round: true, ..line }, None),
                None => (line, None),
            };
            let whose = in_force.as_ref().unwrap_or(&line.record);
            let has_a_line = looked_up.iter_mut().chain(&mut yielded).find(|other| other.record == *whose);
            match (has_a_line, in_force) {
                (None, None) => yielded.push(line),
                (None, Some(in_force)) => {
                    let Some(own) = self.line_for(&in_force, searcher, stands_on)? else { continue };
                    let mut covers = line.covers;
                    covers.push(line.record.clone());
                    yielded.push(AnswerLine { replaces: vec![line.record], covers, placing: line.placing, ..own });
                }
                (Some(other), in_force) => {
                    if in_force.is_some() {
                        other.replaces.push(line.record.clone());
                        other.covers.push(line.record);
                    } else {
                        // The decision in force, below one that it replaced.
                        other.comment = other.comment.take().or(line.comment);
                    }
                    other.covers.extend(line.covers);
                }
            }
        }
        Ok(yielded)
    }

    /// What became of the decision whose line `line` is, and none for one that was not replaced and for
    /// any other record.
    fn what_became_of_it(&self, line: &AnswerLine) -> Result<Option<Replaced>, SearchIndexError> {
        match line.kind {
            SearchedKind::Decision => replaced::what_became_of(self, &line.record),
            _ => Ok(None),
        }
    }

    /// The line of `record` with what is said of it wherever it stands, and none when the search index does not
    /// have it.
    fn line_for<'a>(
        &'a self,
        record: &str,
        searcher: &Searcher<'a>,
        stands_on: &mut StandsOn<'a>,
    ) -> Result<Option<AnswerLine>, SearchIndexError> {
        let Some(indexed) = self.indexed_record(record)? else { return Ok(None) };
        let shares = stands_on.shares(record, &indexed)?;
        Ok(Some(AnswerLine {
            record: record.to_owned(),
            kind: indexed.kind,
            on_record: indexed.on_record,
            what_became_of_its_decision: None,
            asked_for: None,
            replaces: Vec::new(),
            replacements_go_round: false,
            comment: None,
            covers: Vec::new(),
            held_by: searcher.held_by(record),
            waits_on_the_person: searcher.waits_on_the_person_for(record),
            shares,
            holds_a_word: false,
            near: None,
            is_kept: false,
            placing: None,
        }))
    }
}

/// Keeps the line of `best`, the best match without the session, among the first `printed` of `lines`:
/// one that would fall beyond them takes the last of them. It is found by its own record or by one it
/// covers.
fn keep_a_line(lines: &mut Vec<AnswerLine>, printed: usize, best: Option<&Joined>) {
    let Some(best) = best else { return };
    let covers_it = |line: &AnswerLine| line.record == best.record || line.covers.contains(&best.record);
    if let Some(n) = lines.iter().position(covers_it).filter(|n| printed > 0 && *n >= printed) {
        let line = lines.remove(n);
        lines.insert(printed - 1, AnswerLine { is_kept: true, ..line });
    }
}

#[cfg(test)]
mod tests;
