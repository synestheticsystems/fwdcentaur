//! What a reply says of a list that is shorter than it could have been.

use super::*;
use fwd_core::search_contract::modules::vector_index::FillVectorIndex;

/// How many places the reply says stayed empty in the plain list and in the leaning one.
fn short_by(ask: &LikenessAsk, vectors: &ComparesAll) -> Result<(u32, u32), LikenessFailure> {
    answer(ask, vectors).map(|found| (found.plain_short_by, found.leaning_short_by))
}

#[test]
fn each_list_says_how_many_of_its_places_a_record_in_reach_could_have_filled() -> Tested {
    let vectors = ComparesAll::holding(&LANTERNS_AND)?;
    // Of the two nearest to the plain query one is left out, and of those to the leaning one both.
    let ask = LikenessAsk {
        at_most: 2,
        left_out: ids(&["lantern"]),
        lean: 0.9,
        lean_toward: ids(&["work-rope"]),
        left_out_of_the_leaning: ids(&["work-rope", "lantern-rope"]),
        ..an_ask()
    };
    let does_not_lean = LikenessAsk { lean: 0.0, lean_toward: Vec::new(), ..ask.clone() };
    assert_eq!(short_by(&ask, &vectors)?, (0, 0));
    vectors.comes_back_short.set(true);
    let found = answer(&ask, &vectors)?;
    assert_eq!((found.plain, found.leaning), (ids(&["lantern-rope"]), vec![]));
    assert_eq!((found.plain_short_by, found.leaning_short_by), (1, 2));
    assert_eq!(short_by(&does_not_lean, &vectors)?, (1, 0), "a list that was not asked for is not short");
    Ok(())
}

#[test]
fn a_list_that_holds_all_there_is_in_reach_is_not_short_of_what_was_asked_for() -> Tested {
    let vectors = ComparesAll::holding(&LANTERNS_AND)?;
    let ask = LikenessAsk {
        left_out: ids(&["lantern"]),
        lean: 0.5,
        lean_toward: ids(&["work-rope"]),
        left_out_of_the_leaning: ids(&["work-rope"]),
        ..an_ask()
    };
    for comes_back_short in [false, true] {
        vectors.comes_back_short.set(comes_back_short);
        let found = answer(&ask, &vectors)?;
        assert_eq!((found.plain.len(), found.leaning.len()), (5, 4), "fifty were asked for");
        assert_eq!((found.plain_short_by, found.leaning_short_by), (0, 0));
    }
    Ok(())
}

#[test]
fn a_record_out_of_the_bounds_of_an_ask_changes_neither_count_of_what_came_back_short() -> Tested {
    // Fewer are in reach than are asked for, so that one more that was counted would show.
    let ask = LikenessAsk {
        kinds: vec![SearchedKind::Task],
        at_most: 3,
        left_out: ids(&["task-a", "task-b"]),
        lean: 0.3,
        lean_toward: ids(&["task-d"]),
        ..an_ask()
    };
    let tasks = [
        ("task-a", "lantern"),
        ("task-b", "lantern lantern rope"),
        ("task-c", "lantern rope"),
        ("task-d", "lantern rope rope"),
    ];
    for (comes_back_short, short) in [(false, (0, 0)), (true, (1, 1))] {
        for (what, project, kind) in [
            ("of another project", "project-b", SearchedKind::Task),
            ("of another kind", PROJECT, SearchedKind::Decision),
        ] {
            let vectors = ComparesAll::holding(&tasks)?;
            vectors.comes_back_short.set(comes_back_short);
            assert_eq!(short_by(&ask, &vectors)?, short, "without it");
            vectors.hold("out-of-bounds", kind, counted("lantern"))?;
            let mut filling = &vectors;
            filling.change_facts("out-of-bounds", project, kind)?;
            assert_eq!(short_by(&ask, &vectors)?, short, "with one {what}");
        }
    }
    Ok(())
}
