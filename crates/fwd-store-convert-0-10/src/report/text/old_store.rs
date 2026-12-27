//! What an old store holds, as a run read it: its records and events, how many records are in each
//! component, and the words under each property that fwd reads one of a fixed set from.

use std::fmt::{self, Write};

use crate::carry::c8df01cc::survey::{ComponentName, FixedWords, Survey};

/// The account of `survey`, with the words under each of the properties `worded`.
pub fn text(survey: &Survey, worded: &[FixedWords]) -> String {
    let mut text = String::new();
    write(&mut text, survey, worded).expect("a string takes whatever is written to it");
    text
}

fn write(f: &mut String, survey: &Survey, worded: &[FixedWords]) -> fmt::Result {
    let catalog = &survey.catalog;
    writeln!(f, "{} records, {} events", survey.records.len(), survey.event_count())?;
    writeln!(f, "\nrecords in each component:")?;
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
    for (component, made, records) in components {
        writeln!(f, "{records:>8}  {component}, {made}")?;
    }
    writeln!(f, "\nrecords that have each word, by property:")?;
    for FixedWords { component, property, .. } in worded {
        for id in catalog.properties_named(component, property) {
            writeln!(f, "  {}", catalog.property_label(&id))?;
            let words = survey.words_of(&id);
            for (word, holders) in &words.present {
                writeln!(f, "{:>8}  {word}", holders.records)?;
            }
            for (word, events) in &words.in_earlier_events_alone {
                writeln!(f, "{events:>8}  {word}, in earlier events alone")?;
            }
        }
    }
    Ok(())
}
