//! A vote for a scope as the lines an agent reads.

use super::phrases::{self, on_one_line};
use super::{project_called, LinesError, RecordReader};
use crate::scope_vote::ScopeVote;

/// How many scopes are printed at the most.
const MOST: usize = 3;

/// Prints the first scopes of `votes`, three at the most, each with its project and its share of the vote,
/// or one line that says that none got any. A scope that is not there for the reader has no line, and the
/// last line counts it.
pub fn printed_vote(votes: &[ScopeVote], reader: &dyn RecordReader) -> Result<String, LinesError> {
    let (mut lines, mut not_there) = (Vec::new(), 0);
    for vote in votes.iter().take(MOST) {
        let scope = reader.record(&vote.scope);
        let Some(scope) = scope.map_err(|source| LinesError::Read { record: vote.scope.clone(), source })? else {
            not_there += 1;
            continue;
        };
        let project = project_called(reader, &scope.project)?;
        lines.push(phrases::voted_for(&on_one_line(&scope.title), &project, vote));
    }
    if not_there > 0 {
        lines.push(phrases::scopes_not_there(not_there));
    } else if lines.is_empty() {
        lines.push(phrases::NO_VOTE.to_owned());
    }
    Ok(lines.join("\n") + "\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::search::lines::made_up::Quay;
    use crate::search_index::made_up::Tested;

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
        assert!(lines.ends_with("\nfwd: 1 scope that got a vote could not be read here\n"), "{lines}");
        assert_eq!(printed_vote(&votes[..1], &quay)?, "fwd: 1 scope that got a vote could not be read here\n");
        quay.hide("ropes");
        assert_eq!(printed_vote(&votes[..2], &quay)?, "fwd: 2 scopes that got a vote could not be read here\n");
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
