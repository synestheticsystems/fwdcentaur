//! The person the view is for, resolved once in every project and strictly, so that what waits on
//! them and the Answer they press act as one principal the view checked, never as a name resolved
//! again later. In each project the person is the one person (a principal of kind human)
//! with their name; where two have it, the view says so and offers nothing to answer there, rather
//! than taking either.

use super::text::{plain, LINE_LIMIT};
use crate::former_ids::FormerIds;
use crate::model::{PrincipalKind, PrincipalView};
use crate::naming;
use crate::ops;
use crate::project_graph::ProjectRecord;
use crate::working_set::{Addressee, Known, Record};
use ankurah::EntityId;
use std::collections::{BTreeMap, HashSet};

/// Who the view is read for, as the command names them.
#[derive(Debug, Clone, Copy)]
pub enum Reader<'a> {
    /// The person this machine's identity names, by their name.
    Identity(&'a str),
    /// What `--as` names: a name, or a principal's id, present or former, or the start of one,
    /// which names that one principal and, by its name, the same person in the other projects.
    Named(&'a str),
}

impl<'a> Reader<'a> {
    /// The text by which the former ids of the projects `known` holds are read before
    /// [`Person::resolve`] is handed them: what `--as` names, when in each of those projects the
    /// former ids are read for it ([`naming::former_id_start`]), so that a name or a whole present
    /// id that one project settles has none read. None otherwise: the page names its reader by a
    /// whole present id each time it reads the view, and pays for no read of former ids.
    pub(super) fn former_id_start(self, known: &Known) -> Option<&'a str> {
        let Reader::Named(typed) = self else { return None };
        let read_in_each = known.projects.iter().all(|(_, all)| naming::former_id_start(all, typed, None).is_some());
        read_in_each.then(|| naming::bare(typed))
    }
}

/// The person the view is for.
#[derive(Debug, Clone)]
pub struct Person {
    /// Their name, by which their principal is found in each project; none when the reader names
    /// no person.
    pub handle: Option<String>,
    /// Their principal in each project where it is theirs alone, by the project's record.
    pub(super) principals: BTreeMap<EntityId, EntityId>,
    /// The projects where more than one person has their name.
    pub(super) shared: Vec<ProjectRecord>,
    /// What the document says of the reader, when it names no person.
    pub(super) said: Option<String>,
    /// The questions of the session that they have answered in their threads, whoever each asks.
    pub answered: HashSet<EntityId>,
}

impl Person {
    /// The person `reader` names, among the principals `known` holds, `former` being the former ids
    /// read for [`Reader::former_id_start`].
    pub fn resolve(known: &Known, reader: Reader<'_>, former: &FormerIds) -> Person {
        let mut person = Person {
            handle: None,
            principals: BTreeMap::new(),
            shared: Vec::new(),
            said: None,
            answered: HashSet::new(),
        };
        let (handle, chosen) = match reader {
            Reader::Identity(name) => (naming::bare(name).to_string(), None),
            Reader::Named(typed) => {
                let typed = naming::bare(typed);
                let formerly: HashSet<EntityId> = former.starting(typed).map(|(_, record)| record).collect();
                let by_id: Vec<(&ProjectRecord, &PrincipalView)> = if ops::may_start_an_id(typed) {
                    known
                        .projects
                        .iter()
                        .flat_map(|(project, all)| all.iter().map(move |p| (project, p)))
                        .filter(|(_, p)| p.id().to_base64().starts_with(typed) || formerly.contains(&p.id()))
                        .collect()
                } else {
                    Vec::new()
                };
                match by_id.as_slice() {
                    [] => (typed.to_string(), None),
                    [(project, p)] if p.kind().ok() == Some(PrincipalKind::Human) => match p.handle() {
                        Ok(handle) => (handle, Some((project.record, p.id()))),
                        Err(_) => return person.saying("the person `--as` names has a name fwd cannot read"),
                    },
                    [_] => return person.saying("`--as` names an agent, and the view is a person's"),
                    _ => return person.saying("`--as` starts the ids of more than one principal; give more of it"),
                }
            }
        };
        for (project, all) in &known.projects {
            if let Some((record, principal)) = chosen.filter(|(record, _)| *record == project.record) {
                person.principals.insert(record, principal);
                continue;
            }
            if let Some(one) = naming::one_person_named(all, &handle) {
                person.principals.insert(project.record, one.id());
            } else if !naming::by_name(all, &handle, Some(PrincipalKind::Human)).is_empty() {
                person.shared.push(project.clone());
            }
        }
        if person.principals.is_empty() && person.shared.is_empty() {
            let agent = known.projects.iter().any(|(_, all)| !naming::by_name(all, &handle, None).is_empty());
            let why = if agent {
                format!("{handle} names an agent, and the view is a person's")
            } else {
                format!("no person is named {handle} in any project fwd holds")
            };
            return person.saying(&why);
        }
        person.handle = Some(handle);
        person
    }

