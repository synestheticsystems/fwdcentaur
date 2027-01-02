//! How a set is asked for, read from the question alone. What the database makes of it is asked in `asking/tests.rs`.

use super::*;
use crate::made_up::{a_row, a_vector, bounds, without_a_vector, NUMBERS};
use crate::store::Building;
use fwd_core::search_contract::modules::vector_index::RecordVector;
use qdrant_edge::external::serde_json::{json, to_value};
use std::error::Error;
use SearchedKind::{Comment, Decision, Task};

const HERE: &str = "project-a";
const ELSEWHERE: &str = "project-b";
const EVERY_KIND: &[SearchedKind] = &SearchedKind::ALL;

const PLAIN: How = How::Walked(Walk { width: 50, looks_past: false });
const LOOKING_PAST: How = How::Walked(Walk { width: 50, looks_past: true });

fn id(project: &str, kind: SearchedKind, number: usize) -> String {
    format!("{}-{number}-of-{project}", kind.word())
}

fn put(held: &mut Held, rows: &[RecordVector]) {
    let points = held.as_points(&rows.iter().collect::<Vec<_>>());
    held.put(&points);
}

/// So many records with a vector of each project and kind.
fn holding(sets: &[(&str, SearchedKind, usize)]) -> Held {
    let mut held = Held::default();
    for (project, kind, count) in sets {
        put(&mut held, &(0..*count).map(|n| a_row(&id(project, *kind, n), project, *kind)).collect::<Vec<_>>());
    }
    held
}

