//! What a tool that the hosted endpoint marks read-only writes.

use super::clock::early_in_an_hour;
use super::{assistant, records, Hosted};
use crate::on_a_worker;
use anyhow::Result;
use fwd_core::model::AgentRole;
use fwd_core::{ops, routing};
use read_only_tools::{assert_wrote_its_hour_alone, CallersOwn, MarkedToolArguments};
use serde_json::json;

#[path = "../../../../tests/common/read_only_tools.rs"]
mod read_only_tools;

/// Each tool the hosted endpoint marks read-only is called by an assistant that has a principal, with something of
/// its own for the tool to find, whose stamp or whose notification would show, and by one that has none, whose
/// principal would: each time by one that has run nothing in the hour, and then by the same one again. Every call is
/// answered. No record of the store is changed, and beside a definition of the database's own one alone is made: the
/// present hour as an active one of the assistant's session, by the first call and not the second, and by what the
/// endpoint answers of itself not even that.
#[test]
fn a_tool_marked_read_only_writes_nothing_but_its_sessions_active_hour() -> Result<()> {
    on_a_worker(async {
        let hosted = Hosted::new().await?;
        let graph = &hosted.garden;
        let lead = ops::add_principal(graph, "gardener", Some(AgentRole::Lead), None, None, None, None).await?;
        let called_with = MarkedToolArguments::made(graph, "garden", lead).await?;
        let calls = called_with.calls(&hosted.operations.tools());

        // Made from here and not by their first calls, which are still to come.
        let mut callers = Vec::new();
        for n in 0..calls.len() {
            let (bound, unbound) = (assistant(&format!("bo-{n}")), assistant(&format!("ada-{n}")));
            let (role, subject) = (Some(AgentRole::Implementer), bound.subject());
            let id = ops::add_principal(graph, &format!("impl-{n}"), role, None, None, None, Some(&subject)).await?;
            let own = CallersOwn::made(graph, id, lead).await?;
            // A daemon's routing tells it of these, and no daemon runs here.
            let asked = routing::plan_for_message(graph, &graph.get(own.asked_of_it).await?).await?;
            let assigned = routing::plan_for_assignee(graph, &graph.get(own.task).await?, None, Some(lead)).await?;
            routing::apply(graph, &[asked, assigned].concat()).await?;
            assert_eq!(ops::inbox(graph, id, true).await?.len(), 2);
            callers.push([(bound, Some(own)), (unbound, None)]);
        }

        let mut before = hosted.records().await?;
        let ids = called_with.ids();
        assert!(ids.iter().all(|id| before.contains_key(*id)), "the store is not read: {} records", before.len());
        for (call, callers) in calls.iter().zip(&callers) {
            early_in_an_hour();
            for (caller, own) in callers {
                let (tool, arguments) = (&call.tool, call.arguments(own.as_ref()));
                let session = caller.subject().split_once('/').expect("an agent's subject").0.to_string();
                for first in [true, false] {
                    let answer = hosted.operations.call(&hosted.hosting, caller, tool, &arguments).await.result;
                    let what = format!("{tool} {}", json!(arguments));
                    call.assert_found(&answer.unwrap_or_else(|why| panic!("{what} was refused: {why}")), own.as_ref());
                    let after = hosted.records().await?;
                    assert_wrote_its_hour_alone(graph, (tool, &what, first), &session, &before, &after).await?;
                    before = after;
                }
            }
        }
        Ok(())
    })
}