    fn saying(mut self, why: &str) -> Person {
        self.said = Some(format!("{why}, so nothing here waits on you and nothing can be answered."));
        self
    }

    /// Their principal in the project whose record is `project`, when it is theirs alone.
    pub fn principal_in(&self, project: EntityId) -> Option<EntityId> {
        self.principals.get(&project).copied()
    }

    /// Whether `principal` is one of theirs.
    pub fn is(&self, principal: EntityId) -> bool {
        self.principals.values().any(|p| *p == principal)
    }

    /// Whether `question`, which asks `to`, asks them: by one of their principals' ids, wherever
    /// the question now is, or by their name where it is and they have a principal of their own.
    pub fn asked(&self, question: &Record, to: &Addressee) -> bool {
        match to {
            Addressee::Principal(party) => self.is(party.id),
            Addressee::Name(name) => {
                self.handle.as_deref() == Some(naming::bare(name))
                    && self.principal_in(question.project.record).is_some()
            }
            Addressee::NoOne => false,
        }
    }

    /// Why `question`, which asks them, cannot be answered from the view, when it cannot: they have
    /// no principal of their own where it now is.
    pub fn cannot_answer(&self, question: &Record) -> Option<String> {
        self.none_of_theirs(&question.project, "this question now is", "it cannot be answered here")
    }

    /// Why nothing can be done from the view with an intention placed in `project`, when nothing
    /// can: they have no principal of their own there. Nothing is said for a reader who names no
    /// person, which the document says once.
    pub fn cannot_act_on(&self, project: &ProjectRecord) -> Option<String> {
        self.handle.as_ref()?;
        self.none_of_theirs(project, "this intention is", "nothing can be done with it here")
    }

    /// Why a record of `project`, which is `where_it_is` there, cannot be acted on, saying what
    /// follows (`so`), when they have no principal of their own there: none, or several sharing
    /// their name.
    fn none_of_theirs(&self, project: &ProjectRecord, where_it_is: &str, so: &str) -> Option<String> {
        if self.principal_in(project.record).is_some() {
            return None;
        }
        let name = &project.name;
        let why = if self.shared.iter().any(|p| p.record == project.record) {
            format!("More than one person shares your name in {name}, where {where_it_is}, so {so}.")
        } else {
            format!("You have no principal in {name}, where {where_it_is}, so {so}.")
        };
        Some(plain(&why, LINE_LIMIT))
    }

    /// What the document says of them: that the reader names no person, or where their name is
    /// shared. Each line is a case where a question may ask them and is not counted as waiting on
    /// them, so the counts are whole only where there is none (`Waiting::whole`).
    pub fn lines(&self) -> Vec<String> {
        let mut lines: Vec<String> = self.said.iter().cloned().collect();
        if let Some(handle) = &self.handle {
            lines.extend(self.shared.iter().map(|project| {
                format!(
                    "More than one person is named {handle} in {}: what they are asked there is not counted as waiting on you, and none of it can be answered here.",
                    project.name
                )
            }));
        }
        lines.iter().map(|line| plain(line, LINE_LIMIT)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    /// What `--as` names has the former ids that start with it read once it is long enough to
    /// start an id, without its at-sign, and a shorter text has none read, though no principal has
    /// it as a name.
    #[test]
    fn former_ids_are_read_for_a_text_long_enough_to_start_an_id_alone() {
        let project = ProjectRecord { record: EntityId::random(), uuid: Uuid::nil(), name: "alpha".into() };
        let known = Known { projects: vec![(project, Vec::new())] };
        assert_eq!(Reader::Named("AbCde").former_id_start(&known), None);
        assert_eq!(Reader::Named("@AbCdeF").former_id_start(&known), Some("AbCdeF"));
    }
}
