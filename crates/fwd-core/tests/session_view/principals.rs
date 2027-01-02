//! Whose records the view holds and whom it is for: those of every principal of the session in one
//! order whichever project the view is read through, what the view says of a session whose agents
//! have all retired, how it hears one of them name itself again and shows it, and the person
//! resolved once and strictly in each project, by a name, by an id they have or had, and by the
//! start of either.

use super::*;
use fwd_core::subject::Issuer;
use fwd_core::working_set::{self, Extent, Known};

/// A session whose own thread has a principal in alpha and one in beta, and whose subagent has one
/// in alpha, each with a question to the person and a task yet to start, has one of each section,
/// the same whichever project the view is read through: what waits on the person in the order they
/// triage it, the reverse of the order it was asked in, and the backlog with the own thread's
/// first, by project name, then the subagent's. Each row says whose it is and which project it is
/// in.
#[tokio::test]
async fn each_section_stands_once_whichever_project_the_view_is_read_through() -> Result<()> {
    let t = two().await?;
    for (graph, person, agent, priority, n) in [
        (&t.alpha, t.tester, t.lead, MessagePriority::Later, 3),
        (&t.beta, t.their_tester, t.their_lead, MessagePriority::Next, 2),
        (&t.alpha, t.tester, t.subagent, MessagePriority::Now, 1),
    ] {
        ops::post_message(graph, agent, &format!("Question {n}?"), priority, asking(person)).await?;
        let task = CreateTask { title: format!("Task {n}"), ..Default::default() };
        let task = ops::create_task(graph, person, task).await?;
        ops::assign(graph, person, task, Some(agent)).await?;
    }
    for graph in [&t.beta, &t.alpha] {
        let json = view(graph, Reader::Identity("tester")).await?;
        let kinds: Vec<&Value> =
            json["sections"].as_array().into_iter().flatten().map(|section| &section["section"]).collect();
        assert_eq!(kinds, ["active_intentions", "waits_on_you", "backlog"], "{json}");
        let listed = |kind: &str| -> Vec<Value> {
            rows(&json, kind).iter().map(|r| json!([r["title"], r["agent"]["whose"], r["tags"][1]["text"]])).collect()
        };
        assert_eq!(
            listed("waits_on_you"),
            [
                json!(["Question 1?", "asked by impl-sam", "in alpha"]),
                json!(["Question 2?", "asked by lead-sam", "in beta"]),
                json!(["Question 3?", "asked by lead-sam", "in alpha"]),
            ]
        );
        assert_eq!(
            listed("backlog"),
            [
                json!(["Task 3", "assigned to lead-sam", "in alpha"]),
                json!(["Task 2", "assigned to lead-sam", "in beta"]),
                json!(["Task 1", "assigned to impl-sam", "in alpha"]),
            ]
        );
    }
    Ok(())
}

/// The address of a session's view names the project where its principals hold the most, whichever
/// project the view is read through: with an open task in beta alone, beta, though its own thread has a
/// principal in alpha too; with as many in alpha, alpha, the first by name; and with one more in beta,
/// beta again.
#[tokio::test]
async fn the_address_of_the_view_names_the_project_where_the_session_holds_the_most() -> Result<()> {
    let t = two().await?;
    let projects = t.alpha.projects().await?;
    for (graph, person, holder, name) in [
        (&t.beta, t.their_tester, t.their_lead, "beta"),
        (&t.alpha, t.tester, t.lead, "alpha"),
        (&t.beta, t.their_tester, t.their_lead, "beta"),
    ] {
        let spec = CreateTask { title: "Draw the panel".into(), ..Default::default() };
        let task = ops::create_task(graph, person, spec).await?;
        ops::assign(graph, person, task, Some(holder)).await?;
        let uuid = projects.iter().find(|p| p.name == name).expect("a project of the store").uuid;
        for graph in [&t.alpha, &t.beta] {
            let json = view(graph, Reader::Identity("tester")).await?;
            assert_eq!(json["companion"], format!("{PAGE}?p={uuid}#/sessions/s1"));
        }
    }
    Ok(())
}

