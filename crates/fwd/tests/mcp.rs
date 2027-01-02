//! The daemon's MCP endpoint (crates/fwd/src/mcp.rs; task jDv1EY7K), called by a real MCP client,
//! rmcp's Streamable HTTP client, against a scratch daemon of each test's own: the lead's and an
//! implementer's work through it, each call attributed to the thread whose metadata it carries, and
//! the same refusals the CLI gives, which the tests compare with the CLI's own where they can; and the
//! active hour that a thread's first call of an hour opens for its session, the one record of fwd's that
//! a tool marked read-only may write.

#[path = "common/clock.rs"]
mod clock;

#[path = "common/environment.rs"]
mod environment;

#[path = "common/read_only_tools.rs"]
mod read_only_tools;

#[path = "common/records.rs"]
mod records;

use anyhow::{anyhow, Context, Result};
use clock::early_in_an_hour;
use fwd_core::anchoring::git;
use fwd_core::daemon::{self, Autostart};
use fwd_core::model::{ActiveHourView, AgentRole, PrincipalView};
use fwd_core::ops;
use fwd_core::project::{NamedProject, Paths};
use read_only_tools::{CallersOwn, MarkedToolArguments};
use records::{differing, records};
use rmcp::model::{CallToolRequestParams, CallToolResult, ErrorCode, RequestMetaObject};
use rmcp::service::{RunningService, ServiceError};
use rmcp::transport::StreamableHttpClientTransport;
use rmcp::{RoleClient, ServiceExt};
use rusqlite::Connection;
use serde_json::{json, Map, Value};
use std::path::PathBuf;
use std::process::Command;

/// A scratch directory holding the daemon's runtime and data directories and a checkout of a new
/// project, `mcp`, which the person `tester` joined. The daemon is stopped when the test ends.
struct Scratch {
    dir: tempfile::TempDir,
    root: PathBuf,
}

impl Scratch {
    fn new() -> Result<Scratch> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().join("app");
        std::fs::create_dir_all(&root)?;
        git(&root, &["init", "-q", "-b", "main"])?;
        git(&root, &["remote", "add", "origin", "git@example.com:t/mcp.git"])?;
        let scratch = Scratch { dir, root };
        scratch.run(&["init", "--name", "mcp", "--handle", "tester"])?;
        Ok(scratch)
    }

    /// `fwd <args>` in the checkout against this scratch daemon only, with none of the caller's
    /// settings that would choose another project, principal or scope: its output, or its error.
    fn output(&self, args: &[&str]) -> Result<std::result::Result<String, String>> {
        self.output_with(args, &[])
    }

    /// `fwd <args>` as [`Scratch::output`] runs it, with `env` set too.
    fn output_with(&self, args: &[&str], env: &[(&str, &str)]) -> Result<std::result::Result<String, String>> {
        let mut command = Command::new(env!("CARGO_BIN_EXE_fwd"));
        command
            .current_dir(&self.root)
            .env("FWD_RUNTIME_DIR", self.dir.path().join("run"))
            .env("FWD_DATA_DIR", self.dir.path().join("data"))
            .env("FWD_DEV_RUNNER_DIR", self.dir.path().join("dev-runner"));
        for name in environment::OF_THE_CALLER {
            command.env_remove(name);
        }
        command.envs(env.iter().copied());
        let out = command.args(args).output()?;
        Ok(if out.status.success() {
            Ok(String::from_utf8(out.stdout)?)
        } else {
            Err(String::from_utf8_lossy(&out.stderr).into_owned())
        })
    }

    fn run(&self, args: &[&str]) -> Result<String> {
        self.output(args)?.map_err(|e| anyhow!("fwd {} failed: {e}", args.join(" ")))
    }

    fn json(&self, args: &[&str]) -> Result<Value> {
        Ok(serde_json::from_str(&self.run(&[&["--format", "json"][..], args].concat())?)?)
    }

    /// The project, and the folders by which a client of this test's own joins the daemon.
    fn project(&self) -> Result<(NamedProject, Paths)> {
        let id = serde_json::from_value(self.json(&["project", "show"])?["id"].clone())?;
        let paths = Paths { runtime_dir: self.dir.path().join("run"), data_dir: self.dir.path().join("data") };
        Ok((NamedProject { id, name: "mcp".into() }, paths))
    }

    /// The URL of this daemon's MCP endpoint.
    fn url(&self) -> Result<String> {
        let status = self.json(&["daemon", "status"])?;
        let port = status["port"].as_u64().ok_or_else(|| anyhow!("no port in {status}"))?;
        Ok(format!("http://127.0.0.1:{port}/mcp"))
    }

    /// A client connected to the endpoint, through `initialize`.
    async fn client(&self) -> Result<RunningService<RoleClient, ()>> {
        Ok(().serve(StreamableHttpClientTransport::from_uri(self.url()?)).await?)
    }

    /// The principals bound to `subject`, as `fwd principal list --all` lists them.
    fn bound_to(&self, subject: &str) -> Result<Vec<Value>> {
        let all = self.json(&["principal", "list", "--all"])?;
        Ok(all.as_array().into_iter().flatten().filter(|p| p["subject"] == json!(subject)).cloned().collect())
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = self.run(&["daemon", "stop"]);
    }
}

/// A Codex thread as the endpoint sees it: the metadata Codex attaches to each of its calls.
#[derive(Clone)]
struct Thread {
    thread: String,
    session: String,
    parent: Option<String>,
}

impl Thread {
    /// A thread no other spawned: its session is its own.
    fn top(id: &str) -> Thread {
        Thread { thread: id.into(), session: id.into(), parent: None }
    }

    /// A subagent `id` that `parent` spawned, in `parent`'s session.
    fn spawned(id: &str, parent: &Thread) -> Thread {
        Thread { thread: id.into(), session: parent.session.clone(), parent: Some(parent.thread.clone()) }
    }

    fn subject(&self) -> String {
        format!("codex:{}/{}", self.session, self.thread)
    }

    /// The `_meta` of a call this thread's model makes, as Codex 0.159.2 sends it.
    fn meta(&self) -> RequestMetaObject {
        let mut turn =
            json!({"thread_id": self.thread, "session_id": self.session, "turn_id": "turn-1", "model": "fake"});
        if let Some(parent) = &self.parent {
            turn["parent_thread_id"] = json!(parent);
            turn["subagent_kind"] = json!("thread_spawn");
        }
        meta(json!({"threadId": self.thread, "sessionId": self.session, "x-codex-turn-metadata": turn}))
    }
}

fn meta(v: Value) -> RequestMetaObject {
    let mut meta = RequestMetaObject::new();
    for (k, v) in v.as_object().cloned().unwrap_or_default() {
        meta.insert(k, v);
    }
    meta
}

fn with_meta(mut params: CallToolRequestParams, meta: RequestMetaObject) -> CallToolRequestParams {
    params.meta = Some(meta);
    params
}

fn object(v: Value) -> Map<String, Value> {
    v.as_object().cloned().unwrap_or_default()
}

/// Calls `tool` with `args` and the project `mcp`, carrying `meta`.
async fn call(
    client: &RunningService<RoleClient, ()>,
    meta: Option<RequestMetaObject>,
    tool: &str,
    args: Value,
) -> Result<CallToolResult> {
    let mut args = object(args);
    args.entry("project").or_insert(json!("mcp"));
    let mut params = CallToolRequestParams::new(tool.to_string()).with_arguments(args);
    if let Some(meta) = meta {
        params.meta = Some(meta);
    }
    Ok(client.call_tool(params).await?)
}

