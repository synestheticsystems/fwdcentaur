//! Whose groups the view holds and whom it is for: the groups of the session's own thread before
//! its subagents', in one order whichever project the view is read through, what the view says of
//! a session whose agents have all retired, how it hears one of them name itself again and shows
//! it, and the person resolved once and strictly in each project, by a name, by an id they have or
//! had, and by the start of either.

use super::*;
use fwd_core::messages::MessageParts;
use fwd_core::routing;
use fwd_core::session_view::Held;

/// The session's own thread's groups come first, by project name, then its subagent's, whichever
/// project the view is read through.
#[tokio::test]
async fn the_groups_stand_in_one_order_whichever_project_the_view_is_read_through() -> Result<()> {
    let t = two().await?;
    for graph in [&t.beta, &t.alpha] {
        let json = view(graph, Reader::Identity("tester")).await?;
        let groups: Vec<String> = json["principals"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|g| format!("{} {}", g["title"].as_str().unwrap_or(""), g["tags"][1]["text"].as_str().unwrap_or("")))
            .collect();
        assert_eq!(groups, ["lead-sam alpha", "lead-sam beta", "impl-sam alpha"], "{json}");
    }
    Ok(())
}

/// A session whose agents have all retired is not a session nobody ever named themselves in. An
/// implementer puts its task on hold for a merge and retires, and then the session's own agent
/// retires, in each project: the view says that every principal bound to the session has retired,
/// nothing of how an agent names itself, and keeps the group of the task left on hold. The view of
/// a session no principal was ever bound to is the one that says how its agent names itself.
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
    let groups: Vec<&Value> = json["principals"].as_array().into_iter().flatten().map(|g| &g["title"]).collect();
    assert_eq!(groups, [&json!("impl-sam")], "what it left on hold stays in view: {json}");

    let never_bound = session_view::read(&t.alpha, "s2", Reader::Identity("tester")).await?.document(PAGE);
    let told = "Its agent names itself with `fwd principal add <name> --role <role>`.";
    assert!(matches!(&never_bound.lines[..], [line] if line.ends_with(told)), "{:?}", never_bound.lines);
    Ok(())
}

