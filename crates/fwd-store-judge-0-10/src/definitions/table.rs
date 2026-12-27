//! The table that gives each minted definition of the old store the id it has in the Commons now.

use std::collections::BTreeMap;

use sha2::{Digest, Sha256};

use crate::store::Id;

/// The table the judge knows. The program that carries a store over hands it the file, and another file would be
/// that program's word for what it did.
const SHA256: &str = "76015263db7c88de3cebca9bda8d309e609769d0134006d5105e8a8d1b2509fc";

const HEADER: &str = "old_id\tkind\tlabel\tname\tnew_id\troad";

#[derive(Debug, thiserror::Error)]
pub enum DefinitionTableError {
    #[error("this is not the table of definitions the judge knows: its SHA-256 is {0}")]
    AnotherTable(String),
    #[error("line {0} of the table of definitions is not of its shape")]
    Line(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Component,
    Property,
    Declaration,
    /// A kind of edge, which the Commons minted too and which is a record of a component.
    Edge,
}

/// How an old definition comes to its new id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Road {
    LabelAndName,
    /// The component has another label in the Commons now.
    AnotherLabel,
    /// The property is of another component now.
    Moved,
    /// The Commons has no such property any more.
    Dropped,
}

#[derive(Clone, Debug)]
pub struct Line {
    pub old_id: Id,
    pub kind: Kind,
    /// The old label of the component: its own, or that of the one a property was made for, a
    /// declaration declares for or a kind of edge is in.
    pub label: String,
    /// The definition's own name; a declaration's is its property's.
    pub name: String,
    pub new_id: Option<Id>,
    pub road: Road,
}

pub struct DefinitionTable {
    lines: Vec<Line>,
    by_old_id: BTreeMap<Id, usize>,
}

impl DefinitionTable {
    pub fn read(bytes: &[u8]) -> Result<Self, DefinitionTableError> {
        let found: String = Sha256::digest(bytes).iter().map(|byte| format!("{byte:02x}")).collect();
        if found != SHA256 {
            return Err(DefinitionTableError::AnotherTable(found));
        }
        Self::parse(bytes)
    }

    pub(super) fn parse(bytes: &[u8]) -> Result<Self, DefinitionTableError> {
        let text = std::str::from_utf8(bytes).map_err(|_| DefinitionTableError::Line(1))?;
        let mut rows = text.lines().enumerate();
        if rows.next().map(|(_, header)| header) != Some(HEADER) {
            return Err(DefinitionTableError::Line(1));
        }
        let lines: Vec<Line> =
            rows.map(|(at, row)| line(row).ok_or(DefinitionTableError::Line(at + 1))).collect::<Result<_, _>>()?;
        let by_old_id = lines.iter().enumerate().map(|(at, line)| (line.old_id, at)).collect();
        Ok(Self { lines, by_old_id })
    }

    pub fn lines(&self) -> &[Line] {
        &self.lines
    }

    pub fn line_of(&self, old_id: Id) -> Option<&Line> {
        self.by_old_id.get(&old_id).map(|at| &self.lines[*at])
    }

    /// The line of the property called `name` that was made for the component labelled `label`.
    pub fn property(&self, label: &str, name: &str) -> Option<&Line> {
        self.lines.iter().find(|line| line.kind == Kind::Property && line.label == label && line.name == name)
    }

    pub fn component(&self, label: &str) -> Option<&Line> {
        self.lines.iter().find(|line| line.kind == Kind::Component && line.label == label)
    }
}

fn line(row: &str) -> Option<Line> {
    let fields: Vec<&str> = row.split('\t').collect();
    let [old_id, kind, label, name, new_id, road] = fields[..] else { return None };
    let kind = match kind {
        "component" => Kind::Component,
        "property" => Kind::Property,
        "declaration" => Kind::Declaration,
        "edge kind" => Kind::Edge,
        _ => return None,
    };
    let road = match road {
        "label and name" => Road::LabelAndName,
        "another label and name" => Road::AnotherLabel,
        "moved" => Road::Moved,
        "dropped" => Road::Dropped,
        _ => return None,
    };
    let new_id = if road == Road::Dropped && new_id.is_empty() { None } else { Some(Id::from_text(new_id)?) };
    Some(Line { old_id: Id::from_text(old_id)?, kind, label: label.to_owned(), name: name.to_owned(), new_id, road })
}

#[cfg(test)]
mod tests;
