//! What the query names by its address stands above the ranking.

use super::*;
use crate::search::candidates::NamedBy;

#[test]
fn what_is_looked_up_stands_first_and_takes_a_line_and_no_rank() -> Tested {
    let mut scratch = with_tasks(&["task-a", "task-b", "task-c", "task-up"])?;
    scratch.relate("worked_in", "task-c", "scope-quay")?;
    let found = BroughtForward { looked_up: by_number(&["task-up"]), ..by_words(&["task-a", "task-b", "task-c"]) };
    let ordered = order(&scratch, &found, &unbound(&["scope-quay"]), &SearchOptions { limit: 3, ..everything() })?;
    assert_eq!(records(&ordered.lines), ["task-up", "task-c", "task-a"], "it takes one of the three lines");
    assert_eq!(ordered.beyond, 1);
    let up = &ordered.lines[0];
    assert!(up.asked_for == Some(NamedBy::Number) && up.placing.is_none());
    let ranks: Vec<usize> = ordered.lines.iter().flat_map(|line| &line.placing).map(|by| by.rank_by_text).collect();
    assert_eq!(ranks, [3, 1], "and no rank from the others");
    Ok(())
}

#[test]
fn a_superseded_decision_asked_for_by_its_number_stands_first_and_the_one_in_force_next() -> Tested {
    let mut scratch = with_decisions()?;
    scratch.relate("supersedes", "decision-8", "decision-7")?;
    scratch.relate("supersedes", "decision-8", "decision-9")?;
    // The one in force is brought forward as well, and so is another that it replaced.
    let brought = by_words(&["decision-8", "task-a", "decision-9", "task-b"]);
    let found = BroughtForward { looked_up: by_number(&["decision-7"]), ..brought };
    let ordered = order(&scratch, &found, &unbound(&[]), &everything())?;
    assert_eq!(records(&ordered.lines), ["decision-7", "decision-8", "task-a", "task-b"]);
    assert_eq!(ordered.lines[0].replaces, NONE);
    assert_eq!(ordered.lines[1].replaces, ["decision-7", "decision-9"]);
    assert!(ordered.lines[1].placing.is_none() && ordered.lines[1].asked_for.is_none());

    let one = order(&scratch, &found, &unbound(&[]), &SearchOptions { limit: 1, ..everything() })?;
    assert_eq!(records(&one.lines), ["decision-7", "decision-8"], "the cut does not part them");
    assert_eq!(one.beyond, 2);

    for both in [["decision-8", "decision-7"], ["decision-7", "decision-8"]] {
        let asked = BroughtForward { looked_up: by_number(&both), joined: Vec::new() };
        let ordered = order(&scratch, &asked, &unbound(&[]), &everything())?;
        assert_eq!(records(&ordered.lines), both, "none has two lines");
        assert_eq!(line(&ordered, "decision-8").replaces, ["decision-7"]);
        assert!(ordered.lines.iter().all(|line| line.asked_for.is_some()), "each was asked for");
    }
    Ok(())
}

#[test]
fn a_comment_on_what_was_looked_up_keeps_a_line_of_its_own() -> Tested {
    let mut scratch = with_decisions()?;
    scratch.relate("supersedes", "decision-8", "decision-7")?;
    scratch.hand_in(&on_decision("comment-a", "decision-8"))?;
    let brought = by_words(&["comment-a", "decision-8"]);
    let found = BroughtForward { looked_up: by_number(&["decision-7"]), ..brought };
    let ordered = order(&scratch, &found, &unbound(&[]), &everything())?;
    assert_eq!(records(&ordered.lines), ["decision-7", "decision-8", "comment-a"]);
    assert_eq!(ordered.lines[2].what_became_of_its_decision, None, "it is on the one in force");
    Ok(())
}

#[test]
fn where_lookups_hold_every_printed_line_the_best_match_takes_none() -> Tested {
    let scratch = with_tasks(&["task-a", "up-1", "up-2", "up-3"])?;
    let looked_up = by_number(&["up-1", "up-2", "up-3"]);
    let found = BroughtForward { looked_up, ..by_words(&["task-a"]) };
    let ordered = order(&scratch, &found, &unbound(&[]), &SearchOptions { limit: 2, ..everything() })?;
    assert_eq!(records(&ordered.lines), ["up-1", "up-2"]);
    assert_eq!(ordered.beyond, 2);
    Ok(())
}
