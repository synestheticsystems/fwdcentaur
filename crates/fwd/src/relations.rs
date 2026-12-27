//! The relations that `fwd relations`, `fwd task show --include relations`, `fwd task explain` and
//! `fwd graph` print, each with the thing at its other end named, and what these commands say of the
//! relations they leave out: those of kinds this build does not know, as a store in which another build
//! wrote may hold. A command that leaves none out prints its answer alone.

use crate::{App, Format};
use ankurah::EntityId;
use anyhow::Result;
use fwd_core::model::{RelationKind, RelationView, RelationsOfUnknownKinds};
use fwd_core::ops;
use fwd_core::project_graph::ProjectGraph;
use serde_json::{json, Map, Value};
use std::collections::BTreeSet;

/// The relations of one record as a command prints them ([`of_record`]).
pub(crate) struct RecordRelations {
    /// Those from the record.
    pub(crate) out: Vec<Value>,
    /// Those to the record.
    pub(crate) into: Vec<Value>,
    /// Those of kinds this build does not know, which are in neither list.
    pub(crate) passed_over: RelationsOfUnknownKinds,
}

/// The relations from the record `id` and those to it, of `kind` when one is given, whichever project
/// made them.
pub(crate) async fn of_record(
    graph: &ProjectGraph,
    id: EntityId,
    kind: Option<RelationKind>,
) -> Result<RecordRelations> {
    let mut passed_over = RelationsOfUnknownKinds::default();
    let out = with_other_ends(graph, ops::relations_from(graph, id, kind).await?, true, &mut passed_over).await?;
    let into = with_other_ends(graph, ops::relations_to(graph, id, kind).await?, false, &mut passed_over).await?;
    Ok(RecordRelations { out, into, passed_over })
}

/// Each of `relations`, oldest first, with `other`, the thing at the end that is not the record
/// they touch (its `to` for a relation `out` of it, else its `from`), followed wherever in the node
/// it is and named as a message's references name things (`ops::reference_json`: its id, kind and
/// name, and `project` for a record of another project). One of a kind this build does not know is
/// counted in `passed_over` instead.
async fn with_other_ends(
    graph: &ProjectGraph,
    mut relations: Vec<RelationView>,
    out: bool,
    passed_over: &mut RelationsOfUnknownKinds,
) -> Result<Vec<Value>> {
    // By the id last, since a task's relations are made with it at one moment.
    relations.sort_by_key(|r| (r.created().unwrap_or(0), r.id()));
    let mut listed = Vec::with_capacity(relations.len());
    for r in &relations {
        // Read whole first, so that one with a part that cannot be read fails the command whatever its
        // kind.
        let mut v = ops::json_of_relation(r)?;
        if passed_over.count_if_unknown(r)? {
            continue;
        }
        v["other"] = ops::reference_json(graph, if out { r.to_id()? } else { r.from_id()? }).await?;
        listed.push(v);
    }
    Ok(listed)
}

/// The accepted and proposed relations of the project that touch one of `tasks`, the tasks `fwd graph`
/// lists, each end that is not one of them named as `other`, followed wherever in the node it is
/// (`ops::reference_json`); and those of them of kinds this build does not know, which the list leaves
/// out.
pub(crate) async fn touching(
    graph: &ProjectGraph,
    tasks: &BTreeSet<EntityId>,
) -> Result<(Vec<Value>, RelationsOfUnknownKinds)> {
    let relations: Vec<RelationView> = graph.fetch("status = 'accepted' OR status = 'proposed'").await?;
    let mut edges = Vec::new();
    let mut passed_over = RelationsOfUnknownKinds::default();
    for r in &relations {
        // Read whole first, as in `with_other_ends`.
        let mut e = ops::json_of_relation(r)?;
        let (from, to) = (r.from_id()?, r.to_id()?);
        let other = match (tasks.contains(&from), tasks.contains(&to)) {
            (false, false) => continue,
            (true, true) => None,
            (true, false) => Some(to),
            (false, true) => Some(from),
        };
        if passed_over.count_if_unknown(r)? {
            continue;
        }
        if let Some(other) = other {
            e["other"] = ops::reference_json(graph, other).await?;
        }
        edges.push(e);
    }
    Ok((edges, passed_over))
}

/// Prints `answer`, a command's, and says what its read passed over.
pub(crate) fn print(app: &App, mut answer: Value, passed_over: &RelationsOfUnknownKinds) -> Result<()> {
    let after = say_in(app, &mut answer, passed_over);
    app.print(answer)?;
    say_after(app, after);
    Ok(())
}

/// Says in `answer`, about to be printed, what its read passed over: as JSON, an object says it as
/// `relations_passed_over`, how many (`count`) and how many of each word (`kinds`). An answer printed for
/// people, and a list, which has no fields, have no place for it, and the line that says it is given back
/// for [`say_after`]; none where nothing was passed over.
pub(crate) fn say_in(app: &App, answer: &mut Value, passed_over: &RelationsOfUnknownKinds) -> Option<String> {
    if passed_over.is_empty() {
        return None;
    }
    match answer.as_object_mut() {
        Some(fields) if app.format != Format::Text => {
            let kinds: Map<String, Value> = passed_over.by_word().map(|(word, n)| (word.into(), json!(n))).collect();
            fields.insert("relations_passed_over".into(), json!({"count": passed_over.count(), "kinds": kinds}));
            None
        }
        _ => Some(format!("fwd: passed over {passed_over}")),
    }
}

/// Says the line [`say_in`] gave back, once the answer is printed: beneath it for people, and beside a
/// list printed as JSON, whose reader parses the whole of standard output.
pub(crate) fn say_after(app: &App, line: Option<String>) {
    let Some(line) = line else { return };
    match app.format {
        Format::Text => println!("{line}"),
        _ => app.note(line),
    }
}