/// Where a session holds no question and no task, the address of its view names the project its intentions
/// are placed in, whichever project the view is read through: beta's intention, though the own thread's
/// principal of alpha alone holds it.
#[tokio::test]
async fn the_address_of_the_view_names_the_project_the_intentions_are_placed_in() -> Result<()> {
    let t = two().await?;
    let theirs = intentions::create(&t.beta, t.their_tester, "Builds stay under a minute", String::new(), None).await?;
    intentions::assign(&t.alpha, t.lead, &theirs, t.lead).await?;
    let projects = t.alpha.projects().await?;
    let beta = projects.iter().find(|p| p.name == "beta").expect("a project of the store").uuid;
    for graph in [&t.alpha, &t.beta] {
        let json = view(graph, Reader::Identity("tester")).await?;
        assert_eq!(json["companion"], format!("{PAGE}?p={beta}#/sessions/s1"));
    }
    Ok(())
}

/// Where the principals of a session hold nothing, the address of its view names the project of its own
/// thread's, the first by name where it has one in each of two; and once that one has retired, the
/// other's, though a subagent is still bound in the first. With the own thread's all retired it names
/// the subagent's, and with no active principal, none.
#[tokio::test]
async fn the_address_of_the_view_of_a_session_that_holds_nothing_goes_by_its_principals() -> Result<()> {
    let t = two().await?;
    let projects = t.alpha.projects().await?;
    let uuid_of = |name: &str| projects.iter().find(|p| p.name == name).expect("a project of the store").uuid;
    for (retiring, query) in [
        (vec![], format!("?p={}", uuid_of("alpha"))),
        (vec![(&t.alpha, "lead-sam")], format!("?p={}", uuid_of("beta"))),
        (vec![(&t.beta, "lead-sam")], format!("?p={}", uuid_of("alpha"))),
        (vec![(&t.alpha, "impl-sam")], String::new()),
    ] {
        for (graph, name) in retiring {
            ops::retire_principal(graph, name).await?;
        }
        for graph in [&t.alpha, &t.beta] {
            let json = view(graph, Reader::Identity("tester")).await?;
            assert_eq!(json["companion"], format!("{PAGE}{query}#/sessions/s1"));
        }
    }
    Ok(())
}

/// A session whose agents have all retired is not a session nobody ever named themselves in. An
/// implementer puts its task on hold for a merge and retires, and then the session's own agent
/// retires, in each project: the view says that every principal bound to the session has retired,
/// nothing of how an agent names itself, and keeps the task left on hold. The view of
/// a session no principal was ever bound to is the one that says how one comes to be bound.
#[tokio::test]
async fn a_session_whose_agents_have_all_retired_is_not_told_how_an_agent_names_itself() -> Result<()> {
    let t = two().await?;
    let spec = CreateTask { title: "Draw the panel".into(), ..Default::default() };
    let parked = ops::create_task(&t.alpha, t.tester, spec).await?;
    ops::start(&t.alpha, t.subagent, parked, None).await?;
    ops::hold(&t.alpha, t.subagent, parked, "waits for the merge of pull request 12").await?;
    for (graph, name) in [(&t.alpha, "impl-sam"), (&t.alpha, "lead-sam"), (&t.beta, "lead-sam")] {
        ops::retire_principal(graph, name).await?;
    }
    let json = view(&t.alpha, Reader::Identity("tester")).await?;
    assert_eq!(json["lines"], json!(["Every fwd principal bound to this session has retired."]));
    let left: Vec<_> = rows(&json, "on_hold").iter().map(|row| (&row["title"], &row["agent"]["name"])).collect();
    assert_eq!(left, [(&json!("Draw the panel"), &json!("impl-sam"))], "what it left on hold stays in view: {json}");

    let never_bound = session_view::read(&t.alpha, "s2", Reader::Identity("tester")).await?.document(PAGE);
    let told = "Its agent names itself with `fwd principal add <name> --role <role>`, or a principal that exists already is bound to it (`fwd principal bind`).";
    assert!(matches!(&never_bound.lines[..], [line] if line.ends_with(told)), "{:?}", never_bound.lines);
    Ok(())
}

