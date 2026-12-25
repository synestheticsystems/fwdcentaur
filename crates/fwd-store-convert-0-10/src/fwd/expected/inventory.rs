//! How much of everything the new store will hold.

use std::collections::BTreeMap;

use super::bound::over_all_projects;
use crate::fwd::former::holds::{Hold, Holds};
use crate::fwd::former::kinds::{Kind, Kinds};

/// The records that define the mark of what the conversion wrote and no one said: the component, its one
/// property, and that it declares it.
const DEFINITIONS_OF_THE_MARK: usize = 3;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Inventory {
    pub carried_records: usize,
    pub carried_events: usize,
    /// The Commons' definitions of the components that are bound in the new store.
    pub commons_definitions: usize,
    /// None where the old store has the component, whose definition is carried.
    pub mark_definitions: usize,
    /// Those that are made: one for each record that names a project and is no former id itself.
    pub former_ids: usize,
    /// The carried records that get none, by what they are. Nothing of fwd's takes the id of one of these, and
    /// the map of the records has it.
    pub without_a_former_id: [(&'static str, usize); 3],
    /// One for each task on hold.
    pub comments_of_holds: usize,
    /// One more event for each task that gets the status on hold.
    pub events_of_holds: usize,
    /// The records of each kind in each project, by its UUID, with what is made. Every kind has a count in
    /// every project.
    pub by_kind: BTreeMap<(Kind, String), usize>,
}

/// What of the new store the kinds of its records do not say.
pub struct Beside {
    pub carried_records: usize,
    pub carried_events: usize,
    pub commons_definitions: usize,
    pub has_the_mark: bool,
}

impl Inventory {
    pub fn of(kinds: &Kinds, holds: &Holds, beside: Beside) -> Self {
        let mut by_kind = carried_by_kind(kinds);
        let carried_former_ids = over_all_projects(&by_kind, Kind::FormerId);
        let mut former_ids = 0;
        for record in kinds.citable() {
            let project = kinds.project(&record).expect("a record that belongs to a project");
            *by_kind.entry((Kind::FormerId, project.to_owned())).or_default() += 1;
            former_ids += 1;
        }
        let definitions = beside.carried_records - former_ids - carried_former_ids - kinds.project_records();
        for hold in &holds.standing {
            let project = kinds.project(&hold.task).expect("a hold is of a task, which has a project");
            *by_kind.entry((Kind::Message, project.to_owned())).or_default() += 1;
        }
        Self {
            carried_records: beside.carried_records,
            carried_events: beside.carried_events,
            commons_definitions: beside.commons_definitions,
            mark_definitions: if beside.has_the_mark { 0 } else { DEFINITIONS_OF_THE_MARK },
            former_ids,
            without_a_former_id: [
                ("former ids that were there", carried_former_ids),
                ("records of projects", kinds.project_records()),
                ("definitions that a node made", definitions),
            ],
            comments_of_holds: holds.standing.len(),
            events_of_holds: holds.standing.iter().filter(|hold| Hold::applies(hold)).count(),
            by_kind,
        }
    }

    pub fn records(&self) -> usize {
        self.carried_records + self.made_records()
    }

    pub fn events(&self) -> usize {
        self.carried_events + self.made_records() + self.events_of_holds
    }

    /// The records that no old one stands behind, each with one event.
    fn made_records(&self) -> usize {
        self.commons_definitions + self.mark_definitions + self.former_ids + self.comments_of_holds
    }

    pub fn over_all_projects(&self, kind: Kind) -> usize {
        over_all_projects(&self.by_kind, kind)
    }
}

/// The records of each kind in each project that are carried.
pub fn carried_by_kind(kinds: &Kinds) -> BTreeMap<(Kind, String), usize> {
    let projects = kinds.projects();
    let every = projects.iter().flat_map(|project| Kind::ALL.map(|kind| ((kind, project.to_string()), 0)));
    let mut by_kind: BTreeMap<(Kind, String), usize> = every.collect();
    for (kind, project) in kinds.each() {
        *by_kind.entry((kind, project.to_owned())).or_default() += 1;
    }
    by_kind
}
