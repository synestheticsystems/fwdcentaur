//! The components of the Commons in the new store, as the linked crate states them, held to the table of
//! what became of the old ones.

pub mod table;

use std::collections::HashSet;
use std::fmt;

use ankurah::core::types::{BaseComponent, ComponentStructDescriptor};
use ankurah::EntityId;
use ankurah_commons::cognition::{Claim, Decision, Expectation, Intention, Intuition, Perspective};
use ankurah_commons::git::{CheckoutState, FileAnchor, Repository, WorkLocation};
use ankurah_commons::identity::{IdentityBinding, Principal};
use ankurah_commons::messaging::{Mention, Message};
use ankurah_commons::records::{
    Acceptance, AcceptanceCriteria, Assignment, Attribution, Checked, Closed, Created, Deferred, Description, Edited,
    FractionalPosition, Labels, Note, Ownership, Priority, Reason, Title, Via,
};
use ankurah_commons::text::{Fragment, Quotation};

use self::table::{Line, Road, Sort};
use crate::carry::new_store::MintedComponent;

/// What every label of the Commons begins with since the new mint. The old labels are without it.
pub const NAMESPACE: &str = "org.ankurah.commons.";

pub type Descriptor = &'static ComponentStructDescriptor;

/// The components that fwd writes. The new store holds the definition of each before its first record,
/// whatever records it has: a component that is first used later is named in the store by its id for good.
pub fn written_by_fwd() -> [MintedComponent; 14] {
    [
        MintedComponent::of::<Intention>(),
        MintedComponent::of::<Title>(),
        MintedComponent::of::<Description>(),
        MintedComponent::of::<Created>(),
        MintedComponent::of::<Edited>(),
        MintedComponent::of::<Closed>(),
        MintedComponent::of::<Quotation>(),
        MintedComponent::of::<Attribution>(),
        MintedComponent::of::<Repository>(),
        MintedComponent::of::<Reason>(),
        MintedComponent::of::<AcceptanceCriteria>(),
        MintedComponent::of::<Priority>(),
        MintedComponent::of::<Labels>(),
        MintedComponent::of::<Message>(),
    ]
}

/// The others of the table that the linked Commons has. fwd writes none of them, and a record that is in one
/// keeps it.
fn others() -> [MintedComponent; 20] {
    [
        MintedComponent::of::<Claim>(),
        MintedComponent::of::<Decision>(),
        MintedComponent::of::<Expectation>(),
        MintedComponent::of::<Intuition>(),
        MintedComponent::of::<Perspective>(),
        MintedComponent::of::<CheckoutState>(),
        MintedComponent::of::<FileAnchor>(),
        MintedComponent::of::<WorkLocation>(),
        MintedComponent::of::<IdentityBinding>(),
        MintedComponent::of::<Principal>(),
        MintedComponent::of::<Mention>(),
        MintedComponent::of::<Acceptance>(),
        MintedComponent::of::<Assignment>(),
        MintedComponent::of::<Checked>(),
        MintedComponent::of::<Deferred>(),
        MintedComponent::of::<FractionalPosition>(),
        MintedComponent::of::<Note>(),
        MintedComponent::of::<Ownership>(),
        MintedComponent::of::<Via>(),
        MintedComponent::of::<Fragment>(),
    ]
}

fn linked() -> impl Iterator<Item = MintedComponent> {
    written_by_fwd().into_iter().chain(others())
}

/// The components whose definitions the new store holds, where its records are in `members`: those that fwd
/// writes, and every other that one of them is in.
pub fn bound(members: &HashSet<EntityId>) -> Vec<MintedComponent> {
    let others = others().into_iter().filter(|component| members.contains(&id_of(component.descriptor)));
    written_by_fwd().into_iter().chain(others).collect()
}

/// The id of a component.
pub fn component<C: BaseComponent>() -> EntityId {
    id_of(C::descriptor())
}

/// The id of the property `name` of a component.
///
/// # Panics
/// Where the component has none of that name.
pub fn property<C: BaseComponent>(name: &str) -> EntityId {
    let descriptor = C::descriptor();
    property_of(descriptor, name).unwrap_or_else(|| panic!("{} has no property {name}", descriptor.label))
}

fn id_of(component: Descriptor) -> EntityId {
    component.explicit_id.expect("every component of the Commons has the id of its mint")
}

fn property_of(component: Descriptor, name: &str) -> Option<EntityId> {
    component.field_by_name(name).and_then(|property| property.explicit_id)
}

/// That a line of the table is of another commit of the Commons than the one that is linked.
#[derive(Debug, thiserror::Error)]
#[error("{label}, {name}: the table gives {}, and the linked Commons {}", or_none(.table), or_none(.linked))]
pub struct Differing {
    pub label: String,
    pub name: String,
    pub table: Option<EntityId>,
    pub linked: Option<EntityId>,
}