/// A session whose agents had all retired has an agent again once one of them names itself again,
/// and a view of it that stands hears so. Its implementer retires, then its own agent, in each
/// project: the view says that every principal bound to the session has retired and is read from
/// none, and it listens still to the principals bound to the session. The session's own agent
/// then names itself again in alpha, as `fwd principal add` run as that principal does. That wakes
/// the view that listened already, through its read of alpha's principals of the session; read
/// again, the view is read from that principal and says nothing of the session, whose other
/// principals are retired still.
#[tokio::test]
async fn the_view_of_a_session_whose_agents_had_all_retired_hears_one_name_itself_again_and_shows_it() -> Result<()> {
    let t = two().await?;
    for (graph, name) in [(&t.alpha, "impl-sam"), (&t.alpha, "lead-sam"), (&t.beta, "lead-sam")] {
        ops::retire_principal(graph, name).await?;
    }
    // What a view says of the whole session, and the principals it is read from.
    let shown = |held: &Held| {
        (held.document(PAGE).lines, held.records.holdings.iter().map(|holding| holding.principal).collect::<Vec<_>>())
    };
    let all_retired = session_view::read(&t.alpha, "s1", Reader::Identity("tester")).await?;
    let line = "Every fwd principal bound to this session has retired.".to_string();
    assert_eq!(shown(&all_retired), (vec![line], Vec::new()));
    let bound_in_alpha = principals_read(&all_retired.live_reads(), "alpha");
    // The one watcher of the test, which nothing below opens again.
    let mut following = follow(&t.alpha, &all_retired).await?;

    ops::add_principal(&t.alpha, "lead-sam", None, None, None, Some(t.lead), Some("claude-code:s1/main")).await?;
    assert_eq!(following.next().await, Some(bound_in_alpha), "its naming itself again reached the view that listened");
    let named_again = session_view::read(&t.alpha, "s1", Reader::Identity("tester")).await?;
    assert_eq!(shown(&named_again), (Vec::new(), vec![t.lead]), "it, and nothing said of the session");
    Ok(())
}

/// A lead that worked by `--as`, bound to no agent, has an intention, a question to the person and
/// a task, and the view of the thread that does its work shows none of them. The person binds the
/// lead to the thread, the root of its session tree, whose id is its session's too, as its harness
/// gives it: the view that stands hears it, and read again, by the thread's id alone or by the
/// session's full id, is the lead's as the session's own thread, with all it holds. Nothing is bound
/// again: the lead keeps its id, and its subject the text the person gave, read through this graph
/// or one opened anew over the same store.
#[tokio::test]
async fn a_lead_bound_to_a_root_thread_shows_on_its_sessions_view_without_rebinding() -> Result<()> {
    const ROOT: &str = "77777777-7777-4777-8777-777777777777";
    let subject = &format!("codex:{ROOT}/{ROOT}");
    let folder = tempfile::tempdir()?;
    let store = folder.path().join("store.sqlite");
    let t = two_over(SqliteStorageEngine::open(&store).await?).await?;
    let lead = ops::add_principal(&t.beta, "lead-streams", Some(AgentRole::Lead), None, None, None, None).await?;
    let intention = intentions::create(&t.beta, lead, "Streams resume", String::new(), None).await?;
    intentions::assign(&t.beta, lead, &intention, lead).await?;
    let question =
        ops::post_message(&t.beta, lead, "Is the resume capped?", MessagePriority::Now, asking(t.their_tester)).await?;
    let spec = CreateTask { title: "Resume a stream".into(), ..Default::default() };
    let task = ops::create_task(&t.beta, lead, spec).await?;
    ops::start(&t.beta, lead, task, None).await?;

    let unbound = session_view::read(&t.alpha, ROOT, Reader::Identity("tester")).await?;
    let document = unbound.document(PAGE);
    assert!(matches!(&document.lines[..], [line] if line.starts_with("No fwd principal is bound")), "{document:?}");
    assert_eq!(document.sections.iter().map(|section| section.of).collect::<Vec<_>>(), [0], "{document:?}");
    let mut following = follow(&t.alpha, &unbound).await?;
    ops::admin_bind(&t.beta, "lead-streams", subject).await?;
    assert_eq!(following.next().await, Some(principals_read(&unbound.live_reads(), "beta")));

    let again = durable::open(SqliteStorageEngine::open(&store).await?).await?.context_async(DEFAULT_CONTEXT).await?;
    let beta = unbound.projects.iter().find(|project| project.name == "beta").expect("beta");
    let anew = ProjectGraph::ensure(again, beta.uuid, "beta").await?;
    for (graph, name) in [(&t.alpha, ROOT.to_string()), (&t.alpha, format!("codex:{ROOT}")), (&anew, ROOT.to_string())]
    {
        let held = session_view::read(graph, &name, Reader::Identity("tester")).await?;
        let bound: Vec<_> = held.records.holdings.iter().map(|h| (h.principal, h.is_own_thread())).collect();
        assert_eq!(bound, [(lead, true)], "{name}");
        let json = serde_json::to_value(held.document(PAGE))?;
        for (kind, id) in [("active_intentions", intention.0.id()), ("waits_on_you", question), ("active_tasks", task)]
        {
            let ids: Vec<_> = rows(&json, kind).iter().map(|row| &row["id"]).collect();
            assert_eq!(ids, [&json!(id.to_base64())], "{name}: {json}");
        }
        assert_eq!(json["lines"], json!([]), "{name}");
    }
    assert_eq!(anew.get::<PrincipalView>(lead).await?.subject()?.as_deref(), Some(subject.as_str()));
    Ok(())
}

