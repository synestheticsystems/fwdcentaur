//! Whole answers as text, over a made-up quay.

mod comments;
mod does_not_read;
mod explained;
mod how_the_words_stand;
mod reasons;
mod ties;
mod whole_answers;

use super::made_up::Quay;
use super::*;
use crate::keeping::search_index::handed_in::record::VersionedRecord;
use crate::keeping::search_index::made_up::{self, About, Tested};
use crate::search::made_up::{lead, thing, unbound, unnamed};
use crate::search::searcher::{ActiveThing, ComesBy};
use crate::search::SearchOptions;
use fwd_core::rules;
use fwd_core::search_contract::likeness::LikenessOff;

fn options() -> SearchOptions<'static> {
    SearchOptions::default()
}

/// A message on a task, a decision, a scope or nothing.
fn message<'a>(id: &'a str, asks: bool, text: &'a str, on: [Option<&'a str>; 3]) -> VersionedRecord<'a> {
    let [task, decision, scope] = on;
    let message = if asks { made_up::question(id, text) } else { made_up::comment(id, text) };
    made_up::about(message, About { task, decision, scope, thread: None })
}

/// The line of the result whose reference is `reference`.
fn line_of(lines: &[String], reference: &str) -> String {
    let found = lines.iter().find(|line| line.starts_with(reference));
    found.unwrap_or_else(|| panic!("no line of {reference}: {lines:#?}")).clone()
}

/// A quay with work under way, by which a line can say every way in which a record is tied to it.
fn at_work() -> Result<Quay, Box<dyn std::error::Error>> {
    let mut quay = Quay::new()?;
    quay.scope("scope-lanterns", "Lanterns")?;
    quay.task("workMine-task", "Wipe glass")?;
    quay.task("workHers-task", "Fill oil")?;
    quay.task("needed00-task", "Buy oil")?;
    quay.task("parent00-task", "Light the quay")?;
    quay.decision("decision-12", 12, "Glass is wiped")?;
    quay.add(message("k3Lm9QxT-question", true, "Who wipes?", [Some("parent00-task"), None, None]), "open")?;
    quay.relate("cites", "workMine-task", "decision-12")?;
    quay.relate("depends_on", "workMine-task", "needed00-task")?;
    quay.relate("subtask_of", "workMine-task", "parent00-task")?;
    Ok(quay)
}

const WORK: [ActiveThing<'static>; 3] = [
    ActiveThing { record: "workMine-task", kind: SearchedKind::Task, comes_by: ComesBy::Searcher },
    ActiveThing { record: "workHers-task", kind: SearchedKind::Task, comes_by: ComesBy::Agent("quay-builder") },
    ActiveThing { record: "k3Lm9QxT-question", kind: SearchedKind::Question, comes_by: ComesBy::Searcher },
];

#[test]
fn a_record_is_named_by_as_much_of_its_id_as_the_cores_short_reference_has() -> Tested {
    let id = "k3-Lm_9QxTbQ7xK3aLm2Pq8Rt5Vw1Yc4Df6Gh0Jk3NU";
    assert_eq!(short(id), rules::short_id(&id.parse()?));
    Ok(())
}
