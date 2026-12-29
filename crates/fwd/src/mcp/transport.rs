//! The transport half of the MCP endpoint: the [`Server`] that reads who calls from each request, and
//! a call's outcome as MCP gives a tool's result ([`result_of`]).

use super::caller::Caller;
use super::{Operations, Outcome};
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation, InitializeResult,
    ListToolsResult, PaginatedRequestParams, ServerCapabilities,
};
use rmcp::service::RequestContext;
use rmcp::{ErrorData, RoleServer, ServerHandler};
use serde_json::{json, Map, Value};
use std::sync::Arc;

/// The endpoint as an MCP server: the transport half, which reads who calls from each request and
/// hands the call to the [`Operations`].
#[derive(Clone)]
pub struct Server {
    ops: Arc<Operations>,
}

impl Server {
    pub fn new(ops: Arc<Operations>) -> Server {
        Server { ops }
    }
}

impl ServerHandler for Server {
    /// The endpoint's name and build, and no `instructions`. Codex 0.159.2 shows the model the tools
    /// of every plugin's MCP servers, in name order, only within one budget of about 60,000 bytes
    /// that all installed plugins share, and charges each tool its definition plus its server's
    /// whole `instructions`: fwd's 648 characters, charged 74 times, hid all but 48 of its tools.
    /// What they said is in the
    /// tools themselves: `project_list` says what `project` and `scope` are, `whoami` how a thread
    /// is attributed and named, and the plugin's skills the rest.
    fn get_info(&self) -> InitializeResult {
        InitializeResult::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("fwd", crate::BUILD).with_title("fwdcentaur"))
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> std::result::Result<ListToolsResult, ErrorData> {
        Ok(ListToolsResult::with_all_items(self.ops.tools()))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> std::result::Result<CallToolResponse, ErrorData> {
        if !self.ops.has(&request.name) {
            return Err(ErrorData::invalid_params(format!("no tool is named `{}`", request.name), None));
        }
        // The request's `_meta`, which rmcp hands the handler in the context; the request's own copy
        // where the context has none.
        let meta: Map<String, Value> = if context.meta.0 .0.is_empty() {
            request.meta.as_ref().map(|m| m.0 .0.clone()).unwrap_or_default()
        } else {
            context.meta.0 .0.clone()
        };
        let outcome = match Caller::from_codex_meta(&meta) {
            Ok(caller) => self.ops.call(&caller, &request.name, &request.arguments.unwrap_or_default()).await,
            Err(e) => Outcome::refused(format!("{e:#}")),
        };
        Ok(result_of(outcome).into())
    }
}

/// A call's outcome as MCP gives a tool's result: the command's JSON under `result`, or the
/// refusal under `error`, with what it said beside it under `notes`, as structured content and as
/// text for a client that reads only text. A refusal is a tool error the model reads, not a
/// protocol error.
pub fn result_of(outcome: Outcome) -> CallToolResult {
    let Outcome { result, notes, made } = outcome;
    let mut content = Vec::new();
    let (structured, failed) = match result {
        Ok(value) => {
            content.push(ContentBlock::text(serde_json::to_string_pretty(&value).unwrap_or_default()));
            (json!({"result": value, "notes": notes}), false)
        }
        Err(error) => {
            content.push(ContentBlock::text(error.clone()));
            let mut refused = json!({"error": error, "notes": notes});
            if let Some(made) = made {
                content.push(ContentBlock::text(serde_json::to_string_pretty(&made).unwrap_or_default()));
                refused["result"] = made;
            }
            (refused, true)
        }
    };
    for note in &notes {
        content.push(ContentBlock::text(note.clone()));
    }
    let mut result = if failed { CallToolResult::error(content) } else { CallToolResult::success(content) };
    result.structured_content = Some(structured);
    result
}

#[cfg(test)]
mod tests {
    use super::super::catalog::catalog;
    use super::super::catalog::tests::{served_bytes, CATALOG_BUDGET};
    use super::super::{tools, Hosting, NoWake};
    use super::*;
    use fwd_core::project::{NamedProject, Paths};
    use fwd_core::project_graph::ProjectGraph;
    use uuid::Uuid;

    /// What Codex 0.159.2 charges a plugin's tools against the budget all installed plugins share,
    /// about 60,000: each tool's definition plus its server's whole `initialize` instructions
    /// (catalog-limit-report.md). fwd sends no instructions, and its charge stays at most
    /// `CATALOG_BUDGET`, leaving the rest to the person's other plugins.
    #[test]
    fn what_codex_charges_the_plugins_tools_leaves_room_in_its_shared_budget() {
        let server = Server::new(Arc::new(Operations::new(Arc::new(NoHosting), Arc::new(NoWake))));
        let instructions = server.get_info().instructions.unwrap_or_default();
        assert!(instructions.is_empty(), "Codex charges the instructions once per tool: {instructions}");
        let tools = catalog(&tools::specs());
        let charged: usize = served_bytes(&tools) + tools.len() * instructions.len();
        assert!(charged <= CATALOG_BUDGET && CATALOG_BUDGET < 60_000, "{charged}");
    }

    /// A daemon with no project, for the tests that need an `Operations` and read none.
    struct NoHosting;
    impl Hosting for NoHosting {
        fn paths(&self) -> &Paths {
            unimplemented!("the test reads no path")
        }
        fn port(&self) -> u16 {
            0
        }
        fn projects(&self) -> Vec<(Uuid, String, Option<String>)> {
            Vec::new()
        }
        fn open(&self, _: Uuid) -> Option<(NamedProject, ProjectGraph)> {
            None
        }
    }
}
