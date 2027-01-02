//! The tool `search` of the daemon's MCP endpoint, as a Codex thread calls it: the same answer as the command gives, from
//! where the thread works.

use crate::codex_thread::Thread;
use crate::hosted::Hosted;
use crate::{found, ines, search, task, Ran};
use ankurah::EntityId;
use anyhow::{bail, Context, Result};
use fwd_core::model::{ActiveHourView, AgentRole};
use fwd_core::ops::{self, CreateDecision, CreateScope, CreateTask};
use fwd_core::project_graph::ProjectGraph;
use rmcp::model::CallToolRequestParams;
use rmcp::service::RunningService;
use rmcp::transport::StreamableHttpClientTransport;
use rmcp::{RoleClient, ServiceExt};
use serde_json::{json, Value};
use std::collections::BTreeSet;

/// A client of the endpoint, whose calls start in alpha.
pub(crate) struct Endpoint(RunningService<RoleClient, ()>);

impl Endpoint {
    pub(crate) async fn of(hosted: &Hosted) -> Result<Endpoint> {
        let url = format!("http://127.0.0.1:{}/mcp", hosted.running().await?.pf.port);
        Ok(Endpoint(().serve(StreamableHttpClientTransport::from_uri(url)).await?))
    }

    /// The lines of the answer to `thread`'s search for `args`.
    pub(crate) async fn searches(&self, thread: &Thread, mut args: Value) -> Result<Vec<String>> {
        args["project"] = json!("alpha");
        let args = args.as_object().cloned().context("no arguments")?;
        let mut search = CallToolRequestParams::new("search").with_arguments(args);
        search.meta = Some(thread.meta());
        let answer = self.0.call_tool(search).await?;
        let said = answer.structured_content.context("no structured content")?;
        if answer.is_error == Some(true) {
            bail!("the search was refused: {}", said["error"]);
        }
        Ok(serde_json::from_value(said["result"]["lines"].clone())?)
    }
}

async fn agent(graph: &ProjectGraph, name: &str, subject: &str) -> Result<EntityId> {
    ops::add_principal(graph, name, Some(AgentRole::Implementer), None, None, None, Some(subject)).await
}

/// Makes a scope named `place`, in which `agent` has a task in progress that cites a decision about lanterns.
async fn works_at(graph: &ProjectGraph, agent: EntityId, place: &str) -> Result<EntityId> {
    let scope = ops::create_scope(graph, agent, CreateScope { title: place.into(), ..Default::default() }).await?;
    let ruled = CreateDecision { title: format!("Lanterns hang at the {place}"), ..Default::default() };
    let decision = ops::create_decision(graph, agent, ruled).await?;
    let rigs = CreateTask { title: format!("Rig the {place}"), scope: Some(scope), ..Default::default() };
    let rigs = ops::create_task(graph, agent, rigs).await?;
    ops::cite(graph, agent, rigs, decision, None).await?;
    ops::start(graph, agent, rigs, None).await?;
    Ok(scope)
}

/// Waits until the search index holds `relations` relations, which it takes in after the records that they tie.
async fn holds_relations(hosted: &Hosted, relations: usize) -> Result<()> {
    let wanted = [relations.to_string()];
    hosted.comes_to_hold("the relations", "SELECT count(*) || '' FROM relation_seen", &wanted).await?;
    hosted.is_current().await?;
    Ok(())
}

