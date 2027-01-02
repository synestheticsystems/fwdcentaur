//! The view of a session of any harness: read, counted and followed the same whatever issuer stands
//! in front of its agents' subjects and however its own thread is spelled, one no code names among
//! them, and named by its full id or by its key alone; and what a key alone names where no issuer
//! or several hold it. Each test makes a store of its own, whose agents are bound to invented
//! sessions.

use super::*;
use fwd_core::memories::{self, Actor, NewMemory};
use fwd_core::project_graph::ProjectRecord;
use fwd_core::session_view::Waiting;
use fwd_core::subject::MAIN;
use fwd_core::working_set::Holder;

/// The issuers the scenario runs under: those the recognizers give, and two no source file holds.
const ISSUERS: [&str; 4] = ["claude-code", "codex", "zed9", "yak3"];

/// The key of the session viewed.
const KEY: &str = "s7";

/// alpha and beta over one store, with alpha's person, and the issuer of the session viewed,
/// `<issuer>:s7`, whose agents a test binds.
struct TwoProjects {
    node: Context,
    alpha: ProjectGraph,
    beta: ProjectGraph,
    tester: EntityId,
    issuer: &'static str,
}

/// One way the scenario runs: the issuer of the session, the id of its own thread, and whether the
/// session is named by its full id, or else by its key alone.
#[derive(Debug, Clone, Copy)]
struct Way {
    issuer: &'static str,
    own: &'static str,
    in_full: bool,
}

/// Runs `scenario` every way, under each issuer, by each spelling of the own thread and by each name,
/// each in a thread of its own over a store of its own, since a store alone takes seconds to open;
/// fails the test where one gives another answer than the rest.
fn the_same_each_way<T, F>(scenario: impl Fn(Way) -> F + Copy + Send + 'static) -> Result<()>
where
    T: PartialEq + std::fmt::Debug + Send + 'static,
    F: std::future::Future<Output = Result<T>>,
{
    let mut running = Vec::new();
    for issuer in ISSUERS {
        for (own, in_full) in [(MAIN, true), (MAIN, false), (KEY, true), (KEY, false)] {
            let way = Way { issuer, own, in_full };
            let run = move || {
                let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
                runtime.block_on(scenario(way))
            };
            running.push((way, std::thread::spawn(run)));
        }
    }
    let mut first: Option<T> = None;
    for (way, run) in running {
        let answer = run.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic))?;
        match &first {
            None => first = Some(answer),
            Some(first) => assert_eq!(&answer, first, "{way:?}"),
        }
    }
    Ok(())
}

impl TwoProjects {
    async fn new(issuer: &'static str) -> Result<TwoProjects> {
        let node = durable::open(SqliteStorageEngine::open_in_memory().await?).await?;
        let node = node.context_async(DEFAULT_CONTEXT).await?;
        let alpha = ProjectGraph::ensure(node.clone(), uuid::Uuid::new_v4(), "alpha").await?;
        let beta = ProjectGraph::ensure(node.clone(), uuid::Uuid::new_v4(), "beta").await?;
        let tester = ops::ensure_principal(&alpha, "tester", "tester", PrincipalKind::Human, None).await?;
        Ok(TwoProjects { node, alpha, beta, tester, issuer })
    }

    /// The name the session is viewed by: its full id, or its key alone.
    fn name(&self, in_full: bool) -> String {
        if in_full {
            format!("{}:{KEY}", self.issuer)
        } else {
            KEY.to_string()
        }
    }

    /// Binds a new principal of `graph`'s project, `handle`, to the agent `agent` of the session.
    async fn agent(&self, graph: &ProjectGraph, handle: &str, agent: &str) -> Result<EntityId> {
        bind(graph, handle, &format!("{}:{KEY}/{agent}", self.issuer)).await
    }

    /// Who stands beside the session and is no agent of it: the own thread of a session of the same
    /// issuer whose key starts with this one's; that of another issuer's session under the same key,
    /// left out where the session is named by its key alone, which is then both sessions'; and a
    /// person.
    async fn bystanders(&self, in_full: bool) -> Result<Vec<EntityId>> {
        let mut bystanders = vec![bind(&self.alpha, "lead-near", &format!("{}:{KEY}0/{MAIN}", self.issuer)).await?];
        if in_full {
            bystanders.push(bind(&self.alpha, "lead-same-key", &format!("kite7:{KEY}/{MAIN}")).await?);
        }
        let ines = ops::ensure_principal(&self.alpha, "ines", "Ines", PrincipalKind::Human, None).await?;
        bystanders.push(ines);
        Ok(bystanders)
    }