/// A second person named tester in beta, which the commands would never make, but a store can hold.
async fn second_tester_in_beta(t: &Two) -> Result<EntityId> {
    let trx = t.beta.begin();
    let twin = trx
        .create(&Principal {
            project: t.beta.project(),
            kind: PrincipalKind::Human,
            handle: "tester".into(),
            display_name: "tester".into(),
            auth_subject: None,
            agent_role: None,
            active: true,
            member: Some(true),
            subject: None,
            succeeded_by: None,
            serves: None,
            last_active: None,
        })
        .await?
        .id();
    trx.commit().await?;
    Ok(twin)
}

/// The record that `former` is an id `record` had before `graph`'s project was renumbered.
async fn formerly(graph: &ProjectGraph, former: String, record: EntityId) -> Result<()> {
    let trx = graph.begin();
    trx.create(&FormerId { project: graph.project(), former, record }).await?;
    trx.commit().await?;
    Ok(())
}

/// The person is the one person of their name in each project: what is asked of them there waits
/// on them, and its Answer acts as that principal, by its id. Where two people share the name, what
/// is asked of either is not counted as theirs and the document says so; a name only an agent
/// has, or an id that names an agent, is said on the document and offers nothing to answer; an id,
/// or its start, that names a person reads as their name does.
#[tokio::test]
async fn the_person_is_resolved_once_and_strictly_in_each_project() -> Result<()> {
    let t = two().await?;
    let in_alpha =
        ops::post_message(&t.alpha, t.lead, "Should the primer name the page?", MessagePriority::Now, asking(t.tester))
            .await?;
    let twin = second_tester_in_beta(&t).await?;
    let beta_lead =
        ops::principals(&t.beta).await?.into_iter().find(|p| p.handle().ok().as_deref() == Some("lead-sam"));
    let beta_lead = beta_lead.map(|p| p.id()).expect("lead-sam in beta");
    ops::post_message(&t.beta, beta_lead, "Which of you is it?", MessagePriority::Now, asking(t.their_tester)).await?;

    let json = view(&t.alpha, Reader::Identity("tester")).await?;
    let waiting = rows(&json, "waits_on_you");
    assert_eq!(waiting.len(), 1, "{json}");
    assert_eq!(waiting[0]["id"], in_alpha.to_base64());
    assert_eq!(waiting[0]["actions"][0]["args"][3], t.tester.to_base64());
    let others = rows(&json, "waits_on_others");
    assert_eq!(others.len(), 1, "a question to one of two people named tester is no one's here: {json}");
    assert_eq!(
        json["lines"],
        json!(["More than one person is named tester in beta: what they are asked there is not counted as waiting on you, and none of it can be answered here."])
    );
    assert!(twin != t.their_tester);

    let by_id = view(&t.alpha, Reader::Named(&t.tester.to_base64()[..8])).await?;
    assert_eq!(by_id["sections"], json["sections"], "an id's start names the same person");

    let agent = view(&t.alpha, Reader::Named("impl-sam")).await?;
    assert_eq!(
        agent["lines"],
        json!(["impl-sam names an agent, and the view is a person's, so nothing here waits on you and nothing can be answered."])
    );
    assert!(rows(&agent, "waits_on_you").is_empty());
    let agent_id = view(&t.alpha, Reader::Named(&t.lead.to_base64())).await?;
    assert_eq!(
        agent_id["lines"],
        json!(["`--as` names an agent, and the view is a person's, so nothing here waits on you and nothing can be answered."])
    );
    let nobody = view(&t.alpha, Reader::Identity("nobody")).await?;
    assert_eq!(
        nobody["lines"],
        json!(["no person is named nobody in any project fwd holds, so nothing here waits on you and nothing can be answered."])
    );
    Ok(())
}