/// The store holds more than a search prints, work of another agent, and a record of another project. The scope that is
/// named is that agent's, where the searcher would not stand without naming it.
#[tokio::test(flavor = "multi_thread")]
async fn the_tool_and_the_command_give_one_searcher_the_same_answer() -> Result<()> {
    let hosted = Hosted::new()?;
    let client = hosted.client(&hosted.alpha).await?;
    let graph = &client.graph;
    let thread = Thread::top("t-quay");
    works_at(graph, agent(graph, "quay-lead", &thread.subject()).await?, "quay").await?;
    let pier = works_at(graph, agent(graph, "pier-lead", "codex:t-pier/t-pier").await?, "pier").await?;
    for nth in 1..=7 {
        task(graph, &format!("Count the lanterns of boat {nth}")).await?;
    }
    let beta = hosted.client(&hosted.beta).await?;
    task(&beta.graph, "Sell the lanterns").await?;
    found(&hosted, &["lanterns", "--all-projects", "--limit", "20"], "Sell the lanterns").await?;
    holds_relations(&hosted, 4).await?;

    let endpoint = Endpoint::of(&hosted).await?;
    let scope = pier.to_base64();
    let rows: [(&[&str], Value); 5] = [
        (&[], json!({})),
        (&["--scope", &scope], json!({"scope": scope})),
        (&["--limit", "3", "--explain"], json!({"limit": 3, "explain": true})),
        (&["--kind", "decision", "--kind", "scope"], json!({"kind": ["decision", "scope"]})),
        (&["--all-projects", "--limit", "20"], json!({"all_projects": true, "limit": 20})),
    ];
    for (typed, mut args) in rows {
        args["query"] = json!("lanterns");
        let by_the_tool = endpoint.searches(&thread, args).await?;
        let command = [&["lanterns", "--as", "quay-lead"], typed].concat();
        let Ran { code, printed, said } = Ran::of(search(&hosted, "text", &command).output()?)?;
        assert_eq!(code, Some(0), "{said}");
        assert_eq!(by_the_tool, printed.lines().collect::<Vec<_>>(), "{typed:?}");
        assert!(by_the_tool.len() > 2 && by_the_tool[0].contains(", for quay-lead in "), "{by_the_tool:#?}");
    }
    drop((endpoint, client, beta));
    hosted.stop().await
}

/// The two hold a task each, so that each is told what the other holds.
#[tokio::test(flavor = "multi_thread")]
async fn a_subagent_gets_its_sessions_answer_but_for_its_name_and_for_who_holds_what() -> Result<()> {
    let hosted = Hosted::new()?;
    let client = hosted.client(&hosted.alpha).await?;
    let graph = &client.graph;
    let lead = Thread::top("t-quay");
    let hand = Thread::spawned("t-hand", &lead);
    for (thread, name, title) in [(&lead, "quay-lead", "Count the lanterns"), (&hand, "quay-hand", "Hang the lanterns")]
    {
        let agent = agent(graph, name, &thread.subject()).await?;
        let holds = ops::create_task(graph, agent, CreateTask { title: title.into(), ..Default::default() }).await?;
        ops::start(graph, agent, holds, None).await?;
    }
    task(graph, "Sell the lanterns").await?;
    found(&hosted, &["lanterns"], "Sell the lanterns").await?;
    hosted.is_current().await?;

    let endpoint = Endpoint::of(&hosted).await?;
    let of_the_lead = endpoint.searches(&lead, json!({"query": "lanterns"})).await?;
    let of_the_hand = endpoint.searches(&hand, json!({"query": "lanterns"})).await?;
    let first = "3 of 3 in alpha, for quay-lead in no scope, with 2 tasks active in your session";
    assert!(of_the_lead[0].starts_with(first), "{of_the_lead:#?}");
    let held = of_the_lead.iter().filter(|line| line.contains("held ")).count();
    assert_eq!(held, 2, "{of_the_lead:#?}");

    let as_the_hand_reads_it = |line: &String| {
        let (by_it, by_the_hand) = ("held by you", "held in your session by quay-hand");
        match (line.contains(by_it), line.contains(by_the_hand)) {
            (true, _) => line.replace(by_it, "held in your session by quay-lead"),
            (_, true) => line.replace(by_the_hand, by_it),
            _ => line.replace(", for quay-lead in ", ", for quay-hand in "),
        }
    };
    assert_eq!(of_the_hand, of_the_lead.iter().map(as_the_hand_reads_it).collect::<Vec<_>>());
    drop((endpoint, client));
    hosted.stop().await
}

