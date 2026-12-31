//! What a walk finds, asked of the database itself.

use super::*;

/// Neither does it ask for more to fill the list, nor does it keep the ids out of the walk, which would cost the more
/// the more there are.
#[test]
fn a_walk_whose_nearest_are_left_out_comes_back_short_and_says_how_many_were_in_reach() -> Checked {
    let folder = MadeUpFolder::new()?;
    let Opened { mut filled, asked } = opened_in(folder.path())?;
    let rows = rows_of(HERE, Task, 400);
    filled.put(&rows)?;
    filled.prepare()?;
    let nearest_sixty: Vec<&str> = rows[..60].iter().map(|row| row.facts.record.as_str()).collect();
    for at_most in [5, 50] {
        for kinds in [EVERY_KIND, &[Task][..]] {
            let within = CandidateBounds { at_most, ..bounds(Some(HERE), kinds) };
            assert_eq!(nearest(&asked, within, &[])?.candidates.len(), at_most as usize, "with none left out");
            let found = nearest(&asked, within, &nearest_sixty)?;
            assert_eq!(found.in_reach, 340);
            let came = in_order(&found);
            assert!(came.len() < at_most as usize, "no others are looked for: {came:?}");
            assert!(!came.iter().any(|record| nearest_sixty.contains(record)), "{came:?}");
        }
    }
    Ok(())
}

/// Numbers that look drawn at random, and are the same in every run.
struct MadeUpNumbers(u64);

impl MadeUpNumbers {
    /// From -1 to 1.
    fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut mixed = self.0;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((mixed ^ (mixed >> 31)) >> 40) as f32 / (1_u32 << 23) as f32 - 1.0
    }

    fn vector(&mut self) -> Result<Vector, Box<dyn Error>> {
        Ok(Vector::of((0..NUMBERS).map(|_| self.next()).collect())?.ok_or("its numbers are not all nothing")?)
    }
}

/// How many of the nearest ten a walk has to find, in a hundred, on the average over the queries. The database draws a
/// graph at random, so no two find the same. A sound one finds nearly all in so small a store. One without its links,
/// or a walk from the wrong end, finds a few.
const FOUND_OF_A_HUNDRED: usize = 90;

/// It guards that the graph is there, is sound and is what a search goes by. How good a search is with a model's
/// vectors it does not say.
#[test]
fn the_walks_find_nearly_all_that_a_comparison_with_the_whole_set_finds() -> Checked {
    let folder = MadeUpFolder::new()?;
    let Opened { mut filled, asked } = opened_in(folder.path())?;
    let mut numbers = MadeUpNumbers(7);
    let row = |n: usize| {
        let (project, kind) = ([HERE, ELSEWHERE][n % 2], [Task, Decision, Comment][n % 3]);
        let row = a_row_at(0, &format!("record-{n}"), project, kind);
        Ok(RecordVector { vector: Some(numbers.vector()?), ..row })
    };
    let rows: Vec<RecordVector> = (0..2_000).map(row).collect::<Result<_, Box<dyn Error>>>()?;
    filled.put(&rows)?;
    filled.prepare()?;
    let queries: Vec<Vector> = (0..40).map(|_| numbers.vector()).collect::<Result<_, _>>()?;

    let kept = asked.index.read()?;
    let (store, held) = kept.open()?;
    assert_eq!(store.in_a_graph()?, rows.len());
    for (project, kinds, walk) in [
        (None, EVERY_KIND, WALK_FOR_EVERY_KIND),
        (Some(HERE), EVERY_KIND, WALK_FOR_EVERY_KIND),
        (None, &[Task][..], WALK_FOR_SOME_KINDS),
        (Some(HERE), &[Task][..], WALK_FOR_SOME_KINDS),
    ] {
        let within = CandidateBounds { at_most: 10, ..bounds(project, kinds) };
        let walked = InReach::of(held, &within, &[]).question.ok_or("some are in reach")?;
        assert_eq!(walked.how, How::Walked(walk));
        let whole = Question { how: How::ComparedWhole, ..walked.clone() };
        let mut found = 0;
        for query in &queries {
            let nearest: HashSet<u64> = store.nearest(query, &whole)?.into_iter().collect();
            assert_eq!(nearest.len(), 10);
            found += store.nearest(query, &walked)?.iter().filter(|number| nearest.contains(number)).count();
        }
        let of_a_hundred = found * 100 / (10 * queries.len());
        assert!(of_a_hundred >= FOUND_OF_A_HUNDRED, "{of_a_hundred} of 100 in {project:?}, {kinds:?}");
    }
    Ok(())
}