fn asked<'a>(held: &Held, within: CandidateBounds<'a>) -> (usize, Option<(How, By<'a>)>) {
    let InReach { count, question, .. } = InReach::of(held, &within, &[]);
    (count, question.map(|question| (question.how, question.by)))
}

#[test]
fn a_set_is_compared_whole_below_256_and_walked_from_there_on_whatever_makes_it() {
    let joined = || By::ProjectAndKind(vec!["project-a/task".to_owned()]);
    for count in [255, 256, 257] {
        let is_whole = count == 255;
        for (sets, within, walk, by) in [
            (
                [(HERE, Task, count - 55), (HERE, Decision, 55), (ELSEWHERE, Task, 300)],
                bounds(Some(HERE), EVERY_KIND),
                PLAIN,
                By::Project(HERE),
            ),
            (
                [(HERE, Task, count - 55), (ELSEWHERE, Task, 55), (HERE, Decision, 300)],
                bounds(None, &[Task]),
                LOOKING_PAST,
                By::Kinds(vec![Task]),
            ),
            (
                [(HERE, Task, count), (HERE, Decision, 300), (ELSEWHERE, Task, 300)],
                bounds(Some(HERE), &[Task]),
                LOOKING_PAST,
                if is_whole { joined() } else { By::ProjectThenKinds(HERE, vec![Task]) },
            ),
            (
                [(HERE, Task, count - 55), (ELSEWHERE, Task, 30), (ELSEWHERE, Decision, 25)],
                bounds(None, EVERY_KIND),
                PLAIN,
                By::Nothing,
            ),
        ] {
            let how = if is_whole { How::ComparedWhole } else { walk };
            assert_eq!(asked(&holding(&sets), within), (count, Some((how, by))), "{within:?}");
        }
    }
}

#[test]
fn what_is_left_out_is_not_counted_and_the_database_passes_it_over_only_where_it_compares_the_whole_set() {
    let of_the_tasks = |numbers: std::ops::Range<usize>| numbers.map(|n| id(HERE, Task, n)).collect::<Vec<_>>();
    let twice = [of_the_tasks(0..50), of_the_tasks(0..50)].concat();
    let not_in_reach = vec![id(HERE, Decision, 0), id(ELSEWHERE, Task, 0), "blank".to_owned(), "not held".to_owned()];
    for (tasks, left_out, count, are_left_out) in [
        (300, of_the_tasks(0..50), 250, 50),
        (306, of_the_tasks(0..50), 256, 50),
        (305, twice.clone(), 255, 50),
        (306, twice, 256, 50),
        (255, not_in_reach.clone(), 255, 0),
        (256, not_in_reach.clone(), 256, 0),
        (257, [of_the_tasks(3..4), not_in_reach].concat(), 256, 1),
    ] {
        let mut held = holding(&[(HERE, Task, tasks), (HERE, Decision, 20), (ELSEWHERE, Task, 20)]);
        put(&mut held, &[without_a_vector("blank", HERE, Task)]);
        let left_out: Vec<&str> = left_out.iter().map(String::as_str).collect();
        let reached = InReach::of(&held, &bounds(Some(HERE), &[Task]), &left_out);
        assert_eq!((reached.count, reached.left_out.len()), (count, are_left_out), "of {tasks}");
        let question = reached.question.expect("some are in reach");
        let (how, without) =
            if count < 256 { (How::ComparedWhole, reached.left_out) } else { (LOOKING_PAST, Vec::new()) };
        assert_eq!((question.how, question.without), (how, without), "{count} of {tasks}");
    }
}

/// The database reads what waits apart from what is in its graph, and either part here is small enough by itself.
#[test]
fn what_waits_is_counted_together_with_what_is_in_the_graph() {
    let mut held = holding(&[(HERE, Decision, 100), (HERE, Task, 200)]);
    held.built(Building { built: true, in_a_graph: 300 });
    put(&mut held, &(100..355).map(|n| a_row(&id(HERE, Decision, n), HERE, Decision)).collect::<Vec<_>>());
    assert_eq!((held.may_wait(), held.not_ready()), (255, None));
    let by = By::ProjectThenKinds(HERE, vec![Decision]);
    assert_eq!(asked(&held, bounds(Some(HERE), &[Decision])), (355, Some((LOOKING_PAST, by))));
}

#[test]
fn several_kinds_within_a_project_are_counted_together_and_a_small_set_of_them_goes_by_the_joined_facts() {
    let others = [(HERE, Comment, 300), (ELSEWHERE, Task, 300), (ELSEWHERE, Decision, 300)];
    let both = bounds(Some(HERE), &[Decision, Task]);
    let holding_decisions = |count| holding(&[&[(HERE, Task, 100), (HERE, Decision, count)][..], &others[..]].concat());
    let joined = By::ProjectAndKind(vec!["project-a/task".to_owned(), "project-a/decision".to_owned()]);
    assert_eq!(asked(&holding_decisions(155), both), (255, Some((How::ComparedWhole, joined))));
    let by = By::ProjectThenKinds(HERE, vec![Task, Decision]);
    assert_eq!(asked(&holding_decisions(156), both), (256, Some((LOOKING_PAST, by))), "each has fewer by itself");
}

#[test]
fn all_kinds_named_are_every_kind_and_one_named_twice_counts_once() {
    let held = holding(&[(HERE, Task, 200), (HERE, Decision, 200)]);
    let mut backwards = SearchedKind::ALL;
    backwards.reverse();
    let every_kind = (400, Some((PLAIN, By::Project(HERE))));
    assert_eq!(asked(&held, bounds(Some(HERE), &backwards)), every_kind);
    let joined = By::ProjectAndKind(vec!["project-a/task".to_owned()]);
    assert_eq!(asked(&held, bounds(Some(HERE), &[Task, Task])), (200, Some((How::ComparedWhole, joined))));
}

#[test]
fn where_nothing_is_in_reach_there_is_no_question() {
    let held = holding(&[(HERE, Task, 2)]);
    for within in
        [bounds(Some(HERE), &[]), bounds(None, &[]), bounds(Some(ELSEWHERE), EVERY_KIND), bounds(None, &[Decision])]
    {
        assert_eq!(asked(&held, within), (0, None), "{within:?}");
    }
    let all = [id(HERE, Task, 0), id(HERE, Task, 1)];
    let reached = InReach::of(&held, &bounds(Some(HERE), EVERY_KIND), &[&all[0], &all[1]]);
    assert_eq!((reached.count, reached.question), (0, None));
}

/// A longer list would be a wider walk.
#[test]
fn no_more_are_asked_for_than_a_list_may_hold() {
    let held = holding(&[(HERE, Task, 300)]);
    for (at_most, asked_for) in [(3, 3), (50, 50), (51, 50), (1_000, 50)] {
        let within = CandidateBounds { at_most, ..bounds(None, EVERY_KIND) };
        assert_eq!(InReach::of(&held, &within, &[]).question.map(|question| question.at_most), Some(asked_for));
    }
}

#[test]
fn the_database_is_asked_just_what_the_question_says() -> Result<(), Box<dyn Error>> {
    let to = a_vector(NUMBERS, 0).ok_or("it has numbers")?;
    let (project, kind) = (json!({"key": "project", "match": {"value": HERE}}), "kind");
    let any = |fact: &str, values: &[&str]| json!({"key": fact, "match": {"any": values}});
    for (by, without, how, filter) in [
        (By::Nothing, vec![], How::ComparedWhole, json!(null)),
        (By::Nothing, vec![7], How::ComparedWhole, json!({"must_not": [{"has_id": [7]}]})),
        (
            By::ProjectAndKind(vec!["project-a/task".to_owned(), "project-a/scope".to_owned()]),
            vec![7],
            How::ComparedWhole,
            json!({"must": [any("project_and_kind", &["project-a/task", "project-a/scope"])], "must_not": [{"has_id": [7]}]}),
        ),
        (By::Project(HERE), vec![], PLAIN, json!({"must": [project]})),
        (By::Kinds(vec![Task, Comment]), vec![], LOOKING_PAST, json!({"must": [any(kind, &["task", "comment"])]})),
        (
            By::ProjectThenKinds(HERE, vec![Task]),
            vec![],
            LOOKING_PAST,
            json!({"must": [project, any(kind, &["task"])]}),
        ),
    ] {
        let request = Question { by, without, how, at_most: 9 }.request(&to)?;
        assert_eq!((to_value(&request.filter)?, request.limit), (filter, 9));
        let params = request.params.ok_or("it says how")?;
        assert_eq!(params.exact, how == How::ComparedWhole);
        let looks_past = params.acorn.map(|acorn| (acorn.enable, acorn.max_selectivity.map(|share| share.0)));
        let expected = match how {
            How::ComparedWhole => (None, None),
            How::Walked(walk) => (Some(walk.width), walk.looks_past.then_some((true, Some(1.0)))),
        };
        assert_eq!((params.hnsw_ef, looks_past), expected);
    }
    Ok(())
}