fn or_none(id: &Option<EntityId>) -> String {
    id.map_or("none".to_owned(), |id| id.to_base64())
}

#[derive(Debug)]
pub struct OfTwoCommits(pub Vec<Differing>);

impl fmt::Display for OfTwoCommits {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the table of the Commons' definitions and the linked Commons are of two commits:")?;
        self.0.iter().try_for_each(|line| write!(f, "\n  {line}"))
    }
}

impl std::error::Error for OfTwoCommits {}

/// The definitions the Commons minted, as a store of the former format has them, and what the linked Commons
/// has in their places.
#[derive(Debug)]
pub struct Minted {
    pub lines: Vec<Line>,
}

impl Minted {
    /// The table of the stores that this crate converts itself, held to the linked Commons.
    pub fn of_the_table() -> Result<Self, OfTwoCommits> {
        Self::of_lines(table::lines(table::TABLE))
    }

    /// `lines`, unless they and the linked Commons are of two commits, which would put values where nothing
    /// reads them. An id of the Commons that no line has says nothing of that: the old store had none of it.
    ///
    /// It holds new ids alone: those of the components that fwd writes and of the others that both
    /// [`TABLE`](table::TABLE) and the linked Commons have, of their properties that kept label and name, and of the
    /// properties that moved. Of the last it knows the `title` and the `description` of `cognition.intention`, and
    /// refuses any other. It passes over a declaration, a kind of edge, a property that the table says was dropped
    /// or came under another label, and a line that is missing. It also passes over any other component, even one
    /// that the linked Commons has, with those of its properties that did not move.
    ///
    /// It looks at no old id. That each belongs to its line and stands once is for the caller to establish: the
    /// [`plan`](super::plan::plan) sends what is under an old id where its line says, and keeps one of two lines
    /// that have the same.
    ///
    /// It is also called from outside this crate, by a conversion of a store that another build wrote, which is
    /// kept outside this repository and has a table of its own.
    pub fn of_lines(lines: Vec<Line>) -> Result<Self, OfTwoCommits> {
        let mut differing = Vec::new();
        for line in &lines {
            let linked = match (line.of, line.road, linked_as(&line.label)) {
                (Sort::Component, _, Some(component)) => Some(id_of(component)),
                (Sort::Property, Road::Moved, _) => moved_to(line),
                (Sort::Property, Road::LabelAndName, Some(component)) => property_of(component, &line.name),
                _ => continue,
            };
            if linked != line.new {
                differing.push(Differing {
                    label: line.label.clone(),
                    name: line.name.clone(),
                    table: line.new,
                    linked,
                });
            }
        }
        match differing.is_empty() {
            true => Ok(Self { lines }),
            false => Err(OfTwoCommits(differing)),
        }
    }

    /// The old component labelled `label`.
    ///
    /// # Panics
    /// Where the table has none, which no store decides.
    pub fn component(&self, label: &str) -> &Line {
        self.line(Sort::Component, label, |_| true).unwrap_or_else(|| panic!("the table has no component {label}"))
    }

    /// The old property `name` of the component labelled `label`.
    ///
    /// # Panics
    /// Where the table has none, which no store decides.
    pub fn property(&self, label: &str, name: &str) -> &Line {
        let found = self.line(Sort::Property, label, |line| line.name == name);
        found.unwrap_or_else(|| panic!("the table has no property {name} of {label}"))
    }

    fn line(&self, of: Sort, label: &str, is_it: impl Fn(&Line) -> bool) -> Option<&Line> {
        self.lines.iter().find(|line| line.of == of && line.label == label && is_it(line))
    }

    /// The lines whose definitions have another in their place under which something can be written: the
    /// components that the linked Commons has, and their properties. What a store holds under any other is
    /// refused, since the new store has nothing to hold it under.
    pub fn in_place(&self) -> impl Iterator<Item = (&Line, EntityId)> {
        let has_a_place = |line: &&Line| match line.of {
            Sort::Component => linked_as(&line.label).is_some(),
            Sort::Property => line.road == Road::LabelAndName && linked_as(&line.label).is_some(),
            Sort::Declaration | Sort::EdgeKind => false,
        };
        self.lines.iter().filter(has_a_place).filter_map(|line| Some((line, line.new?)))
    }
}

/// The linked component that takes the place of the old one labelled `label`.
pub fn linked_as(label: &str) -> Option<Descriptor> {
    linked()
        .map(|component| component.descriptor)
        .find(|component| component.label.strip_prefix(NAMESPACE) == Some(label))
}

/// Where the values of an old property that moved within the Commons go.
fn moved_to(line: &Line) -> Option<EntityId> {
    match (line.label.as_str(), line.name.as_str()) {
        ("cognition.intention", "title") => Some(property::<Title>("title")),
        ("cognition.intention", "description") => Some(property::<Description>("description")),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