/// Each of two decisions is cited by what one of the two agents works on, and each of two tasks is worked in the scope
/// of one. Nothing else tells the two apart.
#[tokio::test(flavor = "multi_thread")]
async fn a_thread_of_codex_leans_on_its_own_session_and_an_agent_of_claude_code_on_its_own() -> Result<()> {
    let hosted = Hosted::new()?;
    let client = hosted.client(&hosted.alpha).await?;
    let graph = &client.graph;
    let thread = Thread::top("t-quay");
    let quay = works_at(graph, agent(graph, "quay-lead", &thread.subject()).await?, "quay").await?;
    let pier = works_at(graph, agent(graph, "pier-lead", "claude-code:s1/main").await?, "pier").await?;
    let ines = ines(graph).await?;
    for (title, scope) in [("Count the lamps of the quay", quay), ("Count the lamps of the pier", pier)] {
        let counts = CreateTask { title: title.into(), scope: Some(scope), ..Default::default() };
        ops::create_task(graph, ines, counts).await?;
    }
    found(&hosted, &["lamps"], "Count the lamps of the pier").await?;
    holds_relations(&hosted, 6).await?;

    let endpoint = Endpoint::of(&hosted).await?;
    let stamp = [("FWD_CLAUDE_SESSION", "s1"), ("FWD_CLAUDE_AGENT", "main")];
    for (query, of_the_quay, of_the_pier) in [
        ("lanterns", "Lanterns hang at the quay", "Lanterns hang at the pier"),
        ("lamps", "Count the lamps of the quay", "Count the lamps of the pier"),
    ] {
        let of_codex = endpoint.searches(&thread, json!({"query": query})).await?;
        let Ran { printed, said, .. } = Ran::of(search(&hosted, "text", &[query]).envs(stamp).output()?)?;
        let of_claude_code: Vec<&str> = printed.lines().collect();
        assert!(of_codex.len() == 3 && of_codex[0].contains(", for quay-lead in scope quay"), "{of_codex:#?}");
        assert!(of_claude_code.len() == 3 && printed.contains(", for pier-lead in scope pier"), "{printed}{said}");
        assert!(of_codex[1].contains(of_the_quay) && of_codex[2].contains(of_the_pier), "{of_codex:#?}");
        assert!(of_claude_code[1].contains(of_the_pier) && of_claude_code[2].contains(of_the_quay), "{printed}");
    }
    drop((endpoint, client));
    hosted.stop().await
}

/// How `fwd search lanterns` ends, typed in the shell of `thread`, with `more` in its environment.
fn typed_in_the_shell_of(hosted: &Hosted, thread: &Thread, more: &[(&str, &str)]) -> Result<Ran> {
    let shell = [("CODEX_SESSION_ID", thread.session.as_str()), ("CODEX_THREAD_ID", thread.thread.as_str())];
    Ran::of(search(hosted, "text", &["lanterns"]).envs(shell).envs(more.iter().copied()).output()?)
}

