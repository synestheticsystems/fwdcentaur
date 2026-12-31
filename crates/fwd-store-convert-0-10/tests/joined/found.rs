//! Every id by which a record was cited before the conversion, asked of fwd over what was made of the folder.

use std::collections::BTreeSet;

use ankurah::policy::DEFAULT_CONTEXT;
use ankurah::{EntityId, View};
use ankurah_commons::cognition::IntentionView;
use ankurah_commons::git::RepositoryView;
use ankurah_commons::text::QuotationView;
use ankurah_storage_sqlite::SqliteStorageEngine;
use fwd_core::durable;
use fwd_core::former_ids::FormerIds;
use fwd_core::model::*;
use fwd_core::ops::{self, Kind};
use fwd_core::project_graph::{Followed, NodeGraph, ProjectGraph, RecordViews};
use fwd_store_convert_0_10::files::sqlite::open_immutable;
use tempfile::TempDir;

use super::*;

/// How many of an id's first characters people cite it by.
const CITED_LENGTH: usize = 8;

/// The kinds of record whose ids the command line takes.
const TYPED: [Kind; 9] = [
    Kind::Task,
    Kind::Message,
    Kind::Decision,
    Kind::Scope,
    Kind::Anchor,
    Kind::Relation,
    Kind::Notification,
    Kind::Principal,
    Kind::Intention,
];

/// The records that fwd lists in every project, by how it finds one by an id that it had.
#[derive(Default)]
struct Listed {
    /// By an id that someone types.
    typed: BTreeSet<EntityId>,
    /// By one that another record holds.
    quotations: BTreeSet<EntityId>,
    repositories: BTreeSet<EntityId>,
    conversations: BTreeSet<EntityId>,
    /// By none: nothing names one of these by its id.
    never_named: BTreeSet<EntityId>,
}

async fn ids<R: RecordViews>(project: &ProjectGraph) -> Vec<EntityId> {
    project.all::<R>().await.unwrap().iter().map(|record| record.own().id()).collect()
}

impl Listed {
    async fn of(projects: &[ProjectGraph]) -> Self {
        let mut listed = Self::default();
        for project in projects {
            listed.typed.extend(ids::<TaskView>(project).await);
            listed.typed.extend(ids::<(PlacementView, MessageRoutingView)>(project).await);
            listed.typed.extend(ids::<DecisionView>(project).await);
            listed.typed.extend(ids::<ScopeView>(project).await);
            listed.typed.extend(ids::<CodeAnchorView>(project).await);
            listed.typed.extend(ids::<RelationView>(project).await);
            listed.typed.extend(ids::<NotificationView>(project).await);
            listed.typed.extend(ids::<PrincipalView>(project).await);
            listed.typed.extend(ids::<(PlacementView, IntentionView)>(project).await);
            listed.quotations.extend(ids::<(PlacementView, QuotationView)>(project).await);
            listed.repositories.extend(ids::<(PlacementView, RepositoryView)>(project).await);
            listed.conversations.extend(ids::<SessionConversationView>(project).await);
            listed.never_named.extend(ids::<FormerIdView>(project).await);
            listed.never_named.insert(project.record());
        }
        listed
    }

    /// Whether anyone or anything names `record` by its id.
    fn is_named(&self, record: &EntityId) -> bool {
        let by_an_id = [&self.typed, &self.quotations, &self.repositories, &self.conversations];
        by_an_id.iter().any(|records| records.contains(record))
    }
}

async fn followed<R: RecordViews>(project: &ProjectGraph, id: &str) -> Option<EntityId> {
    match project.follow::<R>(id.parse().unwrap()).await.unwrap() {
        Followed::Held { record, .. } => Some(record),
        Followed::NotHeld => None,
    }
}

