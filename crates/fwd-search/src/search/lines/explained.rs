//! The numbers behind a line, printed only when they are asked for, with the few words that name them.

use super::phrases::listed;
use super::reasons::called;
use super::{short, LinesError, Printing};
use crate::search::answer::{AnswerLine, Asked};
use crate::search::order::lift::{Share, Standing};

fn rank(rank: Option<u32>) -> String {
    rank.map_or("-".to_owned(), |rank| rank.to_string())
}

/// What the query leaned toward and how far, under the first line, and none when it did not lean.
pub(super) fn leaning(asked: &Asked) -> Option<String> {
    let toward: Vec<String> =
        asked.leaned_toward.iter().map(|(record, likeness)| format!("{} {likeness:.2}", short(record))).collect();
    (!toward.is_empty()).then(|| format!("  leaned by {:.2} toward: {}", asked.lean, toward.join(", ")))
}

/// What placed `line`, in the lines under it.
pub(super) fn placing(printing: &Printing<'_>, line: &AnswerLine) -> Result<Vec<String>, LinesError> {
    let Some(by) = &line.placing else {
        let why = if line.asked_for.is_some() { "looked up".to_owned() } else { in_whose_place(printing, line)? };
        return Ok(vec![format!("  placed by no ranking: {why}")]);
    };
    let whose = if by.record == line.record { String::new() } else { format!("  placed by {}\n", short(&by.record)) };
    let (words, plain, leaning) = (rank(by.by_words), rank(by.plain), rank(by.leaning));
    let mut lines = vec![format!(
        "{whose}  ranks: words {words}, likeness {plain}, leaning {leaning}; score {:.5}; by text {}",
        by.score, by.rank_by_text
    )];
    lines.extend(by.shares.iter().map(share));
    let kept = if line.is_kept { "; kept as the best match without the session" } else { "" };
    lines
        .push(format!("  lift {:.3}, dial {}: position {:.2}{kept}", by.lift, printing.answer.asked.dial, by.position));
    Ok(lines)
}

/// In whose place the decision of `line` is there: those that were looked up and that it replaced.
fn in_whose_place(printing: &Printing<'_>, line: &AnswerLine) -> Result<String, LinesError> {
    let mut replaced = Vec::new();
    for old in &line.replaces {
        replaced.push(called(printing, old)?.unwrap_or_else(|| short(old).to_owned()));
    }
    Ok(format!("it stands for {}", listed(&replaced)))
}

fn share(share: &Share) -> String {
    let standing = match &share.standing {
        Standing::Project => "the session's own project".to_owned(),
        Standing::Scope => "the session's own scope".to_owned(),
        Standing::Active => "the session's own".to_owned(),
        Standing::WaitsOnThePerson => "waited on the person for".to_owned(),
        Standing::OneLinkOut { from, by } => format!("one link out, {} of {}", by.word(), short(from)),
        Standing::Tied { from, by } => format!("no link out, {} of {}", by.word(), short(from)),
    };
    let Share { thing, weight, carried_by, in_reach, .. } = share;
    format!("  shares {} ({standing}): weight {weight:.3}, carried by {carried_by} of {in_reach}", short(thing))
}