/// `--as` finds a person by an id they had before their project was renumbered, whole or by its
/// first eight characters, as it does by their present id, whether the view is read through the
/// project that keeps the former id or through another. Two people are named tester in beta, so only
/// the id says which of them the question asked there waits on.
#[tokio::test]
async fn a_former_id_names_the_person_its_present_id_does() -> Result<()> {
    let t = two().await?;
    second_tester_in_beta(&t).await?;
    let question = "Which of you is it?";
    ops::post_message(&t.beta, t.their_lead, question, MessagePriority::Now, asking(t.their_tester)).await?;
    let former = EntityId::random().to_base64();
    formerly(&t.beta, former.clone(), t.their_tester).await?;

    for (graph, through) in [(&t.beta, "beta"), (&t.alpha, "alpha")] {
        let by_present_id = view(graph, Reader::Named(&t.their_tester.to_base64())).await?;
        assert_eq!(rows(&by_present_id, "waits_on_you").len(), 1, "through {through}: {by_present_id}");
        for typed in [&former[..], &former[..8]] {
            let by_former_id = view(graph, Reader::Named(typed)).await?;
            assert_eq!(by_former_id["lines"], by_present_id["lines"], "{typed} through {through}");
            assert_eq!(by_former_id["sections"], by_present_id["sections"], "{typed} through {through}");
        }
    }
    Ok(())
}

/// The start of a person's present id names them where no project keeps a former id, also on a store
/// that holds more records than SQLite takes values in one statement (`common`), where a read of the
/// former ids that start so would load every record and fail.
#[tokio::test]
async fn the_start_of_a_present_id_names_its_person_on_a_store_too_large_to_read_whole() -> Result<()> {
    let (store, cap) = common::store_to_cap().await?;
    let t = two_over(store).await?;
    let question = "Should the primer name the page?";
    let asked = ops::post_message(&t.alpha, t.lead, question, MessagePriority::Now, asking(t.tester)).await?;
    // One of each thing more that the view reads whomever it is for: a reply, which is no answer of
    // the tester's, a task and an intention.
    let reply = MessageContext { reply_to: Some(asked), ..Default::default() };
    ops::post_message(&t.alpha, t.lead, "Or the panel?", MessagePriority::Next, reply).await?;
    t.assigned("Write the primer", false, false).await?;
    let intention = intentions::create(&t.alpha, t.lead, "Readers keep their place", String::new(), None).await?;
    intentions::assign(&t.alpha, t.lead, &intention, t.lead).await?;
    cap.lower().await?;
    let by_start = view(&t.alpha, Reader::Named(&t.tester.to_base64()[..8])).await?;
    assert_eq!(rows(&by_start, "waits_on_you").len(), 1, "{by_start}");
    assert_eq!(by_start, view(&t.alpha, Reader::Named(&t.tester.to_base64())).await?, "as by the whole id");
    Ok(())
}

