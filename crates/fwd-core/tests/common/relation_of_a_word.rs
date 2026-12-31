//! A relation whose kind is whatever text a test gives, for the suites that hold what this build does with
//! a relation of a kind it does not know, or with a broken one, of what is no kind or without a status:
//! fwd's own component gives a relation one of the kinds this build knows and no other, and a status. The
//! component here is known to a store by the same label with the same properties, which it is held to, so
//! every read of relations finds what it makes.

use ankurah::property::{Json, PropertyAccessError, PropertyError, Ref};
use ankurah::{BaseComponent, Component, EntityId, Property, Value};
use anyhow::Result;
use fwd_core::model::{self, Principal, Project, RelationStatus};
use fwd_core::project_graph::{InProject, ProjectGraph};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeSet;

/// The text a property is stored as, or that it is missing.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Word(Option<String>);

impl Property for Word {
    const VALUE_TYPE: &'static str = "string";

    fn into_value(&self) -> Result<Option<Value>, PropertyError> {
        Ok(self.0.clone().map(Value::String))
    }

    fn from_value(value: Option<Value>) -> Result<Self, PropertyError> {
        value.map(|word| Ok(word.parse_as_string()?)).transpose().map(Word)
    }
}

#[derive(Component, Debug, Clone, Serialize, Deserialize)]
#[component(no_ffi)]
pub struct Relation {
    pub project: Ref<Project>,
    #[active_type(LWW)]
    pub kind: Word,
    pub from_id: EntityId,
    pub to_id: EntityId,
    #[active_type(LWW)]
    pub status: Word,
    pub created_by: Ref<Principal>,
    pub created: i64,
    pub via: Json,
    #[active_type(LWW)]
    pub note: Option<String>,
    #[active_type(LWW)]
    pub position: Option<String>,
    pub closed_by: Option<Ref<Principal>>,
    #[active_type(LWW)]
    pub closed: Option<i64>,
    #[active_type(LWW)]
    pub closed_reason: Option<String>,
    #[active_type(LWW)]
    pub last_used: Option<i64>,
}

impl InProject for Relation {
    fn project_ref(&self) -> Ref<Project> {
        self.project
    }

    fn project_of(view: &RelationView) -> Result<EntityId, PropertyAccessError> {
        Ok(view.project()?.id().map_err(PropertyError::from)?)
    }
}

/// What a store goes by of the component `C`: its label, and of each property its name, its backend, the
/// type its values are stored as and whether it may be missing.
fn declared<C: BaseComponent>() -> (&'static str, BTreeSet<(&'static str, &'static str, &'static str, bool)>) {
    let component = C::descriptor();
    let properties = component.properties.iter().map(|p| (p.name, p.backend, p.value_type, p.optional));
    (component.label, properties.collect())
}

/// Makes a relation in `graph`'s project, by `by`, from the first of `ends` to the second, whose kind is
/// stored as `word`, or is missing, with `status`, or with none. Answers its id.
pub async fn make_relation(
    graph: &ProjectGraph,
    by: EntityId,
    word: Option<&str>,
    (from_id, to_id): (EntityId, EntityId),
    status: impl Into<Option<RelationStatus>>,
) -> Result<EntityId> {
    assert_eq!(declared::<Relation>(), declared::<model::Relation>(), "the tests' relation is not declared as fwd's");
    let trx = graph.begin();
    let relation = Relation {
        project: graph.project(),
        kind: Word(word.map(str::to_string)),
        from_id,
        to_id,
        status: Word(status.into().map(|status| status.to_string())),
        created_by: Ref::new(by),
        created: fwd_core::now_ms(),
        via: Json::new(json!({"actor_id": by.to_base64()})),
        note: None,
        position: None,
        closed_by: None,
        closed: None,
        closed_reason: None,
        last_used: None,
    };
    let id = trx.create(&relation).await?.id();
    trx.commit().await?;
    Ok(id)
}
