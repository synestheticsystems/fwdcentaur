//! A relation whose kind is whatever text a test gives, for the suites that hold what this build does with
//! a relation of a kind it does not know, or of what is no kind: fwd's own component gives a relation
//! one of the kinds this build knows and no other. The component here is known to a store by the same
//! label with the same properties, so every read of relations finds what it makes.

use ankurah::property::{Json, PropertyError, Ref};
use ankurah::{Component, EntityId, Property, Value};
use fwd_core::model::{Principal, Project, RelationStatus};
use fwd_core::project_graph::InProject;
use serde::{Deserialize, Serialize};
use serde_json::json;

/// The text a relation's kind is stored as, or that it has none.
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
    pub status: RelationStatus,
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
}

impl InProject for Relation {
    fn project_ref(&self) -> Ref<Project> {
        self.project
    }
}

/// An accepted relation that `by` makes in `project` from the first of `ends` to the second, whose kind
/// is stored as `word`, or is missing.
pub fn relation_of(project: Ref<Project>, by: EntityId, word: Option<&str>, ends: (EntityId, EntityId)) -> Relation {
    let (from_id, to_id) = ends;
    Relation {
        project,
        kind: Word(word.map(str::to_string)),
        from_id,
        to_id,
        status: RelationStatus::Accepted,
        created_by: Ref::new(by),
        created: fwd_core::now_ms(),
        via: Json::new(json!({"actor_id": by.to_base64()})),
        note: None,
        position: None,
        closed_by: None,
        closed: None,
        closed_reason: None,
    }
}
