//! The definitions in the catalog of a store, as fwd's models find them there and as they leave them.

use std::collections::BTreeMap;
use std::path::Path;

use ankurah::policy::DEFAULT_CONTEXT;
use ankurah::{Component, Context};
use ankurah_storage_sqlite::SqliteStorageEngine;
use fwd_core::durable;
use fwd_core::model::*;
use fwd_core::project_graph::components_in_project;
use rusqlite::{Connection, OpenFlags};
use tempfile::TempDir;

use crate::fwd::commons::written_by_fwd;
use crate::testing::converted::{on_a_copy, FIXTURE};

/// Every definition: the ids in its row, and the rest of the row in words that name what the ids are of.
const DEFINITIONS: &str = r#"
    SELECT "id", 'component ' || "label" || ', named ' || "name" FROM "_ankurah_model"
    UNION ALL
    SELECT property."id" || ' ' || property."minted_for",
           'property ' || property."name" || ' of ' || component."label" || ', kept by ' || property."backend"
               || ' as ' || property."value_type"
      FROM "_ankurah_property" property LEFT JOIN "_ankurah_model" component ON component."id" = property."minted_for"
    UNION ALL
    SELECT declaration."id" || ' ' || declaration."model" || ' ' || declaration."property",
           'declaration of ' || property."name" || ' by ' || component."label"
               || iif(declaration."optional", ', optional', ', required')
      FROM "_ankurah_model_property" declaration
      LEFT JOIN "_ankurah_model" component ON component."id" = declaration."model"
      LEFT JOIN "_ankurah_property" property ON property."id" = declaration."property"
"#;

/// What stands in the catalog of a store, and how many records and events the store has.
struct Catalog {
    /// Each definition in words, by the ids in its row.
    definitions: BTreeMap<String, String>,
    records: i64,
    events: i64,
}

/// What became of a catalog, in the words of its definitions.
#[derive(Debug, Default, PartialEq)]
struct Change {
    /// What each said, and what it says.
    altered: Vec<(String, String)>,
    gone: Vec<String>,
    added: Vec<String>,
    records: i64,
    events: i64,
}

impl Catalog {
    /// The catalog of a store that a node may have open: its write-ahead log is read too.
    fn of(store: &Path) -> Self {
        let store = Connection::open_with_flags(store, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        let mut definitions = store.prepare(DEFINITIONS).unwrap();
        let definitions = definitions.query_map([], |row| Ok((row.get(0)?, row.get(1)?))).unwrap();
        let count = |table| store.query_row(&format!(r#"SELECT count(*) FROM "{table}""#), [], |row| row.get(0));
        Self {
            definitions: definitions.map(Result::unwrap).collect(),
            records: count("_ankurah_entity").unwrap(),
            events: count("_ankurah_event").unwrap(),
        }
    }

    fn change_to(&self, after: &Self) -> Change {
        // By their words: what a node makes has another id in every run.
        let only_in = |one: &Self, other: &Self| {
            let only = one.definitions.iter().filter(|(ids, _)| !other.definitions.contains_key(*ids));
            let mut only: Vec<String> = only.map(|(_, words)| words.clone()).collect();
            only.sort();
            only
        };
        let in_both = self.definitions.iter().filter_map(|(ids, was)| Some((was, after.definitions.get(ids)?)));
        Change {
            altered: in_both.filter(|(was, is)| was != is).map(|(was, is)| (was.clone(), is.clone())).collect(),
            gone: only_in(self, after),
            added: only_in(after, self),
            records: after.records - self.records,
            events: after.events - self.events,
        }
    }
}

/// Has the node of `context` use `C`, as the first that reads or writes one does. Gives the label of `C`.
async fn use_once<C: Component>(context: &Context) -> &'static str {
    let label = C::descriptor().label;
    context.resolve_model_id::<C>().await.unwrap_or_else(|error| panic!("{label} is refused: {error}"));
    label
}

#[test]
fn fwds_own_components_find_their_definitions_and_add_only_what_came_to_fwd_after_the_format_changed() {
    on_a_copy(&FIXTURE.store(), |copy| async move {
        let carried = Catalog::of(&copy);
        let node = durable::open(SqliteStorageEngine::open(&copy).await.unwrap()).await.unwrap();
        let opened = Catalog::of(&copy);
        assert_eq!(carried.change_to(&opened), Change::default(), "the store lacks what fwd binds as it opens one");

        let context = node.context_async(DEFAULT_CONTEXT).await.unwrap();
        let used = [
            use_once::<Project>(&context).await,
            use_once::<Principal>(&context).await,
            use_once::<Task>(&context).await,
            use_once::<Relation>(&context).await,
            use_once::<CodeAnchor>(&context).await,
            use_once::<MessageRouting>(&context).await,
            use_once::<Notification>(&context).await,
            use_once::<Scope>(&context).await,
            use_once::<Decision>(&context).await,
            use_once::<Placement>(&context).await,
            use_once::<Memory>(&context).await,
            use_once::<Migrated>(&context).await,
            use_once::<FormerId>(&context).await,
            use_once::<SessionConversation>(&context).await,
            use_once::<ActiveHour>(&context).await,
        ];
        let in_project = components_in_project().into_iter().map(|component| component.label);
        let left_out: Vec<&str> = in_project.filter(|label| !used.contains(label)).collect();
        assert!(left_out.is_empty(), "this test uses no {left_out:?}");

        let expected = Change {
            altered: vec![(
                "component message, named Message".into(),
                "component message, named MessageRouting".into(),
            )],
            gone: Vec::new(),
            added: vec![
                "component activehour, named ActiveHour".into(),
                "component memory, named Memory".into(),
                "declaration of hour by activehour, required".into(),
                "declaration of last_used by relation, optional".into(),
                "declaration of project by activehour, required".into(),
                "declaration of session by activehour, required".into(),
                "property hour of activehour, kept by lww as i64".into(),
                "property last_used of relation, kept by lww as i64".into(),
                "property project of activehour, kept by lww as entityid".into(),
                "property session of activehour, kept by lww as string".into(),
            ],
            records: 10,
            events: 11,
        };
        assert_eq!(
            opened.change_to(&Catalog::of(&copy)),
            expected,
            "a store that was carried over gains, at a component's first use, whatever fwd declares of it that the store \
             lacks. A component or a field that is new to fwd belongs in this list. One that was given another name \
             does not: such a store then has it twice, and the values stay under the former name, where nothing \
             reads them"
        );
    });
}

/// The converter has each defined in a store before its first record, and has a list of its own for that.
#[tokio::test]
async fn the_components_of_the_commons_that_the_converter_defines_are_those_that_fwd_binds_in_a_new_store() {
    let scratch = TempDir::new().unwrap();
    let path = scratch.path().join("store-0.10.sqlite");
    let _node = durable::open(SqliteStorageEngine::open(&path).await.unwrap()).await.unwrap();
    let store = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let mut bound = store.prepare(r#"SELECT "id", "label" FROM "_ankurah_model""#).unwrap();
    let bound = bound.query_map([], |row| Ok((row.get(0)?, row.get(1)?))).unwrap();
    let bound: BTreeMap<String, String> = bound.map(Result::unwrap).collect();
    let defined = written_by_fwd().map(|component| component.descriptor);
    let defined = defined.map(|component| (component.explicit_id.unwrap().to_base64(), component.label.to_owned()));
    assert_eq!(bound, defined.into());
}