    /// A task of alpha titled `title`, open, that the person files and assigns to `to`.
    async fn assigned(&self, title: &str, to: EntityId) -> Result<EntityId> {
        let spec = CreateTask { title: title.into(), ..Default::default() };
        let task = ops::create_task(&self.alpha, self.tester, spec).await?;
        ops::assign(&self.alpha, self.tester, task, Some(to)).await?;
        Ok(task)
    }
}

/// Binds a new implementer of `graph`'s project, `handle`, to `subject`.
async fn bind(graph: &ProjectGraph, handle: &str, subject: &str) -> Result<EntityId> {
    ops::add_principal(graph, handle, Some(AgentRole::Implementer), None, None, None, Some(subject)).await
}

/// The view of the session `name`, for the person.
async fn read(graph: &ProjectGraph, name: &str) -> Result<Held> {
    session_view::read(graph, name, Reader::Identity("tester")).await
}

/// The names of the active principals `held` is read from, each with whether it is the own thread's.
fn agents(held: &Held) -> Vec<(&str, bool)> {
    held.records.holdings.iter().map(|holding| (holding.handle.as_str(), holding.is_own_thread())).collect()
}

/// The titles of the rows of the section `kind` of `json`.
fn titles<'a>(json: &'a Value, kind: &str) -> Vec<&'a str> {
    rows(json, kind).iter().filter_map(|row| row["title"].as_str()).collect()
}

/// `text` with each id of `labels` written as its label.
fn labelled(mut text: String, labels: &[(String, &str)]) -> String {
    for (id, label) in labels {
        text = text.replace(id, label);
    }
    text
}

