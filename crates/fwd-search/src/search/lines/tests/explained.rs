//! The numbers that are printed when they are asked for.

use super::*;

#[test]
fn no_score_weight_rank_or_position_is_printed_without_explain_and_each_is_with_it() -> Tested {
    let mut quay = at_work()?;
    quay.task("both-cit", "A lantern net")?;
    quay.relate("cites", "both-cit", "decision-12")?;
    quay.put_vector("both-cit", SearchedKind::Task, "lantern")?;
    quay.put_vector("workMine-task", SearchedKind::Task, "lantern oil")?;
    let answer = quay.answer_by_likeness("net D12 lantern", &lead(&[], &WORK), &options())?;
    let plain = printed(&answer, &quay, false)?;
    let explained = printed(&answer, &quay, true)?;
    let added: Vec<&str> = explained.lines().filter(|line| line.starts_with("  ")).collect();
    assert_eq!(
        explained.lines().filter(|line| !line.starts_with("  ")).collect::<Vec<_>>(),
        plain.lines().collect::<Vec<_>>()
    );
    let line = answer.lines.iter().find(|line| line.record == "both-cit").ok_or("a line")?;
    let by = line.placing.as_ref().ok_or("placed")?;
    let share = &by.shares[0];
    assert_eq!((share.carried_by, share.in_reach), (3, 28));
    let expected = [
        "  leaned by 0.33 toward: workMine 0.50".to_owned(),
        "  placed by no ranking: looked up".to_owned(),
        format!("  ranks: words 1, likeness 1, leaning 1; score {:.5}; by text 1", 2.0 / 61.0),
        format!("  shares decision (one link out, cites of workMine): weight {:.3}, carried by 3 of 28", share.weight),
        format!("  lift {:.3}, dial 12: position {:.2}", by.lift, 1.0 - 12.0 * by.lift),
    ];
    assert_eq!(added[..5], expected);
    assert!(plain
        .lines()
        .skip(1)
        .all(|line| !line.contains("0.") && !line.contains("rank") && !line.contains("score")));
    Ok(())
}

#[test]
fn the_decision_in_force_below_one_that_was_looked_up_says_so_where_its_numbers_would_stand() -> Tested {
    let mut quay = Quay::new()?;
    for (id, number) in [("decision-6", 6), ("decision-7", 7), ("decision-8", 8)] {
        quay.decision(id, number, "Nets hang")?;
    }
    quay.relate("supersedes", "decision-8", "decision-7")?;
    quay.relate("supersedes", "decision-8", "decision-6")?;
    quay.hide("decision-6");
    let placed = |quay: &Quay, query| -> Result<Vec<String>, Box<dyn std::error::Error>> {
        let explained = printed(&quay.answer(query, &unbound(&[]), &options())?, quay, true)?;
        Ok(explained.lines().filter(|line| line.starts_with("  ")).map(str::to_owned).collect())
    };
    let looked_up = "  placed by no ranking: looked up";
    assert_eq!(placed(&quay, "D7")?, [looked_up, "  placed by no ranking: it stands for D7"]);
    assert_eq!(placed(&quay, "D7 D6")?, [looked_up, "  placed by no ranking: it stands for D7 and decision"]);
    assert_eq!(placed(&quay, "D7 D8")?, [looked_up, looked_up]);
    Ok(())
}

#[test]
fn a_tie_that_lifts_nothing_is_among_the_numbers_as_no_link_out() -> Tested {
    let mut quay = at_work()?;
    quay.task("stepped0", "A net")?;
    quay.relate("step_of", "workMine-task", "stepped0")?;
    let explained = printed(&quay.answer("net", &lead(&[], &WORK), &options())?, &quay, true)?;
    let numbers: Vec<&str> = explained.lines().filter(|line| line.starts_with("  ")).skip(1).collect();
    assert_eq!(
        numbers,
        [
            "  shares stepped0 (no link out, step_of of workMine): weight 0.000, carried by 1 of 28",
            "  lift 0.000, dial 12: position 1.00"
        ]
    );
    Ok(())
}