/// What a call answered, failing the test with its refusal.
async fn ok(client: &RunningService<RoleClient, ()>, t: &Thread, tool: &str, args: Value) -> Result<Value> {
    let r = call(client, Some(t.meta()), tool, args.clone()).await?;
    let s = r.structured_content.clone().unwrap_or_default();
    if r.is_error == Some(true) {
        return Err(anyhow!("{tool} {args} was refused: {}", s["error"]));
    }
    Ok(s["result"].clone())
}

/// Why a call was refused, failing the test when it was not.
async fn refused(
    client: &RunningService<RoleClient, ()>,
    meta: Option<RequestMetaObject>,
    tool: &str,
    args: Value,
) -> Result<String> {
    let r = call(client, meta, tool, args.clone()).await?;
    let s = r.structured_content.clone().unwrap_or_default();
    if r.is_error != Some(true) {
        return Err(anyhow!("{tool} {args} was not refused: {s}"));
    }
    Ok(s["error"].as_str().unwrap_or_default().to_string())
}

/// What `read` gives once `done` holds of it, read again every 100 ms for up to ten seconds.
async fn until<F, Fut>(mut read: F, done: impl Fn(&Value) -> bool) -> Result<Value>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<Value>>,
{
    let mut last = Value::Null;
    for _ in 0..100 {
        last = read().await?;
        if done(&last) {
            return Ok(last);
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    Err(anyhow!("never: {last}"))
}

/// The id of what a call that makes something made.
fn made(v: &Value) -> String {
    v["record"]["id"].as_str().unwrap_or_default().to_string()
}

/// A client connects with `initialize`, lists the tools, which are the CLI's commands with none
/// taking an actor, and discovers the project before anything is made.
#[tokio::test(flavor = "multi_thread")]
async fn a_client_initializes_lists_the_tools_and_finds_the_project_without_being_made_anyone() -> Result<()> {
    let s = Scratch::new()?;
    let client = s.client().await?;
    let info = client.peer_info().ok_or_else(|| anyhow!("no server info"))?;
    assert_eq!(info.server_info.as_ref().map(|i| i.name.as_str()), Some("fwd"));
    // No instructions: Codex charges a plugin server's instructions to each of its tools against
    // the budget every installed plugin shares, which hid many of fwd's tools
    // (crates/fwd/src/mcp/transport.rs, `get_info`).
    assert_eq!(info.instructions, None);
    let tools = client.list_all_tools().await?;
    let names: Vec<&str> = tools.iter().map(|t| t.name.as_ref()).collect();
    for name in [
        "project_list",
        "whoami",
        "task_create",
        "task_submit",
        "task_accept",
        "inbox",
        "inbox_pop",
        "context",
        "reply",
        "principal_add",
    ] {
        assert!(names.contains(&name), "{name} in {names:?}");
    }
    // A thread's first call of it makes the thread's principal, so it is not said to only read.
    let context = tools.iter().find(|t| t.name == "context").ok_or_else(|| anyhow!("no context"))?;
    assert!(context.annotations.is_none(), "{:?}", context.annotations);
    // `prime` is the name `fwd context` had before, which the command line alone still reads.
    for absent in
        ["watch", "daemon_stop", "init", "principal_bind", "admin_bind", "anchor_create", "scope_attach_dir", "prime"]
    {
        assert!(!names.contains(&absent), "{absent} is not offered");
    }
    for tool in &tools {
        let properties = tool.input_schema["properties"].as_object().cloned().unwrap_or_default();
        assert!(!properties.contains_key("as"), "{} takes no actor", tool.name);
    }
    let t = Thread::top("019a0000-0000-7000-8000-00000000a001");
    let projects = ok(&client, &t, "project_list", json!({})).await;
    // `project_list` takes no `project`; the helper adds one, which it refuses.
    assert!(projects.is_err());
    let r = client
        .call_tool(with_meta(CallToolRequestParams::new("project_list").with_arguments(Map::new()), t.meta()))
        .await?;
    let listed = &r.structured_content.unwrap_or_default()["result"];
    assert_eq!(listed.as_array().map(|l| l.len()), Some(1), "{listed}");
    assert_eq!(listed[0]["name"], "mcp");
    // The CLI's full help for a tool's command, which the catalog abridges.
    let r = client
        .call_tool(with_meta(
            CallToolRequestParams::new("help").with_arguments(object(json!({"command": "task_start"}))),
            t.meta(),
        ))
        .await?;
    let help = r.structured_content.unwrap_or_default()["result"]["help"].as_str().unwrap_or_default().to_string();
    assert!(help.contains("Start the task") && help.contains("--scope"), "{help}");
    let whoami = ok(&client, &t, "whoami", json!({})).await?;
    assert_eq!(whoami["subject"], json!(t.subject()));
    assert_eq!(whoami["principal"], Value::Null);
    assert_eq!(whoami["first_write_makes"]["role"], "implementer", "a top-level thread is not taken for a lead");
    assert!(s.bound_to(&t.subject())?.is_empty(), "discovery made no one");
    Ok(())
}

/// `context` with `session` answers with what the own thread of that session holds, whichever agent's it
/// is, as `fwd context --session` prints it, and only reads: the thread that calls is made no principal, and
/// nothing of the session's is marked. Without `session` it reads for the thread that calls, which the same
/// call makes a principal.
#[tokio::test(flavor = "multi_thread")]
async fn a_thread_reads_another_sessions_context_and_is_made_no_one() -> Result<()> {
    let s = Scratch::new()?;
    let client = s.client().await?;
    let lead = Thread::top("019f2d3a-0000-7000-8000-0000000000d1");
    ok(&client, &lead, "principal_add", json!({"handle": "lead-dee", "role": "lead"})).await?;
    let task = made(&ok(&client, &lead, "task_create", json!({"title": "Retry on disconnect"})).await?);
    ok(&client, &lead, "task_start", json!({"id": task})).await?;
    s.run(&["--as", "tester", "ask", "Which backoff?", "--to", "lead-dee"])?;
    // An agent of a harness no source names.
    let (project, paths) = s.project()?;
    let joined = daemon::ensure_daemon(&paths, &project, Autostart::Never).await?;
    let reviewer = Some(AgentRole::Reviewer);
    let other = ops::add_principal(&joined.graph, "rev-zed", reviewer, None, None, None, Some("zed9:s1/main"));
    joined.while_writing(other).await?;

    let reader = Thread::top("019f2d3a-0000-7000-8000-0000000000d2");
    let before = s.json(&["principal", "list", "--all"])?;
    for (session, name) in [(lead.session.as_str(), "lead-dee"), ("s1", "rev-zed"), ("zed9:s1", "rev-zed")] {
        let read = ok(&client, &reader, "context", json!({"session": session})).await?;
        assert_eq!(read["principals"][0]["name"], name, "{session}: {read}");
        assert_eq!(read, s.json(&["context", "--session", session])?, "{session}");
    }
    let held = ok(&client, &reader, "context", json!({"session": lead.session, "include": ["assigned"]})).await?;
    assert_eq!(held["principals"][0]["sections"][0]["records"][0]["id"], json!(task), "{held}");
    let unknown = ok(&client, &reader, "context", json!({"session": "s2"})).await?;
    assert_eq!(unknown["state"], "unbound", "{unknown}");
    assert_eq!(unknown, s.json(&["context", "--session", "s2"])?);
    assert_eq!(s.json(&["principal", "list", "--all"])?, before, "the reads made and stamped no principal");
    assert_eq!(s.json(&["--as", "lead-dee", "inbox", "--unread"])?.as_array().map(Vec::len), Some(1));

    let own = ok(&client, &reader, "context", json!({})).await?;
    assert_eq!(own["principals"][0]["name"], s.bound_to(&reader.subject())?[0]["handle"], "{own}");
    Ok(())
}

/// What a lead and a triage agent are told to do is among the notes of their own `context`, and no note of a
/// call in which another thread names their session.
#[tokio::test(flavor = "multi_thread")]
async fn a_call_that_names_a_session_is_told_nothing_its_agent_is_to_do() -> Result<()> {
    let s = Scratch::new()?;
    let client = s.client().await?;
    let notes = async |t: &Thread, args: Value| {
        let answer = call(&client, Some(t.meta()), "context", args).await?.structured_content.unwrap_or_default();
        assert_eq!(answer["result"]["state"], "bound", "{answer}");
        Ok::<_, anyhow::Error>(answer["notes"].clone())
    };
    let reader = Thread::top("019f2d3a-0000-7000-8000-0000000000d5");
    ok(&client, &reader, "principal_add", json!({"handle": "impl-hal", "role": "implementer"})).await?;
    let lead = Thread::top("019f2d3a-0000-7000-8000-0000000000d6");
    ok(&client, &lead, "principal_add", json!({"handle": "lead-ida", "role": "lead"})).await?;
    let triage = Thread::top("019f2d3a-0000-7000-8000-0000000000d7");
    let named = json!({"handle": "triage-jo", "role": "triage", "project_wide": true});
    ok(&client, &triage, "principal_add", named).await?;
    // It serves nothing once it no longer serves the project.
    ok(&client, &triage, "principal_scope_project_wide", json!({"withdraw": true})).await?;
    for (agent, told) in [(&lead, "no triage agent answers"), (&triage, "holds triage and serves no scope")] {
        let own = notes(agent, json!({})).await?;
        assert!(own.to_string().contains(told), "{own}");
        assert_eq!(notes(&reader, json!({"session": agent.session})).await?, json!([]), "{told}");
    }
    Ok(())
}

/// A reader that has a principal reads the session of an agent that has one, and nothing of either changes:
/// not when it was last at work, not what waits for it unread, and not the hours its session was active in.
#[tokio::test(flavor = "multi_thread")]
async fn a_read_of_another_sessions_context_changes_nothing_of_its_reader_or_of_its_agent() -> Result<()> {
    let s = Scratch::new()?;
    let client = s.client().await?;
    let (project, paths) = s.project()?;
    let joined = daemon::ensure_daemon(&paths, &project, Autostart::Never).await?;
    let reader = Thread::top("019f2d3a-0000-7000-8000-0000000000d3");
    let agent = Thread::top("019f2d3a-0000-7000-8000-0000000000d4");
    // Bound here and not by a call of theirs, which would open the hour for their sessions.
    for (thread, name) in [(&reader, "impl-fay"), (&agent, "impl-gil")] {
        let (role, subject) = (Some(AgentRole::Implementer), thread.subject());
        let bound = ops::add_principal(&joined.graph, name, role, None, None, None, Some(&subject));
        joined.while_writing(bound).await?;
        s.run(&["--as", "tester", "ask", "Which backoff?", "--to", name])?;
        until(async || s.json(&["--as", name, "inbox", "--unread"]), |unread| unread[0].is_object()).await?;
    }
    let hours = async || {
        let hours = joined.graph.all::<ActiveHourView>().await?;
        Ok::<_, anyhow::Error>(hours.iter().map(|hour| hour.session()).collect::<Result<Vec<_>, _>>()?)
    };
    let state = async || {
        let mut stamps = Vec::new();
        for principal in joined.graph.all::<PrincipalView>().await? {
            stamps.push((principal.handle()?, principal.last_active()?));
        }
        stamps.sort();
        let inboxes = (s.json(&["--as", "impl-fay", "inbox"])?, s.json(&["--as", "impl-gil", "inbox"])?);
        Ok::<_, anyhow::Error>((stamps, inboxes, hours().await?))
    };

    let before = state().await?;
    assert_eq!(before.2, [""; 0], "no session was active yet");
    let read = ok(&client, &reader, "context", json!({"session": agent.session})).await?;
    assert_eq!(read["principals"][0]["name"], "impl-gil", "{read}");
    assert_eq!(state().await?, before);
    ok(&client, &reader, "context", json!({})).await?;
    assert_eq!(hours().await?, [format!("codex:{}", reader.session)], "its own context is its session's work");
    Ok(())
}

/// The tools that only read the intentions and the build make the thread that calls them no principal, which
/// is why they are marked as only reading, and answer what the commands print.
#[tokio::test(flavor = "multi_thread")]
async fn a_thread_reads_the_intentions_and_what_the_build_can_do_and_is_made_no_one() -> Result<()> {
    let s = Scratch::new()?;
    let client = s.client().await?;
    let t = Thread::top("019f2d3a-0000-7000-8000-0000000000e1");
    let words = "A reader never loses\nwhere they were.";
    let id = made(&s.json(&["intention", "create", "Readers keep their place", "--words", words])?);

    let shown = ok(&client, &t, "intention_show", json!({"id": id})).await?;
    assert_eq!((&shown["id"], &shown["words"]), (&json!(id), &json!(words)));
    assert_eq!(shown, s.json(&["intention", "show", &id])?);
    assert_eq!(ok(&client, &t, "intention_list", json!({})).await?, json!([shown]));
    assert_eq!(ok(&client, &t, "intention_list", json!({"active": true})).await?, json!([]));
    assert_eq!(ok(&client, &t, "capabilities", json!({})).await?, s.json(&["capabilities"])?);
    assert!(s.bound_to(&t.subject())?.is_empty(), "no read made a principal");

    let params = CallToolRequestParams::new("help").with_arguments(object(json!({"command": "intention_reword"})));
    let help = client.call_tool(with_meta(params, t.meta())).await?.structured_content.unwrap_or_default();
    assert!(help["result"]["help"].as_str().is_some_and(|help| help.contains("--said-by")), "{help}");
    Ok(())
}

/// A thread writes down what the person wants, works by it and ends it, through the tools alone, and its
/// `context` shows after each step what the step did. A text is taken as it is given, `-` among them, which
/// the command line reads as standard input.
#[tokio::test(flavor = "multi_thread")]
async fn a_thread_works_an_intention_through_the_tools_from_its_making_to_its_end() -> Result<()> {
    let s = Scratch::new()?;
    let client = s.client().await?;
    let t = Thread::top("019f2d3a-0000-7000-8000-0000000000e2");
    ok(&client, &t, "principal_add", json!({"handle": "lead-eve", "role": "lead"})).await?;
    // The section of the active intentions stands first.
    let active = async || {
        let context = ok(&client, &t, "context", json!({})).await?;
        assert_eq!(context["sections"][0]["section"], "active_intentions", "{context}");
        Ok::<_, anyhow::Error>(context["sections"][0]["records"].clone())
    };

    let words = "- a reader never loses\n- where they were";
    let args = json!({"title": "Readers keep their place", "words": words, "said_by": "tester"});
    let id = made(&ok(&client, &t, "intention_create", args).await?);
    assert_eq!(active().await?, json!([]), "made, and assigned to no one");

    ok(&client, &t, "intention_assign", json!({"id": id})).await?;
    let assigned = active().await?;
    assert_eq!((&assigned[0]["id"], &assigned[0]["words"]), (&json!(id), &json!(words)), "{assigned}");
    assert_eq!(assigned[0]["speaker_handle"], "tester", "{assigned}");
    let listed = ok(&client, &t, "intention_list", json!({"active": true})).await?;
    assert_eq!(listed, json!([ok(&client, &t, "intention_show", json!({"id": id})).await?]));

    let response = ok(&client, &t, "intention_respond", json!({"id": id, "text": "-"})).await?;
    assert_eq!(response["content"], "-", "{response}");

    let reworded = json!({"id": id, "title": "Readers find their place", "said_by": "tester", "note": "as you said"});
    ok(&client, &t, "intention_reword", reworded).await?;
    let reworded = active().await?;
    assert_eq!((&reworded[0]["title"], &reworded[0]["words"]), (&json!("Readers find their place"), &json!(words)));

    let ended = json!({"id": id, "reason": "The page keeps it", "said_by": "tester"});
    assert_eq!(ok(&client, &t, "intention_fulfil", ended).await?["status"], "fulfilled");
    assert_eq!(active().await?[0]["status"], "fulfilled", "still assigned, and no longer active");
    assert_eq!(ok(&client, &t, "intention_list", json!({"active": true})).await?, json!([]));

    assert_eq!(ok(&client, &t, "intention_unassign", json!({"id": id})).await?, json!({"retracted": 1}));
    assert_eq!(active().await?, json!([]));

    let other = made(&ok(&client, &t, "intention_create", json!({"title": "Dark pages", "words": "Dark."})).await?);
    let withdrawn = ok(&client, &t, "intention_withdraw", json!({"id": other, "reason": "-", "note": "-"})).await?;
    assert_eq!((&withdrawn["status"], &withdrawn["closed_reason"]), (&json!("withdrawn"), &json!("-")));
    let said = ok(&client, &t, "message_list", json!({})).await?;
    let said: Vec<&Value> = said.as_array().into_iter().flatten().map(|message| &message["content"]).collect();
    assert!(said.contains(&&json!("Withdrawn: -\n\n-")), "the reason, and the note after it: {said:?}");
    assert_eq!(s.bound_to(&t.subject())?.len(), 1, "one principal did all of it");
    Ok(())
}

/// A call without the thread's metadata, or with metadata that disagrees with itself, is refused
/// and runs nothing: no principal is made, nothing is written. An unknown tool is a protocol error,
/// and so is `prime`, the name `fwd context` had before, which only the command line still reads.
#[tokio::test(flavor = "multi_thread")]
async fn a_call_fwd_cannot_attribute_is_refused_and_runs_nothing() -> Result<()> {
    let s = Scratch::new()?;
    let client = s.client().await?;
    let before = s.json(&["task", "list"])?;
    let why = refused(&client, None, "task_create", json!({"title": "anonymous"})).await?;
    assert!(why.contains("cannot tell which thread makes this call"), "{why}");
    let forged = meta(json!({
        "threadId": "t-a", "sessionId": "t-a",
        "x-codex-turn-metadata": {"thread_id": "t-b", "session_id": "t-a"},
    }));
    let why = refused(&client, Some(forged), "task_create", json!({"title": "forged"})).await?;
    assert!(why.contains("are not the thread_id and session_id"), "{why}");
    let half = meta(json!({"threadId": "t-a", "sessionId": "t-a"}));
    let why = refused(&client, Some(half), "task_create", json!({"title": "half"})).await?;
    assert!(why.contains("x-codex-turn-metadata"), "{why}");
    assert_eq!(s.json(&["task", "list"])?, before, "nothing was written");
    let all = s.json(&["principal", "list", "--all"])?;
    assert!(
        all.as_array().unwrap().iter().all(|p| p["handle"].as_str().is_some_and(|h| !h.starts_with("codex-"))),
        "{all}"
    );
    // An actor typed as an argument is refused as an argument the tool does not take.
    let t = Thread::top("t-arg");
    let why = refused(&client, Some(t.meta()), "task_create", json!({"title": "x", "as": "tester"})).await?;
    assert!(why.contains("takes no argument `as`"), "{why}");
    for name in ["no_such_tool", "prime"] {
        let unknown =
            client.call_tool(with_meta(CallToolRequestParams::new(name).with_arguments(Map::new()), t.meta())).await;
        let Err(ServiceError::McpError(error)) = unknown else {
            return Err(anyhow!("{name} is not refused as a protocol error: {unknown:?}"));
        };
        assert_eq!(error.code, ErrorCode::INVALID_PARAMS, "{name}");
        assert_eq!(error.message, format!("no tool is named `{name}`"));
    }
    Ok(())
}

/// A lead thread files work and reviews it; a subagent it spawned takes the work, asks, puts the
/// work on hold while it waits, and submits. Every call is attributed to the thread that made it,
/// each thread made one principal on its first write, and the CLI's transitions, dependencies,
/// review rule and inbox semantics hold through the endpoint, as does what the CLI gives of a task
/// on hold.
#[tokio::test(flavor = "multi_thread")]
async fn a_lead_and_its_implementer_work_through_the_endpoint_as_themselves() -> Result<()> {
    let s = Scratch::new()?;
    let client = s.client().await?;
    let lead = Thread::top("019a1111-0000-7000-8000-0000000000aa");
    let worker = Thread::spawned("019a1111-0000-7000-8000-0000000000bb", &lead);

    // The lead names itself with its role before it writes, as an agent of the CLI does; no
    // principal is made for it first.
    let named = ok(&client, &lead, "principal_add", json!({"handle": "lead-a", "role": "lead"})).await?;
    assert_eq!(named["record"]["subject"], json!(lead.subject()));
    // The lead files two tasks, the second after the first.
    let first =
        ok(&client, &lead, "task_create", json!({"title": "Connector", "needs_review": true, "label": ["feature"]}))
            .await?;
    let first_id = made(&first);
    let second = ok(&client, &lead, "task_create", json!({"title": "Use the connector", "after": [first_id]})).await?;
    let second_id = made(&second);
    let leads = s.bound_to(&lead.subject())?;
    assert_eq!(leads.len(), 1, "{leads:?}");
    let lead_principal = leads[0].clone();
    assert_eq!(lead_principal["agent_role"], "lead");
    assert_eq!(lead_principal["handle"], "lead-a");
    assert_eq!(first["record"]["created_by"], lead_principal["id"], "attributed to the lead's thread");
    assert_eq!(second["record"]["readiness"]["state"], "not_ready");

    // The implementer's next task is the first; its first read of its own tasks made it, as an
    // implementer, named after the end of its thread id.
    let next = ok(&client, &worker, "task_next", json!({"claim": true})).await?;
    assert_eq!(next["id"], json!(first_id));
    assert_eq!(next["claimed"], json!(true));
    let workers = s.bound_to(&worker.subject())?;
    assert_eq!((workers.len(), workers[0]["agent_role"].as_str()), (1, Some("implementer")));
    assert_eq!(workers[0]["handle"], "codex-000000bb");
    let worker_principal = workers[0].clone();
    assert_eq!(next["assignee"], worker_principal["id"]);

    // A transition the task's status does not allow is refused in the CLI's words.
    let why = refused(&client, Some(worker.meta()), "task_accept", json!({"id": second_id})).await?;
    let cli = s.output(&["--as", "tester", "task", "accept", &second_id])?.expect_err("the CLI refuses it too");
    assert!(why.contains("is not allowed from open") && cli.contains(&why), "MCP: {why}\nCLI: {cli}");

    // The implementer asks the lead, by name, about the task; the lead sees it in its inbox, which
    // a list leaves unread and a pop marks read, and replies through the notification, settling it.
    let lead_handle = lead_principal["handle"].as_str().unwrap();
    let question =
        ok(&client, &worker, "ask", json!({"to": lead_handle, "about": first_id, "text": "Retry on 503?"})).await?;
    assert_eq!(question["record"]["author"], worker_principal["id"]);
    // While it waits for the answer the implementer puts the task on hold: the tools give it as
    // on hold, and list it among the tasks on hold and not among those in progress, until the
    // implementer releases it, which leaves it open to start again.
    let waits = "waits for lead-a's answer";
    let why = refused(&client, Some(worker.meta()), "task_hold", json!({"id": first_id, "reason": " "})).await?;
    assert!(why.contains("hold needs a note saying why"), "a hold for no reason is refused: {why}");
    let held = ok(&client, &worker, "task_hold", json!({"id": first_id, "reason": waits})).await?;
    assert_eq!((&held["status"], &held["hold_reason"]), (&json!("on_hold"), &json!(waits)), "{held}");
    for (status, lists_it) in [("on_hold", true), ("in_progress", false)] {
        let listed = ok(&client, &worker, "task_list", json!({"status": status})).await?;
        let ids: Vec<&str> = listed.as_array().into_iter().flatten().filter_map(|t| t["id"].as_str()).collect();
        assert_eq!(ids.contains(&first_id.as_str()), lists_it, "the tasks that are {status}: {listed}");
    }
    let released = ok(&client, &worker, "task_release", json!({"id": first_id})).await?;
    assert_eq!((&released["status"], &released["hold_reason"]), (&json!("open"), &Value::Null), "{released}");
    let resumed = ok(&client, &worker, "task_start", json!({"id": first_id})).await?;
    assert_eq!(resumed["status"], json!("in_progress"), "{resumed}");
    // The daemon's routing service tells the lead a moment after the question is written.
    let listed = until(
        || ok(&client, &lead, "inbox", json!({"unread": true})),
        |l| l.as_array().is_some_and(|l| l.iter().any(|n| n["type"] == "question_asked")),
    )
    .await?;
    let asked: Vec<&Value> = listed.as_array().unwrap().iter().filter(|n| n["type"] == "question_asked").collect();
    assert_eq!(asked.len(), 1, "{listed}");
    let notification = asked[0]["id"].as_str().unwrap().to_string();
    assert_eq!(ok(&client, &lead, "inbox", json!({"unread": true})).await?, listed, "a list marks nothing read");
    let replied = ok(&client, &lead, "reply", json!({"id": notification, "text": "Yes, three times."})).await?;
    assert_eq!(replied["settled"], json!(notification));
    assert_eq!(replied["record"]["author"], lead_principal["id"]);
    // The reply reaches the implementer a moment later; each pop marks what it printed read.
    let mut popped: Vec<Value> = Vec::new();
    for _ in 0..100 {
        popped.extend(ok(&client, &worker, "inbox_pop", json!({})).await?.as_array().cloned().unwrap_or_default());
        if popped.iter().any(|n| n["type"] == "replied") {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    assert!(popped.iter().any(|n| n["type"] == "replied"), "{popped:?}");
    assert_eq!(ok(&client, &worker, "inbox_pop", json!({})).await?, json!([]), "a pop marks what it printed read");

    // The implementer submits; it cannot accept its own submission; the lead accepts.
    let submitted = ok(&client, &worker, "task_submit", json!({"id": first_id, "evidence": "tests pass"})).await?;
    assert_eq!(submitted["status"], "in_review");
    let why = refused(&client, Some(worker.meta()), "task_accept", json!({"id": first_id})).await?;
    assert!(why.contains("the submitter cannot accept their own submission"), "{why}");
    let accepted = ok(&client, &lead, "task_accept", json!({"id": first_id, "note": "good"})).await?;
    assert_eq!(accepted["status"], "done");
    let shown = ok(&client, &lead, "task_show", json!({"id": second_id})).await?;
    assert_eq!(shown["readiness"]["state"], "ready", "the dependency is done: {shown}");

    // The CLI reads what the endpoint wrote, attributed as it was.
    let cli = s.json(&["task", "show", &first_id, "--include", "messages"])?;
    assert_eq!(cli["status"], "done");
    let authors: Vec<&str> =
        cli["messages"].as_array().unwrap().iter().filter_map(|m| m["author_handle"].as_str()).collect();
    assert!(
        authors.contains(&lead_handle) && authors.contains(&worker_principal["handle"].as_str().unwrap()),
        "{authors:?}"
    );
    Ok(())
}

/// Two threads are two principals; one thread's first calls arriving together make one; a thread
/// resumed with a new connection is the same principal; and a thread that names itself first is
/// made as it says.
#[tokio::test(flavor = "multi_thread")]
async fn each_thread_is_one_principal_however_its_calls_arrive() -> Result<()> {
    let s = Scratch::new()?;
    let a = Thread::top("019a2222-0000-7000-8000-00000000000a");
    let b = Thread::top("019a2222-0000-7000-8000-00000000000b");
    let client = std::sync::Arc::new(s.client().await?);
    let mut calls = Vec::new();
    for n in 0..8 {
        let (client, a) = (client.clone(), a.clone());
        calls.push(tokio::spawn(async move {
            ok(&client, &a, "task_create", json!({"title": format!("together {n}")})).await
        }));
    }
    let mut creators = std::collections::HashSet::new();
    for c in calls {
        creators.insert(c.await??["record"]["created_by"].as_str().unwrap().to_string());
    }
    assert_eq!(creators.len(), 1, "one principal for one thread: {creators:?}");
    assert_eq!(s.bound_to(&a.subject())?.len(), 1);

    let by_b = ok(&client, &b, "task_create", json!({"title": "by b"})).await?;
    assert!(!creators.contains(by_b["record"]["created_by"].as_str().unwrap()), "another thread is another principal");

    // Resumed: a new connection, the same thread.
    let again = s.client().await?;
    let resumed = ok(&again, &a, "task_create", json!({"title": "after resume"})).await?;
    assert!(creators.contains(resumed["record"]["created_by"].as_str().unwrap()));

    // A thread that names itself before it writes is made with its name and role, bound to it.
    let c = Thread::top("019a2222-0000-7000-8000-00000000000c");
    let named = ok(&again, &c, "principal_add", json!({"handle": "reviewer-c", "role": "reviewer"})).await?;
    assert_eq!((named["handle"].as_str(), named["agent_role"].as_str()), (Some("reviewer-c"), Some("reviewer")));
    assert_eq!(named["subject"], json!(c.subject()));
    let wrote = ok(&again, &c, "task_create", json!({"title": "by c"})).await?;
    assert_eq!(wrote["record"]["created_by"], named["id"]);
    // A thread bound already is refused a second name, as an agent of the CLI is.
    let why =
        refused(&again, Some(c.meta()), "principal_add", json!({"handle": "other-c", "role": "implementer"})).await?;
    assert!(why.contains("a subject binds one principal"), "{why}");
    // A thread's principal retired writes nothing until it comes back, as the CLI's does.
    ok(&again, &c, "principal_retire", json!({"handle": "reviewer-c"})).await?;
    let why = refused(&again, Some(c.meta()), "task_create", json!({"title": "retired"})).await?;
    assert!(why.contains("is retired"), "{why}");
    ok(&again, &c, "principal_add", json!({"handle": "reviewer-c"})).await?;
    ok(&again, &c, "task_create", json!({"title": "back"})).await?;
    Ok(())
}

/// A lead from before automatic attachment, which worked by `--as` (lead-codex), is carried over to
/// its thread by the person, in a terminal (`fwd admin bind`), and by no tool the thread calls; the
/// bind takes only such a lead, and never replaces a principal the thread has already.
#[tokio::test(flavor = "multi_thread")]
async fn the_person_binds_a_lead_from_before_to_its_thread_and_nothing_else() -> Result<()> {
    let s = Scratch::new()?;
    s.run(&["--as", "lead-old", "principal", "add", "lead-old", "--role", "lead"])?;
    let client = s.client().await?;
    let t = Thread::top("019a3333-0000-7000-8000-00000000000a");
    let whoami = ok(&client, &t, "whoami", json!({"project": "mcp"})).await?;
    assert_eq!(whoami["principal"], Value::Null);
    let bind = whoami["bind_instead"].as_str().unwrap();
    assert!(bind.contains(&format!("fwd admin bind <its name> --subject {} --project 'mcp'", t.subject())), "{whoami}");
    let by_itself = "by the thread itself, from its shell, in a Codex not started inside a Claude Code session: fwd --as <its name> --project 'mcp' principal bind <its name>; or";
    assert!(bind.contains(by_itself), "{whoami}");
    // No tool lets a thread take over another principal: its name is another's.
    let why = refused(&client, Some(t.meta()), "principal_add", json!({"handle": "lead-old", "role": "lead"})).await?;
    assert!(why.contains("is taken"), "{why}");

    s.run(&["admin", "bind", "lead-old", "--subject", &t.subject()])?;
    let wrote = ok(&client, &t, "task_create", json!({"title": "as the old lead"})).await?;
    let old = s
        .json(&["principal", "list"])?
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["handle"] == "lead-old")
        .cloned()
        .unwrap();
    assert_eq!(wrote["record"]["created_by"], old["id"]);
    assert_eq!(s.bound_to(&t.subject())?.len(), 1);

    // A thread that wrote first has a principal of its own, which the bind never replaces.
    s.run(&["--as", "lead-two", "principal", "add", "lead-two", "--role", "lead"])?;
    let u = Thread::top("019a3333-0000-7000-8000-00000000000b");
    let first = ok(&client, &u, "task_create", json!({"title": "first by u"})).await?;
    let refused_bind = s.output(&["admin", "bind", "lead-two", "--subject", &u.subject()])?.expect_err("bound already");
    assert!(refused_bind.contains("nothing was bound"), "{refused_bind}");
    let after = ok(&client, &u, "task_create", json!({"title": "still u's own"})).await?;
    assert_eq!(after["record"]["created_by"], first["record"]["created_by"]);
    // The way out when the thread was made a principal first, even by a call that was refused:
    // the person retires that one, and the bind then takes the thread, unbinding it.
    s.run(&["--as", "lead-three", "principal", "add", "lead-three", "--role", "lead"])?;
    let w = Thread::top("019a3333-0000-7000-8000-00000000000d");
    let why = refused(&client, Some(w.meta()), "comment", json!({"first": "no task named"})).await?;
    assert!(!why.is_empty());
    let stub = s.bound_to(&w.subject())?;
    assert_eq!(stub.len(), 1, "the refused write made the thread a principal");
    let first_try = s.output(&["admin", "bind", "lead-three", "--subject", &w.subject()])?.expect_err("bound already");
    assert!(first_try.contains("retire @"), "{first_try}");
    s.run(&["principal", "retire", stub[0]["id"].as_str().unwrap()])?;
    s.run(&["admin", "bind", "lead-three", "--subject", &w.subject()])?;
    let as_lead = ok(&client, &w, "task_create", json!({"title": "as lead-three"})).await?;
    let three = s
        .json(&["principal", "list"])?
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["handle"] == "lead-three")
        .cloned()
        .unwrap();
    assert_eq!(as_lead["record"]["created_by"], three["id"]);
    let bound = s.bound_to(&w.subject())?;
    assert_eq!(bound.len(), 1, "the retired stub was unbound: {bound:?}");
    // Only a lead is bound so; and to a Codex thread alone, not to an agent of Claude Code's or of an
    // issuer the command line knows no harness by, though its subject is well formed.
    s.run(&["--as", "impl-x", "principal", "add", "impl-x", "--role", "implementer"])?;
    let v = Thread::top("019a3333-0000-7000-8000-00000000000c");
    let not_lead = s.output(&["admin", "bind", "impl-x", "--subject", &v.subject()])?.expect_err("not a lead");
    assert!(not_lead.contains("is not a lead"), "{not_lead}");
    let by_the_thread = "or is bound by the thread from its shell, `fwd --as <its name> principal bind <its name>`";
    assert!(not_lead.contains(by_the_thread), "{not_lead}");
    for subject in ["claude-code:s/main", "zed9:s/main"] {
        let not_codexs = s.output(&["admin", "bind", "lead-two", "--subject", subject])?.expect_err("not Codex");
        let words = format!("`{subject}` is not a Codex thread's subject, `codex:<session id>/<thread id>`, which `whoami` over the daemon's MCP endpoint gives the thread that calls it; a Claude Code agent takes over a principal from before the plugin itself, with `fwd --as <name> principal bind <name>`");
        assert!(not_codexs.contains(&words), "{not_codexs}");
    }
    // An agent cannot run the person's bind: a Claude Code agent that named itself is refused.
    let agent = [("FWD_CLAUDE_SESSION", "s-1"), ("FWD_CLAUDE_AGENT", "main")];
    s.output_with(&["principal", "add", "claude-lead", "--role", "lead"], &agent)?.map_err(|e| anyhow!(e))?;
    let refused_agent =
        s.output_with(&["admin", "bind", "lead-two", "--subject", &v.subject()], &agent)?.expect_err("refused");
    assert!(refused_agent.contains("is the person's"), "{refused_agent}");
    Ok(())
}

/// The commands `whoami` gives a thread nobody is bound to name its project quoted for a shell, whatever
/// the name holds.
#[tokio::test(flavor = "multi_thread")]
async fn the_binds_a_thread_is_given_quote_the_projects_name() -> Result<()> {
    let s = Scratch::new()?;
    s.run(&["project", "rename", "gamma's"])?;
    let t = Thread::top("019a3333-0000-7000-8000-00000000000e");
    let whoami = ok(&s.client().await?, &t, "whoami", json!({"project": "gamma's"})).await?;
    let bind = whoami["bind_instead"].as_str().unwrap_or_default();
    assert_eq!(bind.matches(r"--project 'gamma'\''s'").count(), 2, "{whoami}");
    Ok(())
}

/// A thread two principals at work are bound to is refused at the endpoint with the way out it has in its
/// shell.
#[tokio::test(flavor = "multi_thread")]
async fn a_thread_two_principals_are_bound_to_is_told_how_it_retires_one() -> Result<()> {
    let s = Scratch::new()?;
    let t = Thread::top("019a3333-0000-7000-8000-00000000000f");
    let shown = s.json(&["project", "show"])?;
    let project = NamedProject { id: shown["id"].as_str().unwrap_or_default().parse()?, name: "mcp".into() };
    let paths = Paths { runtime_dir: s.dir.path().join("run"), data_dir: s.dir.path().join("data") };
    let daemon = daemon::ensure_daemon(&paths, &project, Autostart::Never).await?;
    for name in ["impl-one", "impl-two"] {
        let (role, subject) = (Some(AgentRole::Implementer), t.subject());
        let adding = ops::add_principal(&daemon.graph, name, role, None, None, None, Some(&subject));
        daemon.while_writing(adding).await?;
    }
    let client = s.client().await?;
    for (tool, args) in [("whoami", json!({"project": "mcp"})), ("task_create", json!({"title": "by whom"}))] {
        let why = refused(&client, Some(t.meta()), tool, args).await?;
        assert!(why.contains("or the thread itself does from its shell, where a command given `--as`"), "{why}");
    }
    Ok(())
}

/// A thread with no principal names itself, or names itself as another's successor, through
/// `principal_add`, with nothing made for it first; `principal_succeed` from such a thread is
/// refused as the CLI refuses it, making nothing; and several first `principal_add`s of one thread
/// make one principal.
#[tokio::test(flavor = "multi_thread")]
async fn a_thread_names_itself_or_succeeds_another_with_no_principal_made_first() -> Result<()> {
    let s = Scratch::new()?;
    s.run(&["--as", "lead-fwd", "principal", "add", "lead-fwd", "--role", "lead"])?;
    let client = std::sync::Arc::new(s.client().await?);
    let r = Thread::top("019a4444-0000-7000-8000-00000000000a");
    let why = refused(&client, Some(r.meta()), "principal_succeed", json!({"handle": "lead-fwd"})).await?;
    assert!(why.contains("has not named itself"), "{why}");
    assert!(s.bound_to(&r.subject())?.is_empty(), "no stub was made");
    let successor = ok(&client, &r, "principal_add", json!({"handle": "lead-codex", "succeeds": "lead-fwd"})).await?;
    assert_eq!(
        (successor["record"]["agent_role"].as_str(), successor["succeeded"]["active"].as_bool()),
        (Some("lead"), Some(false))
    );
    assert_eq!(s.bound_to(&r.subject())?.len(), 1);

    let n = Thread::top("019a4444-0000-7000-8000-00000000000b");
    let mut calls = Vec::new();
    for _ in 0..4 {
        let (client, n) = (client.clone(), n.clone());
        calls.push(tokio::spawn(async move {
            call(&client, Some(n.meta()), "principal_add", json!({"handle": "reviewer-n", "role": "reviewer"})).await
        }));
    }
    for c in calls {
        c.await??;
    }
    assert_eq!(s.bound_to(&n.subject())?.len(), 1, "one principal for one thread's first names");
    Ok(())
}

/// A thread bound under one session that calls under another is refused before any principal is
/// made, rather than becoming a second principal with its inbox and work split: a subagent, and a
/// thread bound as the root of its own session tree that calls under another's.
#[tokio::test(flavor = "multi_thread")]
async fn a_thread_seen_under_another_session_is_refused_not_split() -> Result<()> {
    let s = Scratch::new()?;
    let client = s.client().await?;
    let root = Thread::top("019a5555-0000-7000-8000-00000000000a");
    let child = Thread::spawned("019a5555-0000-7000-8000-00000000000b", &root);
    ok(&client, &child, "task_create", json!({"title": "by the child"})).await?;
    let moved = Thread { session: "019a5555-0000-7000-8000-0000000000ff".into(), ..child.clone() };
    let why = refused(&client, Some(moved.meta()), "task_create", json!({"title": "split"})).await?;
    assert!(why.contains("under another session"), "{why}");
    assert!(s.bound_to(&moved.subject())?.is_empty());
    let top = Thread::top("019a5555-0000-7000-8000-00000000000c");
    ok(&client, &top, "task_create", json!({"title": "by a root"})).await?;
    let moved = Thread::spawned("019a5555-0000-7000-8000-00000000000c", &root);
    let why = refused(&client, Some(moved.meta()), "task_create", json!({"title": "split"})).await?;
    assert!(why.contains(&format!("as {}, under another session", top.subject())), "{why}");
    assert!(s.bound_to(&moved.subject())?.is_empty());
    Ok(())
}

/// A thread is split by no principal but one at work that Codex's own issuer names: it writes, as a
/// principal made for it, where an agent of another issuer has its id in another session, and, seen
/// under another session than before, once the person has retired the principal it had there.
#[tokio::test(flavor = "multi_thread")]
async fn neither_another_issuers_agent_nor_a_retired_principal_under_another_session_refuses_a_thread() -> Result<()> {
    let s = Scratch::new()?;
    let client = s.client().await?;
    let thread = Thread::top("019a5555-0000-7000-8000-00000000000d");
    let same_id = [("FWD_CLAUDE_SESSION", "s-1"), ("FWD_CLAUDE_AGENT", thread.thread.as_str())];
    s.output_with(&["principal", "add", "claude-impl", "--role", "implementer"], &same_id)?.map_err(|e| anyhow!(e))?;
    assert_eq!(s.bound_to(&format!("claude-code:s-1/{}", thread.thread))?.len(), 1);
    ok(&client, &thread, "task_create", json!({"title": "beside another issuer's"})).await?;
    let before = s.bound_to(&thread.subject())?;
    assert_eq!(before.len(), 1);

    let moved = Thread { session: "019a5555-0000-7000-8000-0000000000ff".into(), ..thread.clone() };
    refused(&client, Some(moved.meta()), "task_create", json!({"title": "split"})).await?;
    s.run(&["principal", "retire", before[0]["id"].as_str().unwrap()])?;
    ok(&client, &moved, "task_create", json!({"title": "made anew"})).await?;
    assert_eq!(s.bound_to(&moved.subject())?.len(), 1);
    Ok(())
}

/// The daemon's own environment, inherited from whichever command started it, means nothing to a
/// call: an `FWD_SCOPE`, `FWD_AS`, `CLAUDE_CODE_SESSION_ID`, or the Claude desktop app's id for a
/// session (`CLAUDE_CODE_HOST_SESSION_ID`, and the stamp's copy of it) there neither puts a call in a
/// scope, nor makes it act as anyone, nor refuses it, and the Codex thread acts as itself.
#[tokio::test(flavor = "multi_thread")]
async fn the_daemons_environment_means_nothing_to_a_call() -> Result<()> {
    let s = Scratch::new()?;
    let scope =
        s.json(&["scope", "create", "Inherited", "--intention", "x"])?["record"]["id"].as_str().unwrap().to_string();
    s.run(&["daemon", "stop"])?;
    let inherited = [
        ("FWD_SCOPE", scope.as_str()),
        ("FWD_AS", "tester"),
        ("FWD_PROJECT", "elsewhere"),
        ("CLAUDE_CODE_SESSION_ID", "s-inherited"),
        ("CLAUDE_CODE_HOST_SESSION_ID", "local_inherited"),
        ("FWD_CLAUDE_APP_SESSION", "local_inherited"),
    ];
    s.output_with(&["daemon", "start"], &inherited)?.map_err(|e| anyhow!(e))?;
    let client = s.client().await?;
    let t = Thread::top("019a6666-0000-7000-8000-00000000000a");
    let made = ok(&client, &t, "task_create", json!({"title": "no scope"})).await?;
    assert_eq!(made["record"]["scopes"], json!([]), "{made}");
    let tester =
        s.json(&["principal", "list"])?.as_array().unwrap().iter().find(|p| p["handle"] == "tester").cloned().unwrap();
    assert_ne!(made["record"]["created_by"], tester["id"]);
    let whoami = ok(&client, &t, "whoami", json!({})).await?;
    assert_eq!(whoami["subject"], json!(t.subject()));
    let in_scope = ok(&client, &t, "task_create", json!({"title": "in scope", "scope": scope})).await?;
    // `scope` is read as the CLI reads --scope: an id or its first characters, not a title.
    let by_title = refused(&client, Some(t.meta()), "task_create", json!({"title": "x", "scope": "Inherited"})).await?;
    let cli = s.output(&["--scope", "Inherited", "task", "create", "x"])?.expect_err("the CLI refuses a title too");
    assert!(cli.contains(&by_title), "MCP: {by_title}\nCLI: {cli}");
    assert_eq!(in_scope["record"]["scopes"][0]["id"], json!(scope));
    Ok(())
}

/// The endpoint answers only a process on this machine that is not a web page: a request carrying
/// an `Origin`, as a browser's does, is refused before it reaches MCP.
#[tokio::test(flavor = "multi_thread")]
async fn a_web_page_cannot_reach_the_endpoint() -> Result<()> {
    use std::io::{Read, Write};
    let s = Scratch::new()?;
    let url = s.url()?;
    let authority = url.trim_start_matches("http://").trim_end_matches("/mcp").to_string();
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}).to_string();
    let send = |origin: Option<&str>| -> Result<String> {
        let mut stream = std::net::TcpStream::connect(&authority)?;
        let origin = origin.map(|o| format!("Origin: {o}\r\n")).unwrap_or_default();
        write!(
            stream,
            "POST /mcp HTTP/1.1\r\nHost: {authority}\r\n{origin}Content-Type: application/json\r\nAccept: application/json, text/event-stream\r\nMCP-Protocol-Version: 2025-06-18\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )?;
        let mut answer = String::new();
        stream.read_to_string(&mut answer)?;
        Ok(answer)
    };
    let from_page = send(Some(&format!("http://{authority}")))?;
    assert!(from_page.starts_with("HTTP/1.1 403"), "{from_page}");
    let from_process = send(None)?;
    assert!(from_process.starts_with("HTTP/1.1 200"), "{from_process}");
    Ok(())
}

/// A thread's first tool call of an hour opens the hour for the thread's session, a read that makes no
/// principal among them, and a call of a thread it spawned, which is of the same session, adds no record.
/// What the endpoint answers of itself is no command, and opens none.
#[tokio::test]
async fn a_threads_first_call_of_an_hour_opens_it_for_its_session() -> Result<()> {
    early_in_an_hour();
    let s = Scratch::new()?;
    let client = s.client().await?;
    let (project, paths) = s.project()?;
    let joined = daemon::ensure_daemon(&paths, &project, Autostart::Never).await?;
    let sessions = async || {
        let hours = joined.graph.all::<ActiveHourView>().await?;
        Ok::<_, anyhow::Error>(hours.iter().map(|hour| hour.session()).collect::<Result<Vec<_>, _>>()?)
    };

    let lead = Thread::top("019f2d3a-0000-7000-8000-0000000000c1");
    ok(&client, &lead, "whoami", json!({})).await?;
    assert_eq!(sessions().await?, [""; 0]);
    ok(&client, &lead, "context", json!({"session": lead.session})).await?;
    assert_eq!(sessions().await?, [""; 0], "a read that names a session is none of that session's own");
    ok(&client, &lead, "task_list", json!({})).await?;
    assert!(s.bound_to(&lead.subject())?.is_empty(), "the read made a principal");
    assert_eq!(sessions().await?, [format!("codex:{}", lead.session)]);

    let spawned = Thread::spawned("019f2d3a-0000-7000-8000-0000000000c2", &lead);
    ok(&client, &spawned, "task_create", json!({"title": "Retry on disconnect"})).await?;
    assert_eq!(sessions().await?, [format!("codex:{}", lead.session)]);
    Ok(())
}

/// Each tool the daemon marks read-only is called by a thread that has a principal, with something of its own
/// for the tool to find, whose stamp or whose notification would show, and by one that has none, whose principal
/// would: each time by a session that has run nothing in the hour, and then by the same one again. No record of
/// the store is changed, and beside a definition of the database's own one alone is made: the present hour as an
/// active one of the calling thread's session, by the first call and not the second, and by what the endpoint
/// answers of itself not even that.
#[tokio::test(flavor = "multi_thread")]
async fn a_tool_marked_read_only_writes_nothing_but_its_sessions_active_hour() -> Result<()> {
    let s = Scratch::new()?;
    let client = s.client().await?;
    let (project, paths) = s.project()?;
    let joined = daemon::ensure_daemon(&paths, &project, Autostart::Never).await?;
    let graph = &joined.graph;
    let person = ops::principals(graph).await?.first().ok_or_else(|| anyhow!("no one made the project"))?.id();
    let called_with = MarkedToolArguments::made(graph, "mcp", person).await?;
    let calls = called_with.calls(&client.list_all_tools().await?);

    // Made from here and not by their threads, whose first calls are still to come.
    let mut callers = Vec::new();
    for n in 0..calls.len() {
        let named = Thread::top(&format!("019f2d3a-0000-7000-8000-0000000f{n:04}"));
        let role = Some(AgentRole::Implementer);
        let handle = format!("impl-{n}");
        let id = ops::add_principal(graph, &handle, role, None, None, None, Some(&named.subject())).await?;
        let unnamed = Thread::top(&format!("019f2d3a-0000-7000-8000-0000000e{n:04}"));
        callers.push([(named, Some(CallersOwn::made(graph, id, person).await?)), (unnamed, None)]);
    }
    // The daemon writes the notifications these are owed, and is done once the last of them stands: two to each
    // thread, and to the person one of each question asked of them.
    let told = async || {
        let mut told = vec![ops::inbox(graph, person, true).await?.len()];
        for own in callers.iter().flatten().filter_map(|(_, own)| own.as_ref()) {
            told.push(ops::inbox(graph, own.principal, true).await?.len());
        }
        Ok(json!(told))
    };
    let owed = json!([vec![calls.len()], vec![2; calls.len()]].concat());
    until(told, |told| *told == owed).await?;

    let store = Connection::open(paths.store_path())?;
    let mut before = records(&store)?;
    assert!(
        called_with.ids().iter().all(|id| before.contains_key(*id)),
        "the store is not read: {} records",
        before.len()
    );
    for (call, callers) in calls.iter().zip(&callers) {
        let tool = &call.tool;
        early_in_an_hour();
        for (thread, own) in callers {
            let arguments = call.arguments(own.as_ref());
            for first in [true, false] {
                let params = CallToolRequestParams::new(tool.clone()).with_arguments(arguments.clone());
                let answer = client.call_tool(with_meta(params, thread.meta())).await?;
                assert_ne!(answer.is_error, Some(true), "{tool} was refused: {:?}", answer.structured_content);
                call.assert_found(&answer.structured_content.unwrap_or_default(), own.as_ref());
                let after = records(&store)?;
                let wrote = differing(&before, &after);
                let what = format!("{tool} {}, marked read-only, wrote {wrote:?}", json!(arguments));
                if first && !["project_list", "whoami", "help"].contains(&tool.as_str()) {
                    let [hour] = wrote[..] else { panic!("{what}, and not its session's active hour alone") };
                    assert!(!before.contains_key(hour), "{what}, which stood before");
                    let hour: ActiveHourView = graph.get(hour.parse()?).await.with_context(|| what.clone())?;
                    let now = fwd_core::now_ms();
                    assert_eq!(hour.session()?, format!("codex:{}", thread.session), "{what}");
                    assert_eq!(hour.hour()?, now - now.rem_euclid(3_600_000), "{what}");
                    assert_eq!(hour.project()?.id(), graph.project().id(), "{what}");
                } else {
                    assert_eq!(wrote, [""; 0], "{what}");
                }
                before = after;
            }
        }
    }
    Ok(())
}
