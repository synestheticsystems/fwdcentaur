//! A vote for a scope as the lines an agent reads.

use super::phrases::{self, on_one_line};
use super::{project_called, short, LinesError, RecordRead, RecordReader};
use crate::likeness::scope_vote::ScopeVote;
use crate::SearchedKind;

/// How many scopes are printed at the most.
const MOST: usize = 3;

/// Prints the first scopes of `votes`, three at the most, each with its project and its share of the vote,
/// or one line that says that none got any. A scope that is not there for the reader has no line, nor has one
/// that does not read, and the last line counts the first and names the second.
pub fn printed_vote(votes: &[ScopeVote], reader: &dyn RecordReader) -> Result<String, LinesError> {
    let (mut lines, mut not_there, mut do_not_read) = (Vec::new(), 0, Vec::new());
    for vote in votes.iter().take(MOST) {
        let scope = reader.record(&vote.scope);
        let scope = match scope.map_err(|source| LinesError::Read { record: vote.scope.clone(), source })? {
            RecordRead::There(scope) => scope,
            RecordRead::NotThere => {
                not_there += 1;
                continue;
            }
            RecordRead::DoesNotRead => {
                do_not_read.push(phrases::kind_and_name(SearchedKind::Scope, short(&vote.scope)));
                continue;
            }
        };
        let project = project_called(reader, &scope.project)?;
        lines.push(phrases::voted_for(&on_one_line(&scope.title), &project, vote));
    }
    lines.extend(phrases::scopes_without_a_line(not_there, &do_not_read));
    if lines.is_empty() {
        lines.push(phrases::NO_VOTE.to_owned());
    }
    Ok(lines.join("\n") + "\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keeping::search_index::made_up::Tested;
    use crate::search::lines::made_up::Quay;

    fn vote(scope: &str, of_the_vote: f64) -> ScopeVote {
        ScopeVote { scope: scope.to_owned(), of_the_vote }
    }

    fn quay() -> Result<Quay, Box<dyn std::error::Error>> {
        let mut quay = Quay::new()?;
        for (scope, title) in [("lanterns", "Lanterns"), ("sails", "Sails"), ("ropes", "Ropes"), ("nets", "Nets")] {
            quay.scope(scope, title)?;
        }
        Ok(quay)
    }

    #[test]
    fn three_lines_are_printed_at_the_most_and_one_line_says_when_no_scope_got_a_vote() -> Tested {
        let quay = quay()?;
        let votes = [vote("sails", 0.556), vote("ropes", 0.3), vote("nets", 0.14), vote("lanterns", 0.004)];
        assert_eq!(
            printed_vote(&votes, &quay)?,
            "scope Sails in Harbour · 56% of the vote of the nearest tasks that are worked in a scope\n\
             scope Ropes in Harbour · 30% of the vote of the nearest tasks that are worked in a scope\n\
             scope Nets in Harbour · 14% of the vote of the nearest tasks that are worked in a scope\n"
        );
        assert_eq!(
            printed_vote(&votes[3..], &quay)?,
            "scope Lanterns in Harbour · under 1% of the vote of the nearest tasks that are worked in a scope\n"
        );
        assert_eq!(printed_vote(&[], &quay)?, "none of the nearest records is a task that is worked in a scope\n");
        Ok(())
    }

    #[test]
    fn a_scope_the_reader_does_not_have_is_counted_and_leaves_its_line_empty() -> Tested {
        let mut quay = quay()?;
        quay.hide("sails");
        let votes = [vote("sails", 0.4), vote("ropes", 0.3), vote("nets", 0.2), vote("lanterns", 0.1)];
        let lines = printed_vote(&votes, &quay)?;
        assert_eq!(lines.lines().count(), 3, "no fourth takes its place: {lines}");
        assert!(lines.ends_with("\nfwd: 1 scope that got a vote is no longer there\n"), "{lines}");
        assert_eq!(printed_vote(&votes[..1], &quay)?, "fwd: 1 scope that got a vote is no longer there\n");
        quay.hide("ropes");
        assert_eq!(printed_vote(&votes[..2], &quay)?, "fwd: 2 scopes that got a vote are no longer there\n");
        Ok(())
    }

    #[test]
    fn a_scope_that_does_not_read_is_named_and_not_counted_with_those_that_are_gone() -> Tested {
        let mut quay = quay()?;
        quay.does_not_read.insert("sails".to_owned());
        quay.hide("nets");
        let votes = [vote("sails", 0.4), vote("nets", 0.3)];
        let last = "fwd: 1 scope that got a vote is no longer there; scope sails got a vote and could not be read\n";
        assert_eq!(printed_vote(&votes, &quay)?, last);
        Ok(())
    }

    #[test]
    fn a_reader_that_fails_ends_the_vote_with_its_error() -> Tested {
        let mut quay = quay()?;
        quay.unreadable = Some("sails".to_owned());
        let printed = printed_vote(&[vote("sails", 0.4)], &quay);
        assert!(matches!(&printed, Err(LinesError::Read { record, .. }) if record == "sails"), "{printed:?}");
        Ok(())
    }
}
