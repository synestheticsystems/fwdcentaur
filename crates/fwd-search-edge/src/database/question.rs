//! What the database is asked for the nearest of a set: a plain value, and the request that is made from that and from
//! nothing else. Which question an ask comes to is decided by whoever asks (`vector_index/in_reach.rs`).

use crate::database::facts::{path, KIND, PROJECT, PROJECT_AND_KIND};
use crate::database::settings::{Walk, LOOKS_PAST_UP_TO};
use fwd_core::search_contract::bounds::SearchedKind;
use fwd_core::search_contract::modules::vector::Vector;
use qdrant_edge::external::ordered_float::OrderedFloat;
use qdrant_edge::{
    AcornSearchParams, AnyVariants, Condition, FieldCondition, Filter, Match, MatchAny, NamedQuery, OperationResult,
    PointId, QueryEnum, QueryRequest, QueryRequestBuilder, ScoringQuery, SearchParams, ValueVariants, VectorInternal,
    DEFAULT_VECTOR_NAME,
};

/// What the database is asked for the nearest of a set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Question<'a> {
    pub by: By<'a>,
    /// The numbers that the database itself leaves out.
    pub without: Vec<u64>,
    pub how: How,
    pub at_most: usize,
}

/// The facts by which the database narrows to the set in reach.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum By<'a> {
    Nothing,
    Project(&'a str),
    /// Any of these kinds, in every project.
    Kinds(Vec<SearchedKind>),
    /// One fact, which holds a project and a kind: any of these values.
    ProjectAndKind(Vec<String>),
    /// Two facts, the project and any of these kinds.
    ProjectThenKinds(&'a str, Vec<SearchedKind>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum How {
    /// The query is compared with every vector of the set.
    ComparedWhole,
    Walked(Walk),
}

impl Question<'_> {
    /// The question as the database takes it, for the vectors nearest to `to`.
    pub fn request(&self, to: &Vector) -> OperationResult<QueryRequest> {
        let params = match self.how {
            How::ComparedWhole => SearchParams { exact: true, ..Default::default() },
            How::Walked(Walk { width, looks_past }) => SearchParams {
                hnsw_ef: Some(width),
                exact: false,
                acorn: looks_past.then_some(AcornSearchParams {
                    enable: true,
                    max_selectivity: Some(OrderedFloat(LOOKS_PAST_UP_TO)),
                }),
                ..Default::default()
            },
        };
        let to = NamedQuery::new(VectorInternal::from(to.numbers().to_vec()), DEFAULT_VECTOR_NAME);
        let request =
            QueryRequestBuilder::new(self.at_most).query(ScoringQuery::Vector(QueryEnum::Nearest(to))).params(params);
        Ok(match self.filter()? {
            Some(filter) => request.filter(filter).build(),
            None => request.build(),
        })
    }

    fn filter(&self) -> OperationResult<Option<Filter>> {
        let words = |kinds: &[SearchedKind]| kinds.iter().map(|kind| kind.word().to_owned()).collect();
        let must = match &self.by {
            By::Nothing => Vec::new(),
            By::Project(project) => vec![is(PROJECT, project)?],
            By::Kinds(kinds) => vec![is_any_of(KIND, words(kinds))?],
            By::ProjectAndKind(joined) => vec![is_any_of(PROJECT_AND_KIND, joined.clone())?],
            By::ProjectThenKinds(project, kinds) => vec![is(PROJECT, project)?, is_any_of(KIND, words(kinds))?],
        };
        let without = self.without.iter().map(|number| PointId::NumId(*number));
        let must_not = if self.without.is_empty() { Vec::new() } else { vec![Condition::HasId(without.collect())] };
        if must.is_empty() && must_not.is_empty() {
            return Ok(None);
        }
        let some = |conditions: Vec<Condition>| (!conditions.is_empty()).then_some(conditions);
        Ok(Some(Filter { must: some(must), must_not: some(must_not), ..Default::default() }))
    }
}

fn is(fact: &str, value: &str) -> OperationResult<Condition> {
    let value = Match::new_value(ValueVariants::String(value.to_owned()));
    Ok(Condition::Field(FieldCondition::new_match(path(fact)?, value)))
}

fn is_any_of(fact: &str, values: Vec<String>) -> OperationResult<Condition> {
    let any = Match::Any(MatchAny { any: AnyVariants::Strings(values.into_iter().collect()) });
    Ok(Condition::Field(FieldCondition::new_match(path(fact)?, any)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made_up::{a_vector, NUMBERS};
    use qdrant_edge::external::serde_json::{json, to_value};
    use std::error::Error;
    use SearchedKind::{Comment, Task};

    const HERE: &str = "project-a";

    const PLAIN: How = How::Walked(Walk { width: 50, looks_past: false });
    const LOOKING_PAST: How = How::Walked(Walk { width: 50, looks_past: true });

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
                json!({
                    "must": [any("project_and_kind", &["project-a/task", "project-a/scope"])],
                    "must_not": [{"has_id": [7]}],
                }),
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
}
