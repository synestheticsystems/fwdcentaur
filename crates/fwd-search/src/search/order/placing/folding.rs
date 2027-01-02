//! Folding: a comment has no line of its own beside the record it is on.

use crate::search::answer::AnswerLine;
use crate::SearchedKind;
use std::collections::{HashMap, HashSet};

/// Folds the comments among `lines` under the records they are on. A record and its comments have one
/// line, at the place of whichever of them stands first. It is the record's own line when the record is
/// among `lines`, with its best comment, and the best comment's when only comments of it are. A
/// question keeps a line of its own.
pub(super) fn folded(lines: Vec<AnswerLine>) -> Vec<AnswerLine> {
    let mut by_line: HashMap<String, usize> = HashMap::new();
    let folds_under = {
        let present: HashMap<&str, &AnswerLine> = lines.iter().map(|line| (line.record.as_str(), line)).collect();
        lines.iter().map(|line| line_of(line, &present)).collect::<Vec<String>>()
    };
    let mut folded: Vec<AnswerLine> = Vec::new();
    for (line, whose) in lines.into_iter().zip(folds_under) {
        match by_line.get(&whose) {
            None => {
                by_line.insert(whose, folded.len());
                folded.push(line);
            }
            Some(n) => {
                let first = &mut folded[*n];
                if line.record == whose {
                    // The record itself, below a comment on it: its line, at the comment's place.
                    let comment = std::mem::replace(first, line);
                    first.placing = comment.placing;
                    first.covers = comment.covers;
                    first.covers.push(comment.record.clone());
                    first.comment = Some(comment.record);
                } else {
                    if first.comment.is_none() && first.record == whose {
                        first.comment = Some(line.record.clone());
                    }
                    first.covers.push(line.record);
                }
            }
        }
    }
    folded
}

/// Whose line `line` belongs in: its own, or for a comment that of the record it is on. A reply to a
/// comment that is itself brought forward goes where that comment goes.
fn line_of(line: &AnswerLine, present: &HashMap<&str, &AnswerLine>) -> String {
    let (mut line, mut met) = (line, HashSet::new());
    while let (SearchedKind::Comment, Some(on)) = (line.kind, &line.on_record) {
        match present.get(on.as_str()) {
            Some(above) if met.insert(on.as_str()) => line = above,
            _ => return on.clone(),
        }
    }
    line.record.clone()
}