/// A session whose agents had all retired has an agent again once one of them names itself again,
/// and a view of it that stands hears so. Its implementer retires, then its own agent, in each
/// project: the view says that every principal bound to the session has retired and holds no
/// group, and it listens still to the principals bound to the session. The session's own agent
/// then names itself again in alpha, as `fwd principal add` run as that principal does. That wakes
/// the view that listened already, through its read of alpha's principals of the session; read
/// again, the view holds that principal's group and says nothing of the session, whose other
/// principals are retired still.
#[tokio::test]
async fn the_view_of_a_session_whose_agents_had_all_retired_hears_one_name_itself_again_and_shows_it() -> Result<()> {
    let t = two().await?;
    for (graph, name) in [(&t.alpha, "impl-sam"), (&t.alpha, "lead-sam"), (&t.beta, "lead-sam")] {
        ops::retire_principal(graph, name).await?;
    }
    // What a view says of the whole session, and the principals whose groups it holds.
    let shown = |held: &Held| {
        let document = held.document(PAGE);
        (document.lines, document.principals.into_iter().map(|group| group.id).collect::<Vec<_>>())
    };
    let all_retired = session_view::read(&t.alpha, "s1", Reader::Identity("tester")).await?;
    let line = "Every fwd principal bound to this session has retired.".to_string();
    assert_eq!(shown(&all_retired), (vec![line], Vec::new()));
    // The view's live reads, opened as a follower that has just read the view opens them, each
    // past its first results: the one watcher of the test, which nothing below opens again.
    let reads = all_retired.live_reads();
    let alpha = t.alpha.projects().await?.into_iter().find(|p| p.name == "alpha").expect("alpha");
    let bound_in_alpha = LiveRead::SessionPrincipals { project: alpha, session: "s1".into() };
    assert!(reads.contains(&bound_in_alpha), "the view does not listen to the session's principals: {reads:?}");
    let mut following = Following::open(&t.alpha, reads.clone())?;
    for read in &reads {
        following.until(read, 1).await;
    }

    ops::add_principal(&t.alpha, "lead-sam", None, None, None, Some(t.lead), Some("claude-code:s1/main")).await?;
    assert_eq!(following.next().await, Some(bound_in_alpha), "its naming itself again reached the view that listened");
    let named_again = session_view::read(&t.alpha, "s1", Reader::Identity("tester")).await?;
    assert_eq!(shown(&named_again), (Vec::new(), vec![t.lead]), "its group, and nothing said of the session");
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
    let waiting = rows(&json, 0, "waits_on_you");
    assert_eq!(waiting.len(), 1, "{json}");
    assert_eq!(waiting[0]["id"], in_alpha.to_base64());
    assert_eq!(waiting[0]["actions"][0]["args"][3], t.tester.to_base64());
    let others = rows(&json, 1, "waits_on_others");
    assert_eq!(others.len(), 1, "a question to one of two people named tester is no one's here: {json}");
    assert_eq!(
        json["lines"],
        json!(["More than one person is named tester in beta: what they are asked there is not counted as waiting on you, and none of it can be answered here."])
    );
    assert!(twin != t.their_tester);

    let by_id = view(&t.alpha, Reader::Named(&t.tester.to_base64()[..8])).await?;
    assert_eq!(by_id["principals"], json["principals"], "an id's start names the same person");

    let agent = view(&t.alpha, Reader::Named("impl-sam")).await?;
    assert_eq!(
        agent["lines"],
        json!(["impl-sam names an agent, and the view is a person's, so nothing here waits on you and nothing can be answered."])
    );
    assert!(rows(&agent, 0, "waits_on_you").is_empty());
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
        assert_eq!(rows(&by_present_id, 1, "waits_on_you").len(), 1, "through {through}: {by_present_id}");
        for typed in [&former[..], &former[..8]] {
            let by_former_id = view(graph, Reader::Named(typed)).await?;
            assert_eq!(by_former_id["lines"], by_present_id["lines"], "{typed} through {through}");
            assert_eq!(by_former_id["principals"], by_present_id["principals"], "{typed} through {through}");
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
    // the tester's, a task, a notification and an intention.
    let reply = MessageContext { reply_to: Some(asked), ..Default::default() };
    ops::post_message(&t.alpha, t.lead, "Or the panel?", MessagePriority::Next, reply).await?;
    t.assigned("Write the primer", false, false).await?;
    let plan = routing::plan_for_message(&t.alpha, &t.alpha.get::<(PlacementView, MessageParts)>(asked).await?).await?;
    routing::apply(&t.alpha, &plan).await?;
    let intention = intentions::create(&t.alpha, t.lead, "Readers keep their place", String::new(), None).await?;
    intentions::assign(&t.alpha, t.lead, &intention, t.lead).await?;
    cap.lower().await?;
    let by_start = view(&t.alpha, Reader::Named(&t.tester.to_base64()[..8])).await?;
    assert_eq!(rows(&by_start, 0, "waits_on_you").len(), 1, "{by_start}");
    assert_eq!(by_start, view(&t.alpha, Reader::Named(&t.tester.to_base64())).await?, "as by the whole id");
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
    assert_eq!(rows(&by_start, 0, "waits_on_you").len(), 1, "the start alone names the tester: {by_start}");

    formerly(&t.beta, format!("{start}{}", &EntityId::random().to_base64()[8..]), t.their_lead).await?;
    let shared = view(&t.alpha, Reader::Named(start)).await?;
    assert_eq!(
        shared["lines"],
        json!(["`--as` starts the ids of more than one principal; give more of it, so nothing here waits on you and nothing can be answered."])
    );
    assert!(rows(&shared, 0, "waits_on_you").is_empty(), "{shared}");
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
        assert_eq!(named["principals"], by_name["principals"], "{typed}");
    }
    Ok(())
}