/// `document` without its times.
fn undated(document: &mut Value) {
    match document {
        Value::Object(fields) => {
            for (key, value) in fields {
                match key.as_str() {
                    "at" | "last_use" => *value = Value::Null,
                    _ => undated(value),
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(undated),
        _ => {}
    }
}

/// The first read. The own thread of a session acts in two projects and a subagent in one; the own
/// thread holds an intention, asked the person a question and has a task yet to start, and the
/// subagent holds a task it works on and wrote a memory down. Under every issuer, by either spelling
/// of the own thread, and named by the session's full id or by its key alone, the view is read from
/// the own thread's principals first, by project, then the subagent's, has each thing in its
/// section, and has nothing of a session whose key starts the same, of another issuer's under the
/// same key, or of a person; its counts are those of the session; and it is the same view but for
/// the ids and the session's name.
#[test]
fn a_session_of_a_harness_no_code_names_is_read_and_counted_as_any_other() -> Result<()> {
    the_same_each_way(|way| async move {
        let Way { issuer, own, in_full } = way;
        let t = TwoProjects::new(issuer).await?;
        for bystander in t.bystanders(in_full).await? {
            t.assigned("No task of the session", bystander).await?;
        }
        // The subagent first and beta before alpha, so that the order things were made in is not the
        // view's.
        let subagent = t.agent(&t.alpha, "impl-sam", "a1").await?;
        let their_lead = t.agent(&t.beta, "lead-sam", own).await?;
        let lead = t.agent(&t.alpha, "lead-sam", own).await?;
        let intention = intentions::create(&t.alpha, lead, "Readers keep their place", String::new(), None).await?;
        intentions::assign(&t.alpha, lead, &intention, lead).await?;
        let question =
            ops::post_message(&t.alpha, lead, "Is it capped?", MessagePriority::Now, asking(t.tester)).await?;
        let backlog = t.assigned("Name the page", lead).await?;
        let task = t.assigned("Draw the panel", subagent).await?;
        ops::start(&t.alpha, subagent, task, None).await?;
        let its_subject = format!("{issuer}:{KEY}/a1");
        let writer = Actor::read(&t.alpha, subagent, Holder::Agent(&its_subject)).await?;
        let new = NewMemory { title: "A panel keeps its width", why: "it was redrawn twice", description: "" };
        let memory = memories::create(&t.alpha, &writer, new).await?.memory;

        let name = t.name(in_full);
        let held = read(&t.beta, &name).await?;
        assert_eq!(agents(&held), [("lead-sam", true), ("lead-sam", true), ("impl-sam", false)], "{way:?}");
        let mut json = serde_json::to_value(held.document(PAGE))?;
        let project = |graph: &ProjectGraph| {
            let of = |project: &&ProjectRecord| project.record == graph.record();
            held.projects.iter().find(of).expect("a project of the node").uuid.to_string()
        };
        assert_eq!(json["companion"], format!("{PAGE}?p={}#/sessions/{name}", project(&t.alpha)));
        for (kind, title) in [
            ("active_intentions", "Readers keep their place"),
            ("waits_on_you", "Is it capped?"),
            ("active_tasks", "Draw the panel"),
            ("backlog", "Name the page"),
            ("memories", "A panel keeps its width"),
        ] {
            assert_eq!(titles(&json, kind), [title], "{way:?}: {json}");
        }
        assert_eq!(rows(&json, "memories")[0]["agent"]["whose"], "attached to impl-sam", "{way:?}: {json}");
        let counts = session_view::waiting(&t.beta, &name, Reader::Identity("tester")).await?;
        assert_eq!(counts, Waiting { questions: 1, tasks: 1, whole: true }, "{way:?}");

        undated(&mut json);
        let labels = [
            (lead.to_base64(), "the lead"),
            (their_lead.to_base64(), "the lead in beta"),
            (subagent.to_base64(), "the subagent"),
            (t.tester.to_base64(), "the person"),
            (intention.0.id().to_base64(), "the intention"),
            (question.to_base64(), "the question"),
            (backlog.to_base64(), "the backlog's task"),
            (task.to_base64(), "the task"),
            (memory.0.id().to_base64(), "the memory"),
            (project(&t.alpha), "alpha's id"),
            (project(&t.beta), "beta's id"),
            (format!("#/sessions/{name}"), "the session"),
        ];
        Ok(labelled(json.to_string(), &labels))
    })
}

/// The live updates. A view opened while the session has no agent is woken as the first is bound,
/// and read again is that agent's; a second agent wakes it, one that retires, and one that comes
/// back. A change to a bystander wakes nothing: the call after it is that of a project made since,
/// which another live read hears. What the view listens to is the same under every issuer, by either
/// spelling of the own thread and by either name, but for what names the session.
#[test]
fn a_session_of_a_harness_no_code_names_is_followed_as_any_other() -> Result<()> {
    the_same_each_way(|way| async move {
        let Way { issuer, own, in_full } = way;
        let t = TwoProjects::new(issuer).await?;
        let bystanders = t.bystanders(in_full).await?;
        let name = t.name(in_full);
        let empty = read(&t.alpha, &name).await?;
        assert_eq!(agents(&empty), [], "{way:?}");
        let bound_in_alpha = principals_read(&empty.live_reads(), "alpha");

        let mut following = follow(&t.alpha, &empty).await?;
        let lead = t.agent(&t.alpha, "lead-sam", own).await?;
        assert_eq!(following.next().await.as_ref(), Some(&bound_in_alpha), "{way:?}");
        let with_lead = read(&t.alpha, &name).await?;
        assert_eq!(agents(&with_lead), [("lead-sam", true)], "{way:?}");

        let mut following = follow(&t.alpha, &with_lead).await?;
        let subagent = t.agent(&t.alpha, "impl-sam", "a1").await?;
        assert_eq!(following.next().await.as_ref(), Some(&bound_in_alpha), "{way:?}");
        let both = [("lead-sam", true), ("impl-sam", false)];
        let with_both = read(&t.alpha, &name).await?;
        assert_eq!(agents(&with_both), both, "{way:?}");

        let mut following = follow(&t.alpha, &with_both).await?;
        ops::retire_principal(&t.alpha, "impl-sam").await?;
        assert_eq!(following.next().await.as_ref(), Some(&bound_in_alpha), "{way:?}");
        let retired = read(&t.alpha, &name).await?;
        assert_eq!(agents(&retired), [("lead-sam", true)], "{way:?}");

        let mut following = follow(&t.alpha, &retired).await?;
        ops::add_principal(&t.alpha, "impl-sam", None, None, None, Some(subagent), None).await?;
        assert_eq!(following.next().await.as_ref(), Some(&bound_in_alpha), "{way:?}");
        let back = read(&t.alpha, &name).await?;
        assert_eq!(agents(&back), both, "{way:?}");

        let mut following = follow(&t.alpha, &back).await?;
        for bystander in bystanders {
            rename(&t.alpha, bystander).await?;
        }
        ProjectGraph::ensure(t.node.clone(), uuid::Uuid::new_v4(), "gamma").await?;
        assert_eq!(following.next().await, Some(LiveRead::Projects), "{way:?}: a bystander's change woke the view");

        let labels = [(format!("{lead:?}"), "the lead"), (format!("{subagent:?}"), "the subagent")];
        let said = |read: &LiveRead| match read {
            LiveRead::SessionPrincipals { project, .. } => format!("the session's principals in {}", project.name),
            LiveRead::QuestionsByName { handle, .. } => format!("the questions asked of {handle}"),
            // A set, whose order goes by its ids.
            LiveRead::MemoriesAttachedToAny(to) => {
                assert_eq!(*to, BTreeSet::from([lead, subagent]), "{way:?}");
                "the memories of both".to_string()
            }
            read => labelled(format!("{read:?}"), &labels),
        };
        let listened: BTreeSet<String> = back.live_reads().iter().map(said).collect();
        assert!(listened.contains("the session's principals in beta"), "{way:?}: {listened:?}");
        Ok(listened)
    })
}

/// Changes the display name of `principal`, of `graph`'s project.
async fn rename(graph: &ProjectGraph, principal: EntityId) -> Result<()> {
    let trx = graph.begin();
    trx.edit(&graph.get::<PrincipalView>(principal).await?)?.display_name()?.set(&"another name".to_string())?;
    Ok(trx.commit().await?)
}

/// A session named by its key alone is that of the one issuer that holds the key, among others the
/// node holds: the view is the one its full id gives, less the address, which echoes the name; and
/// the id of a conversation recorded for it, alone or with the issuer, stands in for the key in
/// either.
#[tokio::test]
async fn a_session_has_one_view_by_its_key_by_its_full_id_and_by_a_conversation() -> Result<()> {
    let t = TwoProjects::new("claude-code").await?;
    let conversation = "33333333-3333-4333-8333-333333333333";
    conversations::record(&t.alpha, conversation, KEY).await?;
    let lead = t.agent(&t.alpha, "lead-sam", MAIN).await?;
    t.agent(&t.beta, "impl-sam", "a1").await?;
    t.assigned("Draw the panel", lead).await?;
    bind(&t.alpha, "lead-other", "yak3:s8/main").await?;
    let by_key = read(&t.alpha, KEY).await?;
    assert_eq!(agents(&by_key), [("lead-sam", true), ("impl-sam", false)]);
    let alpha = by_key.records.holdings[0].project.uuid;
    let by_key = by_key.document(PAGE);
    let address = |name: &str| Some(format!("{PAGE}?p={alpha}#/sessions/{name}"));
    assert_eq!((by_key.lines.len(), &by_key.companion), (0, &address("s7")));
    assert_eq!(read(&t.alpha, conversation).await?.document(PAGE), by_key);
    for name in [format!("claude-code:{KEY}"), format!("claude-code:{conversation}")] {
        let mut in_full = read(&t.alpha, &name).await?.document(PAGE);
        assert_eq!(in_full.companion, address("claude-code:s7"), "{name}");
        in_full.companion = by_key.companion.clone();
        assert_eq!(in_full, by_key, "{name}");
    }
    Ok(())
}

/// A key two issuers hold names neither session: a view open on it while one holds it hears the
/// other come to hold it, and read again is read from no principal, says both full ids first, above
/// what keeps its reader from answering, and has nothing of either session, the intention and the
/// memory of one among them, which that one's own view, by its full id, has. Each session is whole
/// by its full id.
#[tokio::test]
async fn a_key_two_issuers_hold_names_neither_session_and_the_view_says_both() -> Result<()> {
    let t = TwoProjects::new("zed9").await?;
    let lead = t.agent(&t.alpha, "lead-sam", MAIN).await?;
    let intention = intentions::create(&t.alpha, lead, "Readers keep their place", String::new(), None).await?;
    intentions::assign(&t.alpha, lead, &intention, lead).await?;
    let writer = Actor::read(&t.alpha, lead, Holder::Agent("zed9:s7/main")).await?;
    let new = NewMemory { title: "A panel keeps its width", why: "it was redrawn twice", description: "" };
    memories::create(&t.alpha, &writer, new).await?;
    bind(&t.beta, "lead-other", "yak3:s8/main").await?;
    let one = read(&t.alpha, KEY).await?;
    assert_eq!(agents(&one), [("lead-sam", true)]);
    let mut following = follow(&t.alpha, &one).await?;
    bind(&t.beta, "impl-other", "yak3:s7/a1").await?;
    assert_eq!(following.next().await, Some(principals_read(&one.live_reads(), "beta")));

    let shown = async |name: &str, reader: Reader<'_>| {
        let document = session_view::read(&t.alpha, name, reader).await?.document(PAGE);
        Ok::<_, anyhow::Error>((serde_json::to_value(&document)?, document.lines))
    };
    let (its_own, _) = shown("zed9:s7", Reader::Identity("tester")).await?;
    assert_eq!(titles(&its_own, "active_intentions"), ["Readers keep their place"]);
    assert_eq!(titles(&its_own, "memories"), ["A panel keeps its width"]);
    let (by_key, lines) = shown(KEY, Reader::Identity("tester")).await?;
    let several = "Several sessions have the key s7: yak3:s7, zed9:s7. This view shows none of them; each has its own under its full id.";
    assert_eq!(lines, [several]);
    let sections = by_key["sections"].as_array().expect("sections");
    let sections: Vec<_> = sections.iter().map(|section| (&section["section"], &section["of"])).collect();
    assert_eq!(sections, [(&json!("active_intentions"), &json!(0))], "nothing of either");
    let (_, lines) = shown(KEY, Reader::Identity("nobody-here")).await?;
    assert!(lines.len() > 1 && lines[0] == several, "{lines:?}");
    assert_eq!(agents(&read(&t.alpha, "zed9:s7").await?), [("lead-sam", true)]);
    assert_eq!(agents(&read(&t.alpha, "yak3:s7").await?), [("impl-other", false)]);
    Ok(())
}

/// A view opened by a key alone that nothing is bound under, on a node that holds one issuer's
/// subjects, stays quiet while a person and another session of that issuer change, and hears the
/// first principal bound under the key, though its issuer is one the node never held. Read again,
/// it is that principal's, and listens to that issuer's other sessions no more than to the first's.
#[tokio::test]
async fn an_empty_view_named_by_a_key_alone_hears_the_first_principal_of_an_issuer_the_node_never_held() -> Result<()> {
    let t = TwoProjects::new("zed9").await?;
    let other = bind(&t.alpha, "lead-other", "yak3:s8/main").await?;
    let empty = read(&t.alpha, KEY).await?;
    assert_eq!(agents(&empty), []);
    let mut following = follow(&t.alpha, &empty).await?;
    rename(&t.alpha, t.tester).await?;
    rename(&t.alpha, other).await?;
    ProjectGraph::ensure(t.node.clone(), uuid::Uuid::new_v4(), "gamma").await?;
    assert_eq!(following.next().await, Some(LiveRead::Projects), "another's change woke the view");

    let before = principals_read(&empty.live_reads(), "alpha");
    t.agent(&t.alpha, "lead-sam", MAIN).await?;
    assert_eq!(following.next().await.as_ref(), Some(&before));
    let bound = read(&t.alpha, KEY).await?;
    assert_eq!(agents(&bound), [("lead-sam", true)]);
    assert_ne!(principals_read(&bound.live_reads(), "alpha"), before, "it knows the issuer now");

    let mut following = follow(&t.alpha, &bound).await?;
    bind(&t.alpha, "lead-near", "zed9:s9/main").await?;
    ProjectGraph::ensure(t.node.clone(), uuid::Uuid::new_v4(), "delta").await?;
    assert_eq!(following.next().await, Some(LiveRead::Projects), "another session of the issuer woke the view");
    Ok(())
}
