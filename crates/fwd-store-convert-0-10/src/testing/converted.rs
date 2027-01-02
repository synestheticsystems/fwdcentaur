//! New stores that the tests look into, by plain SQLite and through a node of Ankurah 0.10.3.

use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};

use ankurah::policy::DEFAULT_CONTEXT;
use ankurah::proto::SystemComponent;
use ankurah::{ComponentId, Context, EntityId, Node, PermissiveAgent, PropertyId};
use ankurah_storage_sqlite::SqliteStorageEngine;
use fwd_core::durable;
use fwd_core::project_graph::{NodeGraph, ProjectGraph};
use rusqlite::types::Value;
use rusqlite::Connection;
use tempfile::TempDir;

use crate::carry::c8df01cc::shapes::{Id32, ModelId, SystemModel};
use crate::carry::c8df01cc::survey::Survey;
use crate::carry::new_store;
use crate::carry::new_store::row_order::RowOrder;
use crate::carry::new_store::Contents;
use crate::files::sqlite::open_immutable;
use crate::fwd::commons::Minted;
use crate::fwd::former::own::Own;
use crate::fwd::Conversion;
use crate::stop::Stop;
use crate::testing::fixture::{self, ToldHold};

/// A store, what it becomes, and the store that was made of it.
pub struct Converted {
    pub old: Survey,
    pub conversion: Conversion,
    minted: Minted,
    scratch: TempDir,
}

/// The store of the fixture `migrated`, converted once for all the tests that only read it.
pub static FIXTURE: LazyLock<Converted> = LazyLock::new(|| Converted::of(fixture::survey("migrated")));
/// That of `unmarked`, whose catalog has no component for the mark of what a conversion wrote.
pub static UNMARKED: LazyLock<Converted> = LazyLock::new(|| Converted::of(fixture::survey("unmarked")));