/// Ines has a task in progress, which every command that nothing names would call its own. A search in the shell of a
/// thread never does, whether a principal is bound to the thread or not.
#[tokio::test(flavor = "multi_thread")]
async fn a_thread_gets_the_same_answer_in_its_shell_as_by_the_tool_and_never_the_persons() -> Result<()> {
    let hosted = Hosted::new()?;
    let client = hosted.client(&hosted.alpha).await?;
    let graph = &client.graph;
    let ines = ines(graph).await?;
    ops::start(graph, ines, task(graph, "Count the lanterns").await?, None).await?;
    found(&hosted, &["lanterns"], "held by you").await?;
    let (lead, hand) = (Thread::top("t-quay"), Thread::spawned("t-hand", &Thread::top("t-quay")));
    let in_the_shell_of = |thread: &Thread, more: &[(&str, &str)]| -> Result<Vec<String>> {
        let Ran { code, printed, said } = typed_in_the_shell_of(&hosted, thread, more)?;
        assert_eq!(code, Some(0), "{said}");
        Ok(printed.lines().map(str::to_owned).collect())
    };

    let endpoint = Endpoint::of(&hosted).await?;
    let nobody_is_bound = ", for a searcher that is not known, in no scope";
    let the_lead_is = ", for quay-lead in no scope, with 1 task active in your session";
    let the_hand_is_not = ", for an agent of your session that is not known by name, in no scope, with 1 task active";
    for (binds, of_the_lead, of_the_hand) in
        [(false, nobody_is_bound, nobody_is_bound), (true, the_lead_is, the_hand_is_not)]
    {
        if binds {
            let agent = agent(graph, "quay-lead", &lead.subject()).await?;
            let trims = CreateTask { title: "Trim the wicks".into(), ..Default::default() };
            ops::start(graph, agent, ops::create_task(graph, agent, trims).await?, None).await?;
            hosted.is_current().await?;
        }
        for (thread, first) in [(&lead, of_the_lead), (&hand, of_the_hand)] {
            let printed = in_the_shell_of(thread, &[])?;
            assert!(printed[0].contains(first), "{printed:#?}");
            assert!(printed[1].contains("Count the lanterns") && !printed[1].contains("held"), "{printed:#?}");
            assert_eq!(printed, endpoint.searches(thread, json!({"query": "lanterns"})).await?);
        }
    }

    let by_name = in_the_shell_of(&lead, &[("FWD_AS", "ines")])?;
    assert!(by_name[0].contains(", for ines in ") && by_name[1].contains("held by you"), "{by_name:#?}");
    let in_claude_code = in_the_shell_of(&lead, &[("CLAUDE_CODE_SESSION_ID", "s1")])?;
    let of_its_session = ", for an agent of your session that is not known by name, in no scope, with nothing active";
    assert!(in_claude_code[0].contains(of_its_session), "{in_claude_code:#?}");

    ops::retire_principal(graph, "quay-lead").await?;
    let has_retired = in_the_shell_of(&lead, &[])?;
    assert!(has_retired[0].contains(", for quay-lead in no scope, with nothing active in your"), "{has_retired:#?}");
    assert_eq!(has_retired, endpoint.searches(&lead, json!({"query": "lanterns"})).await?);
    drop((endpoint, client));
    hosted.stop().await
}

/// Two principals at work would make the thread two agents, so it is refused whatever it reads. One that is bound
/// under another session than the thread carries now is none of its own there: the tool refuses it too, and its shell
/// searches as the thread with nobody bound.
#[tokio::test(flavor = "multi_thread")]
async fn a_thread_bound_twice_is_refused_a_search_and_one_bound_under_another_session_is_refused_by_the_tool(
) -> Result<()> {
    let hosted = Hosted::new()?;
    let client = hosted.client(&hosted.alpha).await?;
    let graph = &client.graph;
    let ines = ines(graph).await?;
    ops::start(graph, ines, task(graph, "Count the lanterns").await?, None).await?;
    found(&hosted, &["lanterns"], "held by you").await?;
    let twice = Thread::top("t-quay");
    for name in ["quay-one", "quay-two"] {
        agent(graph, name, &twice.subject()).await?;
    }
    let moved = Thread::spawned("t-hand", &Thread::top("t-pier"));
    agent(graph, "pier-hand", "codex:t-mole/t-hand").await?;

    let endpoint = Endpoint::of(&hosted).await?;
    let two_are_bound = "2 principals of this project that are not retired are bound to the agent codex:t-quay/t-quay";
    for (thread, why) in [(&twice, two_are_bound), (&moved, "under another session")] {
        let refused = endpoint.searches(thread, json!({"query": "lanterns"})).await.expect_err("it is refused");
        assert!(refused.to_string().contains(why), "{refused}");
    }
    let Ran { code, printed, said } = typed_in_the_shell_of(&hosted, &twice, &[])?;
    assert_eq!((code, printed.as_str()), (Some(1), ""), "{said}");
    assert!(said.contains(two_are_bound), "{said}");
    let Ran { code, printed, said } = typed_in_the_shell_of(&hosted, &moved, &[])?;
    assert_eq!(code, Some(0), "{said}");
    assert!(printed.contains(", for a searcher that is not known, in no scope"), "{printed}");
    drop((endpoint, client));
    hosted.stop().await
}