/// The numbers printed under the line of `reference`.
fn under(explained: &str, reference: &str) -> Vec<String> {
    let lines = explained.lines().skip_while(|line| !line.starts_with(reference)).skip(1);
    lines.take_while(|line| line.starts_with("  ")).map(str::to_owned).collect()
}

#[test]
fn what_a_record_shares_is_among_the_numbers_with_how_the_searcher_stands_on_it() -> Tested {
    let mut quay = at_work()?;
    quay.task("shares00", "A net")?;
    quay.work_in("shares00", "scope-lanterns")?;
    quay.relate("relates_to", "shares00", "workHers-task")?;
    quay.relate("relates_to", "shares00", "needed00-task")?;
    quay.relate("cites", "shares00", "decision-12")?;
    let waits = ActiveThing { comes_by: ComesBy::WaitsOnThePerson, ..thing("needed00-task", SearchedKind::Task) };
    let active = [WORK[0], WORK[1], waits];
    // One record in another project, so that the searcher's own is not all there is.
    quay.add(VersionedRecord { project: "project-b", ..made_up::task("elsewhere", "Coil") }, "open")?;
    let every = SearchOptions { every_project: true, ..options() };
    let answer = quay.answer("net", &lead(&["scope-lanterns"], &active), &every)?;
    let numbers = under(&printed(&answer, &quay, true)?, "shares00");
    for (thing, standing, carried_by) in [
        ("workHers", "the session's own", 1),
        ("scope-la", "the session's own scope", 1),
        ("needed00", "waited on the person for", 3),
        ("decision", "one link out, cites of workMine", 3),
        ("project-", "the session's own project", 28),
    ] {
        let share = format!("  shares {thing} ({standing}): weight ");
        let found =
            numbers.iter().find(|line| line.starts_with(&share)).unwrap_or_else(|| panic!("{share}: {numbers:#?}"));
        assert!(found.ends_with(&format!(", carried by {carried_by} of 29")), "{found}");
    }
    Ok(())
}

#[test]
fn a_line_that_a_comment_on_its_record_placed_says_whose_numbers_they_are() -> Tested {
    let mut quay = Quay::new()?;
    quay.task("task-001", "Hang up what was mended by the gate at last")?;
    quay.add(message("c0mment1", false, "Net net", [Some("task-001"), None, None]), "")?;
    let numbers = under(&printed(&quay.answer("net gate", &unbound(&[]), &options())?, &quay, true)?, "task-001");
    assert_eq!(numbers[0], "  placed by c0mment1", "{numbers:#?}");
    assert!(numbers[1].starts_with("  ranks: words 1, likeness -, leaning -; score "));
    Ok(())
}

#[test]
fn the_best_match_that_the_cut_would_have_taken_says_that_it_was_kept() -> Tested {
    let mut quay = Quay::new()?;
    quay.scope("scope-lanterns", "Lanterns")?;
    quay.task("best0000", "Net net net")?;
    quay.task("mine0000", "Net of ours")?;
    quay.work_in("mine0000", "scope-lanterns")?;
    quay.task("mine0001", "Net of ours")?;
    quay.work_in("mine0001", "scope-lanterns")?;
    let kept = "; kept as the best match without the session";
    for (limit, is_kept) in [(2, true), (3, false)] {
        let by = SearchOptions { limit, dial: 100.0, ..options() };
        let explained = printed(&quay.answer("net", &unbound(&["scope-lanterns"]), &by)?, &quay, true)?;
        assert_eq!(under(&explained, "best0000").pop().ok_or("numbers")?.ends_with(kept), is_kept, "{explained}");
        assert_eq!(explained.matches(kept).count(), usize::from(is_kept));
    }
    Ok(())
}