/// Each of the two with the holds that the README tells of.
pub fn with_told_holds() -> [(&'static Converted, Vec<ToldHold>); 2] {
    [(&*FIXTURE, fixture::holds_told_of("migrated")), (&*UNMARKED, fixture::holds_told_of("unmarked"))]
}

impl Converted {
    pub fn of(old: Survey) -> Self {
        let minted = Minted::of_the_table().unwrap();
        let conversion = Conversion::of(&old, &minted).unwrap_or_else(|error| panic!("{error}"));
        let converted = Self { old, conversion, minted, scratch: TempDir::new().unwrap() };
        converted.write(&converted.store(), &converted.conversion.row_order);
        converted
    }

    /// Makes the new store once more, at `path`, with its rows in `row_order`.
    pub fn write(&self, path: &Path, row_order: &RowOrder) {
        let contents = Contents { row_order, ..self.conversion.contents() };
        new_store::write(path, &contents, Stop::NEVER).unwrap_or_else(|error| panic!("{error}"));
    }

    pub fn store(&self) -> PathBuf {
        self.scratch.path().join("store-0.10.sqlite")
    }

    pub fn new_id(&self, record: &Id32) -> EntityId {
        self.conversion.translation.record_ids[record]
    }

    /// The component that takes the place of fwd's own one labelled `label`.
    pub fn own(&self, label: &str) -> ComponentId {
        ComponentId::EntityId(self.new_id(&Own::of(&self.old.catalog).unwrap().component(label).unwrap()))
    }

    /// The property that takes the place of `name` of fwd's own component labelled `label`, where its values
    /// did not move.
    pub fn own_property(&self, label: &str, name: &str) -> PropertyId {
        PropertyId::EntityId(self.new_id(&Own::of(&self.old.catalog).unwrap().property(label, name).unwrap()))
    }

    /// The component in the place of `old`, which a carried record is in.
    pub fn component(&self, old: &ModelId) -> ComponentId {
        let old = match old {
            ModelId::EntityId(old) => old,
            ModelId::System(SystemModel::Model) => return ComponentId::System(SystemComponent::Model),
            ModelId::System(SystemModel::Property) => return ComponentId::System(SystemComponent::Property),
            ModelId::System(SystemModel::ModelProperty) => return ComponentId::System(SystemComponent::ModelProperty),
            ModelId::System(SystemModel::System) => panic!("no carried record is in it"),
        };
        let mut minted = self.minted.in_place().filter(|(line, _)| line.old == *old).map(|(_, new)| new);
        let node_made = self.conversion.translation.record_ids.get(old).copied();
        ComponentId::EntityId(node_made.or_else(|| minted.next()).expect("a component that has a place"))
    }
}

/// What `look` gives of a copy of a new store, since an engine writes beside the store it opens.
pub fn on_a_copy<T, F: Future<Output = T>>(store: &Path, look: impl FnOnce(PathBuf) -> F) -> T {
    let scratch = TempDir::new().unwrap();
    let copy = scratch.path().join("copy.sqlite");
    std::fs::copy(store, &copy).unwrap();
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    runtime.block_on(look(copy))
}

/// What `look` gives of a new store through a node of its own.
pub fn through_a_node<T, F: Future<Output = T>>(store: &Path, look: impl FnOnce(Context) -> F) -> T {
    on_a_copy(store, |copy| async move {
        let engine = SqliteStorageEngine::open(&copy).await.unwrap();
        let node = Node::new_durable(Arc::new(engine), PermissiveAgent::new());
        look(node.context_async(DEFAULT_CONTEXT).await.unwrap()).await
    })
}

/// What `look` gives of the projects of a new store as fwd reads them, through a node that fwd opens.
pub fn through_fwd<T, F: Future<Output = T>>(store: &Path, look: impl FnOnce(Vec<ProjectGraph>) -> F) -> T {
    on_a_copy(store, |copy| async move {
        let node = durable::open(SqliteStorageEngine::open(&copy).await.unwrap()).await.unwrap();
        let every = NodeGraph::new(node.context_async(DEFAULT_CONTEXT).await.unwrap());
        look(every.projects().await.unwrap()).await
    })
}

/// The components that each record of a new store is in.
pub fn components(store: &Path) -> BTreeMap<EntityId, BTreeSet<ComponentId>> {
    let store = open_immutable(store).unwrap();
    let mut memberships = store.prepare(r#"SELECT "entity_id", "model_key" FROM "_ankurah_entity_model""#).unwrap();
    let memberships = memberships.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, Vec<u8>>(1)?)));
    let mut components: BTreeMap<EntityId, BTreeSet<ComponentId>> = BTreeMap::new();
    for (record, component) in memberships.unwrap().map(Result::unwrap) {
        let record = EntityId::from_base64(record).unwrap();
        components.entry(record).or_default().insert(bincode::deserialize(&component).unwrap());
    }
    components
}

/// Every table of a store by its name, with what made it and its rows in the order that they stand in. Two runs give
/// the same, and not the same file: SQLite counts there how often it wrote.
pub fn tables(store: &Path) -> BTreeMap<String, (String, Vec<Vec<Value>>)> {
    let store = open_immutable(store).unwrap();
    let mut tables = store.prepare("SELECT name, sql FROM sqlite_master WHERE type = 'table'").unwrap();
    let tables = tables.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))).unwrap();
    let with_rows = |(name, sql): (String, String)| {
        let mut rows = store.prepare(&format!(r#"SELECT * FROM "{name}""#)).unwrap();
        let columns = rows.column_count();
        let rows = rows.query_map([], |row| (0..columns).map(|column| row.get(column)).collect()).unwrap();
        let rows = rows.map(Result::unwrap).collect();
        (name, (sql, rows))
    };
    tables.map(Result::unwrap).map(with_rows).collect()
}

/// The one column of strings that `query` gives.
pub fn column(store: &Connection, query: &str) -> Vec<String> {
    let mut query = store.prepare(query).unwrap();
    let found = query.query_map([], |row| row.get(0)).unwrap();
    found.map(Result::unwrap).collect()
}