/// The subagent retires, or names itself again, once the reading of the session has begun and waits for the
/// store. It stands where it stood as the reading began, and in no case in both lists or in neither.
#[tokio::test]
async fn a_principal_that_retires_or_comes_back_while_its_session_is_read_stands_in_one_list() -> Result<()> {
    for retires in [true, false] {
        // A store in memory has one connection, which the reading holds while it waits.
        let folder = tempfile::tempdir()?;
        let t = two_over(SqliteStorageEngine::open(&folder.path().join("store.sqlite")).await?).await?;
        // The reading waits for what the retired left on hold, before it reads those at work.
        ops::retire_principal(&t.beta, "lead-sam").await?;
        if !retires {
            ops::retire_principal(&t.alpha, "impl-sam").await?;
        }
        let (known, session) = (Known::read(&t.alpha).await?, Issuer::new("claude-code").session("s1"));
        let extent = Extent { sections: vec![], ready_in: None, ready: 0, unread: 0, hold_reasons: false };
        let reading = working_set::read_session(&t.alpha, &known, &session, &extent);
        tokio::pin!(reading);
        tokio::select! {
            biased;
            _ = &mut reading => panic!("the reading ended without waiting for the store"),
            () = std::future::ready(()) => {}
        }
        match retires {
            true => drop(ops::retire_principal(&t.alpha, "impl-sam").await?),
            false => drop(ops::add_principal(&t.alpha, "impl-sam", None, None, None, Some(t.subagent), None).await?),
        }
        let held = reading.await?;
        let at_work = held.active.iter().any(|h| h.principal == t.subagent);
        assert_eq!((at_work, held.retired.contains(&t.subagent)), (retires, !retires), "{held:?}");
    }
    Ok(())
}

/// The start of a person's present id that is also the start of an id another principal had, in
/// another project, names neither of them: the view asks for more of the id and shows no one's
/// questions, rather than those of the person whose present id it starts.
#[tokio::test]
async fn a_start_that_a_present_id_and_a_former_one_share_names_no_one() -> Result<()> {
    let t = two().await?;
    let question = "Should the primer name the page?";
    ops::post_message(&t.alpha, t.lead, question, MessagePriority::Now, asking(t.tester)).await?;
    let start = &t.tester.to_base64()[..8];
    let by_start = view(&t.alpha, Reader::Named(start)).await?;
    assert_eq!(rows(&by_start, "waits_on_you").len(), 1, "the start alone names the tester: {by_start}");

    formerly(&t.beta, format!("{start}{}", &EntityId::random().to_base64()[8..]), t.their_lead).await?;
    let shared = view(&t.alpha, Reader::Named(start)).await?;
    assert_eq!(
        shared["lines"],
        json!(["`--as` starts the ids of more than one principal; give more of it, so nothing here waits on you and nothing can be answered."])
    );
    assert!(rows(&shared, "waits_on_you").is_empty(), "{shared}");
    Ok(())
}

/// A name some principal has, and a principal's whole present id, say whom the view is for by
/// themselves, so no former id is asked about either: not one that begins with the name, which
/// would put the lead in the tester's place, nor one that reads as the present id, which would
/// make the lead a second principal the id may name.
#[tokio::test]
async fn no_former_id_is_asked_about_a_name_or_a_whole_present_id() -> Result<()> {
    let t = two().await?;
    let by_name = view(&t.alpha, Reader::Identity("tester")).await?;
    let present = t.tester.to_base64();
    formerly(&t.alpha, format!("tester{}", &EntityId::random().to_base64()[6..]), t.lead).await?;
    formerly(&t.alpha, present.clone(), t.lead).await?;
    for typed in ["tester", &present] {
        let named = view(&t.alpha, Reader::Named(typed)).await?;
        assert_eq!(named["lines"], by_name["lines"], "{typed}");
        assert_eq!(named["sections"], by_name["sections"], "{typed}");
    }
    Ok(())
}
