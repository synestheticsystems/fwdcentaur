//! Of which kind each record is that fwd wrote, and of which project.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt;

use crate::carry::c8df01cc::shapes::{Id32, ModelId, PropertyId, Value};
use crate::carry::c8df01cc::survey::{ComponentName, Record, Survey};
use crate::fwd::commons::Minted;
use crate::fwd::refusal::Refusal;

/// The kinds of record that belong to a project.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    Task,
    Scope,
    Decision,
    Message,
    Relation,
    Notification,
    Principal,
    CodeAnchor,
    FormerId,
    SessionConversation,
    Intention,
    Quotation,
    Repository,
}

impl Kind {
    pub const ALL: [Self; 13] = [
        Self::Task,
        Self::Scope,
        Self::Decision,
        Self::Message,
        Self::Relation,
        Self::Notification,
        Self::Principal,
        Self::CodeAnchor,
        Self::FormerId,
        Self::SessionConversation,
        Self::Intention,
        Self::Quotation,
        Self::Repository,
    ];

    /// The old label of the component whose members are the records of this kind.
    pub const fn component(self) -> &'static str {
        match self {
            Self::Task => "task",
            Self::Scope => "scope",
            Self::Decision => "decision",
            Self::Message => "message",
            Self::Relation => "relation",
            Self::Notification => "notification",
            Self::Principal => "principal",
            Self::CodeAnchor => "codeanchor",
            Self::FormerId => "formerid",
            Self::SessionConversation => "sessionconversation",
            Self::Intention => "cognition.intention",
            Self::Quotation => "text.quotation",
            Self::Repository => "git.repository",
        }
    }

    /// Whether that component is one of the Commons'. fwd's own [`PLACEMENT`] then names the record's project.
    pub fn is_placed(self) -> bool {
        matches!(self, Self::Intention | Self::Quotation | Self::Repository)
    }
}

impl fmt::Display for Kind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Intention => "intention",
            Self::Quotation => "quotation",
            Self::Repository => "repository",
            of_fwds_own => of_fwds_own.component(),
        })
    }
}

/// The label of fwd's own component that names the project of a record of the Commons' components.
pub const PLACEMENT: &str = "placement";
/// The label of fwd's own component on the record of a project.
pub const PROJECT: &str = "project";
/// The property of each component that names a record's project.
pub const PROJECT_OF: &str = "project";

/// The carried records of a store, but for the definitions.
#[derive(Debug)]
pub struct Kinds {
    /// Each record's kind, with its project.
    of: HashMap<Id32, (Kind, Id32)>,
    /// The records of the projects, each with the UUID that names the project everywhere else.
    projects: HashMap<Id32, String>,
}

impl Kinds {
    /// Tells every record of `survey` that `is_carried`, with those that cannot be told, for which there is
    /// no kind to count them as, or no project that their former id could be made in.
    ///
    /// # Panics
    /// Where `minted` has no line for one of the components `cognition.intention`, `text.quotation` and
    /// `git.repository`.
    pub fn of(survey: &Survey, minted: &Minted, is_carried: impl Fn(&Id32) -> bool) -> (Self, Vec<Refusal>) {
        let mut told = Self { of: HashMap::new(), projects: HashMap::new() };
        let mut refused = Vec::new();
        let by_component = member_of(minted);
        let carried = || survey.records.iter().filter(|record| is_carried(&record.id));
        let mut belonging = Vec::new();
        for record in carried() {
            let names = record.memberships.iter().map(|component| survey.catalog.component_name(component));
            let told_by: Vec<MemberOf> = names.filter_map(|name| by_component.get(&name).copied()).collect();
            match told_by.as_slice() {
                [] => refused.push(Refusal::OfNoKind { record: record.id }),
                [MemberOf::Definition] => {}
                [MemberOf::Project] => {
                    let uuid = uuid_of(survey, record, &mut refused);
                    told.projects.extend(uuid.map(|uuid| (record.id, uuid)));
                }
                [MemberOf::Kind(kind)] => belonging.push((record, *kind)),
                [_, _, ..] => refused.push(Refusal::OfSeveralKinds { record: record.id }),
            }
        }
        for (record, kind) in belonging {
            let projects = projects_named(survey, record);
            let mut named = projects.iter();
            match (named.next(), named.next()) {
                (Some(project), None) if told.projects.contains_key(project) => {
                    told.of.insert(record.id, (kind, *project));
                }
                (Some(first), Some(second)) => {
                    refused.push(Refusal::OfTwoProjects { record: record.id, first: *first, second: *second })
                }
                (Some(_), None) | (None, _) => refused.push(Refusal::OfNoProject { record: record.id, kind }),
            }
        }
        (told, refused)
    }

