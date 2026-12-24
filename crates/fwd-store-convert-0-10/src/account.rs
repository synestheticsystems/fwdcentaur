//! What a data folder holds, told before anything is made of it: how many records and events, how many
//! records in each component, and the words under each property whose values are of a fixed set.

use std::fmt;
use std::path::Path;

use crate::carry::c8df01cc::shapes::PropertyId;
use crate::carry::c8df01cc::store::OldStore;
use crate::carry::c8df01cc::survey::{ComponentName, StoredWords, Survey, SurveyError};
use crate::folder::{DataFolder, FolderError};

/// The properties that fwd reads as one of a fixed set of words, each by its component's label and its
/// own name.
const WORDED: [(&str, &str); 14] = [
    ("principal", "kind"),
    ("principal", "agent_role"),
    ("task", "status"),
    ("relation", "kind"),
    ("relation", "status"),
    ("codeanchor", "side"),
    ("message", "priority"),
    ("message", "status"),
    ("notification", "notification_type"),
    ("notification", "status"),
    ("notification", "priority"),
    ("scope", "status"),
    ("decision", "status"),
    ("records.closed", "outcome"),
];

#[derive(Debug, thiserror::Error)]
pub enum Refusal {
    #[error(transparent)]
    Folder(#[from] FolderError),
    #[error(transparent)]
    Store(#[from] SurveyError),
}

#[derive(Debug)]
pub struct Account {
    records: usize,
    events: usize,
    /// Each component that has a record, as a person names it, with where its definition was made and
    /// how many records it has.
    components: Vec<(String, &'static str, usize)>,
    /// Each property of [`WORDED`] that the store defines, with its words.
    words: Vec<(String, StoredWords)>,
}

impl Account {
    pub fn of(from: &Path) -> Result<Self, Refusal> {
        let folder = DataFolder::open(from)?;
        let store = OldStore::open(&folder.store()).map_err(SurveyError::from)?;
        Ok(Self::of_store(&Survey::read(&store)?))
    }

    fn of_store(survey: &Survey) -> Self {
        let catalog = &survey.catalog;
        let components = survey.components().into_iter().map(|(component, holders)| {
            let made = match catalog.component_name(&component) {
                ComponentName::BuiltIn(_) => "built in",
                ComponentName::Minted(_) => "minted",
                ComponentName::NodeMade(_) => "made by a node",
            };
            (catalog.model_label(&component), made, holders.records)
        });
        let mut components: Vec<_> = components.collect();
        components.sort();
        let words = WORDED.iter().flat_map(|(label, property)| {
            let labelled = catalog.models.iter().filter(move |(_, definition)| definition.label == *label);
            labelled
                .flat_map(move |(component, _)| catalog.declarations(*component, property))
                .map(|declaration| PropertyId::EntityId(declaration.property))
                .map(|id| (catalog.property_label(&id), survey.words_of(&id)))
        });
        Self { records: survey.records.len(), events: survey.event_count(), components, words: words.collect() }
    }
}

impl fmt::Display for Account {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "{} records, {} events", self.records, self.events)?;
        writeln!(f, "\nrecords in each component:")?;
        for (component, made, records) in &self.components {
            writeln!(f, "{records:>8}  {component}, {made}")?;
        }
        writeln!(f, "\nrecords that have each word, by property:")?;
        for (property, words) in &self.words {
            writeln!(f, "  {property}")?;
            for (word, holders) in &words.present {
                writeln!(f, "{:>8}  {word}", holders.records)?;
            }
            for (word, events) in &words.in_earlier_events_alone {
                writeln!(f, "{events:>8}  {word}, in earlier events alone")?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
