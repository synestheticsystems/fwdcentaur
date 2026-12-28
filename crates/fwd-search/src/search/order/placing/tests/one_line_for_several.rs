//! Records that have one line between them, a decision and those it replaced, a record and its comments; and
//! one that has none.

use super::*;

#[test]
fn a_replaced_decision_and_the_one_in_force_have_one_line_and_it_names_the_old_one() -> Tested {
    let mut scratch = with_decisions()?;
    scratch.relate("supersedes", "decision-8", "decision-7")?;
    for brought in [["decision-7", "task-a", "decision-8"], ["decision-8", "task-a", "decision-7"]] {
        let ordered = order(&scratch, &by_words(&brought), &unbound(&[]), &everything())?;
        assert_eq!(records(&ordered.lines), ["decision-8", "task-a"], "at the better of their places");
        assert_eq!(ordered.lines[0].replaces, ["decision-7"]);
        assert_eq!(ordered.lines[0].covers, ["decision-7"]);
    }
    Ok(())
}

#[test]
fn a_replaced_decision_yields_its_line_to_a_replacement_that_was_not_brought_forward() -> Tested {
    let mut scratch = with_decisions()?;
    scratch.relate("supersedes", "decision-8", "decision-7")?;
    let ordered = order(&scratch, &by_words(&["task-a", "decision-7", "task-b"]), &unbound(&[]), &everything())?;
    assert_eq!(records(&ordered.lines), ["task-a", "decision-8", "task-b"]);
    let stands = &ordered.lines[1];
    assert_eq!(stands.replaces, ["decision-7"]);
    assert_eq!(stands.placing.as_ref().map(|by| by.record.as_str()), Some("decision-7"), "it stands by its numbers");
    Ok(())
}

#[test]
fn a_decision_replaced_twice_yields_to_the_one_in_force() -> Tested {
    let mut scratch = with_decisions()?;
    scratch.relate("supersedes", "decision-8", "decision-7")?;
    scratch.relate("supersedes", "decision-9", "decision-8")?;
    let found = by_words(&["decision-7", "task-a", "decision-8"]);
    let ordered = order(&scratch, &found, &unbound(&[]), &everything())?;
    assert_eq!(records(&ordered.lines), ["decision-9", "task-a"]);
    assert_eq!(ordered.lines[0].replaces, ["decision-7", "decision-8"]);
    Ok(())
}

#[test]
fn each_decision_of_a_loop_of_replacements_keeps_its_own_line_and_takes_no_answer_from_the_others() -> Tested {
    let mut scratch = with_decisions()?;
    scratch.relate("supersedes", "decision-8", "decision-7")?;
    scratch.relate("supersedes", "decision-9", "decision-8")?;
    scratch.relate("supersedes", "decision-8", "decision-9")?;
    let brought = ["decision-7", "task-a", "decision-8", "decision-9"];
    let goes_round =
        |ordered: &Ordered| -> Vec<bool> { ordered.lines.iter().map(|line| line.replacements_go_round).collect() };
    let ordered = order(&scratch, &by_words(&brought), &unbound(&[]), &everything())?;
    assert_eq!(records(&ordered.lines), brought);
    assert_eq!(goes_round(&ordered), [true, false, true, true]);
    assert!(ordered.lines.iter().all(|line| line.replaces.is_empty()));

    let looked_up = BroughtForward { looked_up: by_number(&["decision-9", "decision-7"]), joined: Vec::new() };
    let ordered = order(&scratch, &looked_up, &unbound(&[]), &everything())?;
    assert_eq!(records(&ordered.lines), ["decision-9", "decision-7"]);
    assert_eq!(goes_round(&ordered), [true, true]);
    Ok(())
}