    pub fn kind(&self, record: &Id32) -> Option<Kind> {
        self.of.get(record).map(|(kind, _)| *kind)
    }

    /// The UUID of the project that `record` belongs to.
    pub fn project(&self, record: &Id32) -> Option<&str> {
        self.of.get(record).map(|(_, project)| self.projects[project].as_str())
    }

    /// The record of the project that `record` belongs to.
    pub fn project_record_of(&self, record: &Id32) -> Option<Id32> {
        self.of.get(record).map(|(_, project)| *project)
    }

    /// Every record that belongs to a project, with its kind and the UUID of the project.
    pub fn each(&self) -> impl Iterator<Item = (Kind, &str)> {
        self.of.values().map(|(kind, project)| (*kind, self.projects[project].as_str()))
    }

    /// The UUID of every project.
    pub fn projects(&self) -> BTreeSet<&str> {
        self.projects.values().map(String::as_str).collect()
    }

    /// Every record that belongs to a project and is no former id itself. An id of one of these is one that a
    /// person, a text or another session can have cited, so each gets a former id.
    pub fn citable(&self) -> impl Iterator<Item = Id32> + '_ {
        self.of.iter().filter(|(_, (kind, _))| *kind != Kind::FormerId).map(|(record, _)| *record)
    }

    pub fn project_records(&self) -> usize {
        self.projects.len()
    }
}

/// What a component says that its members are.
#[derive(Debug, Clone, Copy)]
enum MemberOf {
    Definition,
    Project,
    Kind(Kind),
}

fn member_of(minted: &Minted) -> BTreeMap<ComponentName, MemberOf> {
    use crate::carry::c8df01cc::shapes::SystemModel::*;
    let definitions =
        [Model, Property, ModelProperty].map(|system| (ComponentName::BuiltIn(system), MemberOf::Definition));
    let kinds = Kind::ALL.map(|kind| (name(kind, minted), MemberOf::Kind(kind)));
    let project = (ComponentName::NodeMade(PROJECT.to_owned()), MemberOf::Project);
    definitions.into_iter().chain(kinds).chain([project]).collect()
}

/// The component whose members are the records of `kind`, as any store names it.
///
/// # Panics
/// Where that is one of the Commons' and `minted` has no line for it.
pub fn name(kind: Kind, minted: &Minted) -> ComponentName {
    match kind.is_placed() {
        true => ComponentName::Minted(minted.component(kind.component()).old),
        false => ComponentName::NodeMade(kind.component().to_owned()),
    }
}

/// Every project that `record` names now, by whichever of its components.
fn projects_named(survey: &Survey, record: &Record) -> BTreeSet<Id32> {
    let mut named = BTreeSet::new();
    for component in &record.memberships {
        let ModelId::EntityId(component) = component else { continue };
        for declaration in survey.catalog.declarations(*component, PROJECT_OF) {
            if let Some(Value::EntityId(project)) = record.value(&PropertyId::EntityId(declaration.property)) {
                named.insert(*project);
            }
        }
    }
    named
}

fn uuid_of(survey: &Survey, project: &Record, refused: &mut Vec<Refusal>) -> Option<String> {
    let record = project.id;
    let own = ComponentName::NodeMade(PROJECT.to_owned());
    let property = survey.catalog.properties_named(&own, "uuid").next();
    match property.map(|property| project.text(&property)) {
        Some(Ok(Some(uuid))) => return Some(uuid),
        Some(Err(error)) => refused.push(Refusal::ProjectNotRead { record, error }),
        Some(Ok(None)) | None => refused.push(Refusal::ProjectWithoutUuid { record }),
    }
    None
}

#[cfg(test)]
mod tests;
