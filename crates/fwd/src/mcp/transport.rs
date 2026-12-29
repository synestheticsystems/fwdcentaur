//! The transport half of the MCP endpoint: the [`Server`], which learns from each request who calls
//! and which projects the call works in ([`Admission`]), and a call's outcome as MCP gives a tool's
//! result ([`result_of`]).

use super::caller::Caller;
use super::{Hosting, Operations, Outcome};
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation, InitializeResult,
    ListToolsResult, PaginatedRequestParams, ServerCapabilities,
};
use rmcp::service::RequestContext;
use rmcp::{ErrorData, RoleServer, ServerHandler};
use serde_json::{json, Map, Value};
use std::future::Future;
use std::sync::Arc;

/// How an endpoint learns who makes a call and which projects the call may work in.
///
/// **What an admission promises.** The caller and the hosting it answers with come from one checked
/// credential, and the hosting's context acts as that caller alone. The [`Operations`] take both as
/// given and cannot tell when they are two people's: the call would then write as the one in the
/// other's projects. So an admission makes both from the credential of the request it is given, for
/// that call, and never from anything the request's arguments say.
///
/// The daemon's credential is local trust: only a process on this machine reaches it, and it gives
/// every thread the same hosting, over the one context all of them act through (serve.rs).
pub trait Admission: Send + Sync + 'static {
    /// What a call admitted here works in.
    type Hosting: Hosting;

    /// Who makes the call that `context` carries, whose `_meta` is `meta`, and what it works in; or
    /// why nothing runs for it, which the caller reads as the tool's refusal.
    fn admit(
        &self,
        context: &RequestContext<RoleServer>,
        meta: &Map<String, Value>,
    ) -> impl Future<Output = std::result::Result<(Caller, Self::Hosting), String>> + Send;
}

/// The endpoint as an MCP server: the transport half, which has each call admitted ([`Admission`])
/// and hands it to the [`Operations`].
pub struct Server<A> {
    ops: Arc<Operations>,
    admission: Arc<A>,
}

impl<A: Admission> Server<A> {
    pub fn new(ops: Arc<Operations>, admission: Arc<A>) -> Server<A> {
        Server { ops, admission }
    }
}

impl<A: Admission> ServerHandler for Server<A> {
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
        let outcome = match self.admission.admit(&context, &meta).await {
            Ok((caller, hosting)) => {
                self.ops.call(&hosting, &caller, &request.name, &request.arguments.unwrap_or_default()).await
            }
            Err(why) => Outcome::refused(why),
        };
        Ok(result_of(outcome).into())
    }
}

/// A call's outcome as MCP gives a tool's result: the command's JSON under `result`, or the
/// refusal under `error`, with what it said beside it under `notes`, as structured content and as
/// text for a client that reads only text. A refusal is a tool error the model reads, not a
/// protocol error.
fn result_of(outcome: Outcome) -> CallToolResult {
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
    use super::super::{tools, Endpoint, NoWake};
    use super::*;
    use fwd_core::project::{NamedProject, Paths};
    use fwd_core::project_graph::ProjectGraph;
    use uuid::Uuid;

    /// What Codex 0.159.2 charges a plugin's tools against the budget all installed plugins share,
    /// about 60,000: each tool's definition plus its server's whole `initialize` instructions.
    /// fwd sends no instructions, and its charge stays at most `CATALOG_BUDGET`, leaving the rest to
    /// the person's other plugins.
    #[test]
    fn what_codex_charges_the_plugins_tools_leaves_room_in_its_shared_budget() {
        let server = Server::new(Arc::new(Operations::new(Endpoint::Daemon, Arc::new(NoWake))), Arc::new(NoHosting));
        let instructions = server.get_info().instructions.unwrap_or_default();
        assert!(instructions.is_empty(), "Codex charges the instructions once per tool: {instructions}");
        let tools = catalog(&tools::specs(), Endpoint::Daemon);
        let charged: usize = served_bytes(&tools) + tools.len() * instructions.len();
        assert!(charged <= CATALOG_BUDGET && CATALOG_BUDGET < 60_000, "{charged}");
    }

    /// An endpoint that admits no call and hosts no project, for the test that reads what the server
    /// says of itself and calls no tool.
    struct NoHosting;
    impl Admission for NoHosting {
        type Hosting = NoHosting;
        async fn admit(
            &self,
            _: &RequestContext<RoleServer>,
            _: &Map<String, Value>,
        ) -> std::result::Result<(Caller, NoHosting), String> {
            Err("the test admits no call".into())
        }
    }
    impl Hosting for NoHosting {
        fn paths(&self) -> &Paths {
            unimplemented!("the test reads no path")
        }
        fn page(&self) -> String {
            unimplemented!("the test reads no page")
        }
        fn projects(&self) -> Vec<(Uuid, String, Option<String>)> {
            Vec::new()
        }
        fn open(&self, _: Uuid) -> Option<(NamedProject, ProjectGraph)> {
            None
        }
    }
}