/// Asks fwd, in each of `projects`, for the record that had the id `cited` and is `record` now, by the whole id and
/// by its start.
///
/// # Panics
/// Where fwd finds none or another, or nothing names the record by its id.
async fn assert_found(projects: &[ProjectGraph], listed: &Listed, cited: &str, record: EntityId) {
    if listed.typed.contains(&record) {
        for project in projects {
            for asked in [cited, &cited[..CITED_LENGTH]] {
                let found = ops::resolve_id(project, asked, &TYPED).await;
                assert_eq!(found.unwrap_or_else(|error| panic!("{asked}: {error}")), record, "{asked}");
            }
        }
        return;
    }
    let mut by_the_start = BTreeSet::new();
    for project in projects {
        let found = if listed.quotations.contains(&record) {
            followed::<(PlacementView, QuotationView)>(project, cited).await
        } else if listed.repositories.contains(&record) {
            followed::<(PlacementView, RepositoryView)>(project, cited).await
        } else if listed.conversations.contains(&record) {
            followed::<SessionConversationView>(project, cited).await
        } else {
            panic!("{cited}: nothing names {record} by its id");
        };
        assert_eq!(found, Some(record), "{cited}");
        // No command takes an id of these, so the start is asked of the former ids that each project keeps.
        let kept = project.own_former_ids_starting(&cited[..CITED_LENGTH]).await.unwrap();
        by_the_start.extend(FormerIds::from_views(&kept).starting(&cited[..CITED_LENGTH]).map(|(_, record)| record));
    }
    assert_eq!(by_the_start, BTreeSet::from([record]), "{cited}");
}

/// The new id of every record that was carried over from the fixture's folder `migrated` to `converted`, by its old
/// one, as the judge tells them, which works them out from the two stores.
pub fn by_the_judge(report: &Path) -> BTreeMap<String, EntityId> {
    let mut judge = Command::new(program("fwd-store-judge-0-10"));
    judge.arg("--old").arg(fixture("migrated")).arg("--new").arg(fixture("converted")).arg("--report").arg(report);
    judge.arg("--definitions").arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/fwd/commons/definitions.tsv"));
    assert!(judge.output().unwrap().status.success());
    let map = fs::read_to_string(report.join("record-map.tsv")).unwrap();
    let pairs = map.lines().skip(1).map(|line| line.split_once('\t').unwrap());
    pairs.map(|(old, new)| (old.to_owned(), new.parse().unwrap())).collect()
}

#[tokio::test]
async fn fwd_finds_every_record_by_each_id_it_was_cited_by_whole_and_by_its_first_eight_characters() {
    let scratch = TempDir::new().unwrap();
    let now = by_the_judge(&scratch.path().join("report"));

    let store = scratch.path().join("store-0.10.sqlite");
    fs::copy(fixture("converted").join("store-0.10.sqlite"), &store).unwrap();
    let node = durable::open(SqliteStorageEngine::open(&store).await.unwrap()).await.unwrap();
    let projects = NodeGraph::new(node.context_async(DEFAULT_CONTEXT).await.unwrap()).projects().await.unwrap();
    let listed = Listed::of(&projects).await;

    let (mut found, mut never_named, mut others) = (0, BTreeSet::new(), 0);
    for (old, new) in &now {
        if listed.is_named(new) {
            assert_found(&projects, &listed, old, *new).await;
            found += 1;
        } else if listed.never_named.contains(new) {
            never_named.insert(*new);
        } else {
            others += 1;
        }
    }
    // The others are the definitions of the components that a build of fwd declared itself, and of their properties.
    assert_eq!((projects.len(), found, never_named.len(), others), (2, 171, 2 + 8, 281));

    // The ids that were former ones already.
    let former = open_immutable(&fixture("migrated").join("store.sqlite")).unwrap();
    let mut former = former.prepare(r#"SELECT "former", "record" FROM "formerid""#).unwrap();
    let former = former.query_map([], |row| Ok((row.get(0)?, row.get(1)?))).unwrap().map(Result::unwrap);
    let former: Vec<(String, String)> = former.collect();
    assert_eq!(former.len(), 8);
    for (cited, record) in former {
        assert!(!now.contains_key(&cited), "{cited}");
        assert_found(&projects, &listed, &cited, now[&record]).await;
    }
}