#[test]
fn comments_fold_under_what_they_are_on_and_a_question_keeps_its_line() -> Tested {
    let mut scratch = with_tasks(&["task-a", "task-b", "task-c"])?;
    for (id, task) in
        [("best-on-a", "task-a"), ("next-on-a", "task-a"), ("best-on-b", "task-b"), ("next-on-b", "task-b")]
    {
        scratch.hand_in(&made_up::comment_on_task(id, id, task))?;
    }
    let on_a = About { task: Some("task-a"), ..About::default() };
    scratch.hand_in(&made_up::about(made_up::question("question-on-a", "Which?"), on_a))?;
    scratch.hand_in(&reply("answer", "question-on-a"))?;
    scratch.hand_in(&reply("reply-to-a-comment", "best-on-a"))?;

    let found = by_words(&[
        "best-on-a",
        "best-on-b",
        "task-c",
        "next-on-b",
        "question-on-a",
        "next-on-a",
        "answer",
        "task-a",
        "reply-to-a-comment",
    ]);
    let ordered = order(&scratch, &found, &unbound(&[]), &everything())?;
    assert_eq!(records(&ordered.lines), ["task-a", "best-on-b", "task-c", "question-on-a"]);
    let on_a = line(&ordered, "task-a");
    assert_eq!(on_a.comment.as_deref(), Some("best-on-a"));
    assert_eq!(on_a.covers, ["next-on-a", "best-on-a", "reply-to-a-comment"]);
    assert_eq!(on_a.placing.as_ref().map(|by| by.rank_by_text), Some(1), "at the best comment's place");
    let on_b = line(&ordered, "best-on-b");
    assert_eq!((on_b.comment.as_deref(), &on_b.covers[..]), (None, &["next-on-b".to_owned()][..]));
    assert_eq!(line(&ordered, "question-on-a").comment.as_deref(), Some("answer"));

    // A task that stands above its comment has the comment too.
    let ordered = order(&scratch, &by_words(&["task-b", "next-on-b", "best-on-b"]), &unbound(&[]), &everything())?;
    assert_eq!(records(&ordered.lines), ["task-b"]);
    assert_eq!(ordered.lines[0].comment.as_deref(), Some("next-on-b"));
    Ok(())
}

#[test]
fn the_line_of_a_comment_on_a_replaced_decision_knows_which_one_is_in_force() -> Tested {
    let mut scratch = with_decisions()?;
    scratch.relate("supersedes", "decision-8", "decision-7")?;
    scratch.relate("supersedes", "decision-9", "decision-8")?;
    scratch.hand_in(&on_decision("comment-a", "decision-7"))?;
    let ordered = order(&scratch, &by_words(&["comment-a"]), &unbound(&[]), &everything())?;
    assert_eq!(records(&ordered.lines), ["comment-a"]);
    assert_eq!(ordered.lines[0].what_became_of_its_decision, Some(Replaced::By("decision-9".into())));
    // Once they go round, none is in force in its place.
    scratch.relate("supersedes", "decision-7", "decision-9")?;
    let ordered = order(&scratch, &by_words(&["comment-a"]), &unbound(&[]), &everything())?;
    assert_eq!(ordered.lines[0].what_became_of_its_decision, Some(Replaced::GoesRound));
    Ok(())
}

#[test]
fn a_record_taken_out_since_it_was_brought_forward_has_no_line() -> Tested {
    let scratch = with_tasks(&["task-a"])?;
    let found = BroughtForward { looked_up: by_number(&["gone-too"]), ..by_words(&["gone", "task-a"]) };
    let ordered = order(&scratch, &found, &unbound(&[]), &everything())?;
    assert_eq!(records(&ordered.lines), ["task-a"]);
    Ok(())
}

#[test]
fn the_decision_in_force_below_one_it_replaced_brings_its_comment_and_covers_what_stood_under_both() -> Tested {
    let mut scratch = with_decisions()?;
    scratch.relate("supersedes", "decision-8", "decision-7")?;
    scratch.hand_in(&on_decision("on-7", "decision-7"))?;
    scratch.hand_in(&on_decision("on-8", "decision-8"))?;
    let brought = by_words(&["decision-7", "on-7", "decision-8", "on-8"]);
    let ordered = order(&scratch, &brought, &unbound(&[]), &everything())?;
    assert_eq!(records(&ordered.lines), ["decision-8"]);
    assert_eq!(ordered.lines[0].comment.as_deref(), Some("on-8"), "the one on the decision that is printed");
    let mut covers = ordered.lines[0].covers.clone();
    covers.sort();
    assert_eq!(covers, ["decision-7", "on-7", "on-8"]);
    Ok(())
}

#[test]
fn two_comments_that_are_on_each_other_each_keep_a_line() -> Tested {
    let mut scratch = with_tasks(&["task-a"])?;
    // fwd makes none, and a store that was mended by hand may hold them.
    scratch.hand_in(&reply("comment-a", "comment-b"))?;
    scratch.hand_in(&reply("comment-b", "comment-a"))?;
    let ordered = order(&scratch, &by_words(&["comment-a", "comment-b", "task-a"]), &unbound(&[]), &everything())?;
    assert_eq!(records(&ordered.lines), ["comment-a", "comment-b", "task-a"]);
    Ok(())
}