/// The sessions that the store holds an active hour of.
async fn at_work(graph: &ProjectGraph) -> Result<BTreeSet<String>> {
    Ok(graph.all::<ActiveHourView>().await?.iter().map(ActiveHourView::session).collect::<Result<_, _>>()?)
}

/// A search is an agent's command as any read is: where it carries the agent its session was at work, also while no
/// principal is bound to it, and where it carries none nobody's was.
#[tokio::test(flavor = "multi_thread")]
async fn a_search_opens_the_hour_of_the_session_whose_agent_it_carries_and_of_no_other() -> Result<()> {
    let hosted = Hosted::new()?;
    let client = hosted.client(&hosted.alpha).await?;
    let graph = &client.graph;
    task(graph, "Count the lanterns").await?;
    found(&hosted, &["lanterns"], "Count the lanterns").await?;
    assert_eq!(at_work(graph).await?, BTreeSet::new(), "the person's own carries no agent");
    let in_the_shell_of = |thread: &Thread| -> Result<()> {
        let Ran { code, said, .. } = typed_in_the_shell_of(&hosted, thread, &[])?;
        assert_eq!(code, Some(0), "{said}");
        Ok(())
    };
    // A thread's shell carries the thread, whoever is bound to it.
    in_the_shell_of(&Thread::top("t-mole"))?;
    let stamp = [("FWD_CLAUDE_SESSION", "s1"), ("FWD_CLAUDE_AGENT", "main")];
    let Ran { code, said, .. } = Ran::of(search(&hosted, "text", &["lanterns"]).envs(stamp).output()?)?;
    assert_eq!(code, Some(0), "{said}");
    let endpoint = Endpoint::of(&hosted).await?;
    endpoint.searches(&Thread::top("t-new"), json!({"query": "lanterns"})).await?;
    let unbound = ["claude-code:s1", "codex:t-mole", "codex:t-new"].map(str::to_owned);
    assert_eq!(at_work(graph).await?, BTreeSet::from(unbound), "of whom no principal is known");

    let thread = Thread::top("t-quay");
    agent(graph, "quay-lead", &thread.subject()).await?;
    assert_eq!(Ran::of(search(&hosted, "text", &["lanterns", "--as", "quay-lead"]).output()?)?.code, Some(0));
    assert!(!at_work(graph).await?.contains("codex:t-quay"), "`--as` alone carries no agent");
    in_the_shell_of(&thread)?;
    assert!(at_work(graph).await?.contains("codex:t-quay"));
    drop((endpoint, client));
    hosted.stop().await
}

/// A thread whose first call reads its own inbox is made a principal. A search is no such call.
#[tokio::test(flavor = "multi_thread")]
async fn a_threads_first_search_is_answered_and_makes_no_principal_and_the_tool_only_reads() -> Result<()> {
    let hosted = Hosted::new()?;
    let client = hosted.client(&hosted.alpha).await?;
    let graph = &client.graph;
    task(graph, "Count the lanterns").await?;
    found(&hosted, &["lanterns"], "Count the lanterns").await?;
    let known = ops::principals(graph).await?.len();

    let endpoint = Endpoint::of(&hosted).await?;
    let lines = endpoint.searches(&Thread::top("t-new"), json!({"query": "lanterns"})).await?;
    assert!(lines[0].starts_with("1 of 1 in alpha, for a searcher that is not known, in no scope"), "{lines:#?}");
    assert!(lines[1].contains("Count the lanterns"), "{lines:#?}");
    assert_eq!(ops::principals(graph).await?.len(), known);

    let tools = endpoint.0.list_all_tools().await?;
    let tool = tools.iter().find(|tool| tool.name == "search").context("no tool is named search")?;
    assert_eq!(tool.annotations.as_ref().and_then(|says| says.read_only_hint), Some(true));
    drop((endpoint, client));
    hosted.stop().await
}
