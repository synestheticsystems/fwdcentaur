use super::*;
use crate::testing::fixture;
use crate::testing::made_store::{id, string, MadeStore};

/// The other project of the store.
fn another_project(store: &MadeStore) -> Id32 {
    let project = store.component(PROJECT);
    let mut projects = store.fixture.records.iter().filter(|record| record.memberships.contains(&project));
    projects.find(|record| record.id != store.project).unwrap().id
}

#[test]
fn the_fixtures_records_are_told_by_kind_and_by_project_as_its_readme_counts_them() {
    let store = MadeStore::new();
    let conversion = store.converted();
    let readme = fixture::readme_of("migrated");
    let uuids = [store.project, another_project(&store)].map(|project| conversion.kinds.projects[&project].clone());
    for kind in Kind::ALL {
        let count =
            |uuid: &String| conversion.kinds.each().filter(|(of, project)| (*of, *project) == (kind, uuid)).count();
        let mut counts = [&uuids[0], &uuids[1]].map(count);
        // One of them was undone, and is not carried.
        counts[0] += usize::from(kind == Kind::SessionConversation);
        let line = format!("| {kind} | {} | {} | {} |", counts[0], counts[1], counts[0] + counts[1]);
        assert!(readme.contains(&line), "the README does not say {line}");
    }
}

#[test]
fn a_record_that_names_no_project_that_is_carried_is_refused() {
    let mut store = MadeStore::new();
    let without = store.task(&[("task.project", None)]);
    let task = store.first_in("task");
    let of_a_task = store.task(&[("task.project", id(task))]);
    let refused = store.refused();
    let [Refusal::OfNoProject { record: first, kind: Kind::Task }, Refusal::OfNoProject { record: second, .. }] =
        refused.as_slice()
    else {
        panic!("{refused:?}")
    };
    assert_eq!((*first, *second), (without, of_a_task));
}

#[test]
fn a_repository_whose_two_components_name_two_projects_is_refused_and_one_whose_name_the_same_is_not() {
    for (is_another, refuses) in [(false, false), (true, true)] {
        let mut store = MadeStore::new();
        let project = store.project;
        let placed = if is_another { another_project(&store) } else { project };
        let named = [("repo.project", id(project)), ("placement.project", id(placed))];
        let repository = store.record(&["repo", "git.repository", PLACEMENT], &named, &[]);
        if !refuses {
            assert_eq!(store.converted().kinds.kind(&repository), Some(Kind::Repository));
            continue;
        }
        let refusal = store.refusal();
        let Refusal::OfTwoProjects { record, first, second } = refusal else { panic!("{refusal}") };
        assert_eq!((record, BTreeSet::from([first, second])), (repository, BTreeSet::from([project, placed])));
    }
}

#[test]
fn a_record_of_no_kind_and_one_of_two_are_refused() {
    let mut store = MadeStore::new();
    let of_none = store.record(&["migrated"], &[("migrated.migration", string("tide"))], &[]);
    let task = store.task(&[]);
    store.update(task, &["relation"], &[]);
    let refused = store.refused();
    let [Refusal::OfNoKind { record: first }, Refusal::OfSeveralKinds { record: second }] = refused.as_slice() else {
        panic!("{refused:?}")
    };
    assert_eq!((*first, *second), (of_none, task));
}

#[test]
fn a_project_without_a_uuid_is_refused() {
    let mut store = MadeStore::new();
    let project = store.record(&[PROJECT], &[("project.name", string("quay"))], &[]);
    let refusal = store.refusal();
    assert!(matches!(refusal, Refusal::ProjectWithoutUuid { record } if record == project), "{refusal}");
}

#[test]
fn a_project_whose_texts_do_not_decode_is_refused_and_not_taken_for_one_without_a_uuid() {
    let mut store = MadeStore::new();
    let (nth, fixture) = (store.fixture.index[&store.project], &mut store.fixture);
    fixture.records[nth].state.buffers.iter_mut().find(|(backend, _)| backend == "yrs").unwrap().1 = vec![9];
    let (_, refused) = Kinds::of(&store.fixture, &store.minted, |_| true);
    let of_it =
        |refusal: &Refusal| matches!(refusal, Refusal::ProjectNotRead { record, .. } if *record == store.project);
    assert!(refused.iter().any(of_it), "{refused:?}");
}
