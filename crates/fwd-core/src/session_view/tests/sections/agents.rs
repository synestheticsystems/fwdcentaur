//! The sections of a session of several principals: each once for the whole session, whatever
//! principals and projects its agents hold, what each row says of whose it is and of its project,
//! and the active tasks, divided by agent where several have work in them.

use super::*;

/// The agents the rows of the section `list` name as those whose rows they are.
fn agents_named(list: &Value) -> Vec<&Value> {
    list["records"].as_array().unwrap().iter().map(|r| &r["agent"]).collect()
}

/// The agent `name` as a row names it, `how` the row is its.
fn agent(name: &str, how: &str) -> Value {
    json!({"name": name, "whose": format!("{how} {name}")})
}

/// Every section stands once, whatever principals and projects the session's agents hold (D309, "On
/// the Current Session page Waiting On You and Working On are top-level sections: questions are
/// listed by priority with a muted lozenge for who asks, and only Working On may be divided by
/// agent"). The session's own thread holds a principal in alpha and one in beta, each with a record
/// for every section: the document has one of each section, holding both principals' records, not
/// divided, since the two are one agent, and no row names an agent. With records of two projects,
/// each row names its own.
#[test]
fn a_session_with_principals_in_two_projects_has_each_section_once_and_one_agent() {
    let holds = |n: u8, in_project: u8| {
        let asked = vec![ask(n, by(to(1)), in_project), ask(n + 1, by(to(30)), in_project)];
        let assigned = vec![
            task(n + 2, TaskStatus::InProgress, "", in_project),
            task(n + 3, TaskStatus::Open, "", in_project),
            Record { project: project(in_project), ..on_hold(n + 4, "waits for the merge", "") },
        ];
        vec![section(SectionKind::YouAsked, asked), section(SectionKind::Assigned, assigned)]
    };
    let alpha = holding(20, "lead-sam", "main", holds(40, 0));
    let beta = in_beta(holding(21, "lead-ines", "main", holds(50, 1)));
    let json = printed(&held(vec![alpha, beta], person(&[])).document(PAGE));
    assert_eq!(kinds(&json), ["waits_on_you", "active_tasks", "backlog", "on_hold", "waits_on_others"]);
    for (kind, records) in [
        ("waits_on_you", ["Question 40? The whole of it.", "Question 50? The whole of it."]),
        ("active_tasks", ["Task 42", "Task 52"]),
        ("backlog", ["Task 43", "Task 53"]),
        ("on_hold", ["Task 44", "Task 54"]),
        ("waits_on_others", ["Question 41? The whole of it.", "Question 51? The whole of it."]),
    ] {
        let section = list(&json, kind);
        assert_eq!(titles(&section["records"]), records);
        assert_eq!((&section["shown"], &section["of"], &section["agents"]), (&json!(2), &json!(2), &json!([])));
        assert_eq!(agents_named(section), [&Value::Null; 2], "one agent, the session's own: {section}");
        let projects: Vec<bool> = section["records"]
            .as_array()
            .unwrap()
            .iter()
            .zip(["in alpha", "in beta"])
            .map(|(row, said)| row["tags"].as_array().unwrap().iter().any(|tag| tag["text"] == said))
            .collect();
        assert_eq!(projects, [true, true], "each row names its project: {section}");
    }
}

/// A principal that holds nothing changes nothing of the document, whichever agent's it is and
/// though it sorts before those that hold something: not the rows of the session's only agent at
/// work, which name no project, and not, where several are at work, the place of an agent, its
/// name, its project or its id, by which a reader knows it from one document to the next; and not
/// the project the address of the session's page names, though the one that holds nothing is in
/// another, where nothing else is held. It does decide that project where several hold as many, or
/// where nothing is held (`document::the_address_names_the_project_where_the_most_is_held`).
#[test]
fn a_principal_that_holds_nothing_changes_nothing_where_one_project_holds_the_most() {
    let works = |n: u8| vec![section(SectionKind::Assigned, vec![task(n, TaskStatus::InProgress, "", 1)])];
    let lead = in_beta(holding(20, "lead-sam", "main", works(10)));
    let first = in_beta(holding(30, "impl-sam", "a1", works(11)));
    let second = in_beta(holding(31, "impl-tom", "a2", works(12)));
    let idle =
        |n: u8, agent| holding(n, "a-name-that-sorts-first", agent, vec![section(SectionKind::YouAsked, Vec::new())]);
    let document = |holdings| printed(&held(holdings, person(&[])).document(PAGE));

    let alone = document(vec![lead.clone()]);
    assert_eq!(alone["companion"], format!("{PAGE}?p={}#/sessions/s1", project(1).uuid));
    assert_eq!(document(vec![idle(21, "main"), lead.clone()]), alone);
    let at_work = document(vec![lead.clone(), first.clone(), second.clone()]);
    assert_eq!(list(&at_work, "active_tasks")["agents"].as_array().map(Vec::len), Some(3));
    assert_eq!(document(vec![idle(21, "main"), lead, idle(32, "a2"), first, second]), at_work);
}

/// A row says whose it is, and how it is that agent's, only where that tells something. Where
/// another agent of the session than its own thread asks the person something, each row of what
/// waits on them names who asks, the own thread's too, and so does each row of the backlog, the
/// tasks on hold and what waits on others in its own section; a section that holds the own thread's
/// records alone names no one. One that holds a subagent's alone names it, since the person would
/// else take it for the session's own.
#[test]
fn a_row_carries_the_agent_whose_it_is_where_its_section_holds_another_agents_than_the_sessions_own() {
    let leads = vec![
        section(SectionKind::YouAsked, vec![ask(10, by(to(1)), 0), ask(11, by(to(40)), 0)]),
        section(SectionKind::Assigned, vec![task(12, TaskStatus::Open, "", 0)]),
    ];
    let implementers = vec![
        section(SectionKind::YouAsked, vec![ask(13, by(to(1)), 0), ask(16, by(Addressee::NoOne), 0)]),
        section(SectionKind::Assigned, vec![task(14, TaskStatus::Open, "", 0), on_hold(15, "waits", "")]),
    ];
    let holdings = vec![holding(20, "lead-sam", "main", leads.clone()), holding(30, "impl-sam", "a1", implementers)];
    let json = printed(&held(holdings, person(&[])).document(PAGE));
    let both = |how| [agent("lead-sam", how), agent("impl-sam", how)];
    assert_eq!(agents_named(list(&json, "waits_on_you")), both("asked by").each_ref());
    assert_eq!(agents_named(list(&json, "backlog")), both("assigned to").each_ref());
    assert_eq!(agents_named(list(&json, "on_hold")), [&agent("impl-sam", "assigned to")]);
    assert_eq!(agents_named(list(&json, "waits_on_others")), both("asked by").each_ref());

    let alone = held(vec![holding(20, "lead-sam", "main", leads)], person(&[]));
    let json = printed(&alone.document(PAGE));
    for kind in ["waits_on_you", "backlog", "waits_on_others"] {
        assert!(agents_named(list(&json, kind)).iter().all(|named| named.is_null()), "the own thread's alone: {json}");
    }
}

/// The active tasks are divided by agent only where several agents of the session have work in
/// them. With two, each stands under its name, with what it is, the session's own thread first, a
/// question asked of it before its tasks, and no row says again whose it is. An
/// agent at no work is not named, and with one agent at work the section is one list, whose rows
/// name that agent where it is not the session's own. Divided or not, the section says how many of
/// the agents' tasks could not be read.
#[test]
fn the_active_tasks_are_divided_by_agent_only_where_several_have_work() {
    let works = |n: u8| section(SectionKind::Assigned, vec![task(n, TaskStatus::InProgress, "", 0)]);
    let asked = section(SectionKind::AskedOfYou, vec![ask(16, from(1), 0)]);
    let lead = || holding(20, "lead-sam", "main", vec![works(17)]);
    let implementer = || Holding {
        role: Some(AgentRole::Implementer),
        ..holding(30, "impl-sam", "a1", vec![asked.clone(), Section { unreadable: vec![id(60)], ..works(18) }])
    };
    let not_read = json!(["fwd could not read 1 of the tasks assigned to this session's agents."]);
    let idle = || holding(31, "impl-idle", "a2", Vec::new());

    let json = printed(&held(vec![lead(), implementer(), idle()], person(&[])).document(PAGE));
    let active = list(&json, "active_tasks");
    assert_eq!((&active["records"], &active["shown"], &active["of"]), (&json!([]), &json!(3), &json!(3)));
    assert_eq!(active["lines"], not_read);
    let agents = active["agents"].as_array().unwrap();
    let heads: Vec<Value> = agents
        .iter()
        .map(|a| {
            let tags: Vec<&Value> = a["tags"].as_array().unwrap().iter().map(|t| &t["text"]).collect();
            json!([a["id"], a["title"], tags, titles(&a["records"])])
        })
        .collect();
    assert_eq!(
        heads,
        [
            json!([id(20).to_base64(), "lead-sam", ["lead"], ["Task 17"]]),
            json!([id(30).to_base64(), "impl-sam", ["implementer"], ["Question 16? The whole of it.", "Task 18"]]),
        ]
    );
    assert!(agents.iter().all(|a| agents_named(a).iter().all(|named| named.is_null())), "{active}");

    let one_at_work = |holdings| {
        let json = printed(&held(holdings, person(&[])).document(PAGE));
        let active = list(&json, "active_tasks");
        assert_eq!(active["agents"], json!([]), "one agent, no subsection: {active}");
        json!([titles(&active["records"]), agents_named(active), active["lines"]])
    };
    assert_eq!(one_at_work(vec![lead(), idle()]), json!([["Task 17"], [null], []]));
    let asked_then_has = [agent("impl-sam", "asked of"), agent("impl-sam", "assigned to")];
    assert_eq!(
        one_at_work(vec![holding(20, "lead-sam", "main", Vec::new()), implementer()]),
        json!([["Question 16? The whole of it.", "Task 18"], asked_then_has, not_read])
    );
}

/// The agents' names over the active tasks come with their projects only where those tasks are held
/// in several. With both agents at work in alpha neither's project is given, though the session's
/// own thread has a backlog in beta; with one at work in alpha and the other in beta, each one's is.
#[test]
fn an_agents_project_is_given_only_where_the_active_tasks_are_held_in_several() {
    let assigned = |n, status, in_project| vec![section(SectionKind::Assigned, vec![task(n, status, "", in_project)])];
    let lead = holding(20, "lead-sam", "main", assigned(17, TaskStatus::InProgress, 0));
    let backlog = in_beta(holding(21, "lead-ines", "main", assigned(18, TaskStatus::Open, 1)));
    let tags = |implementer| -> Vec<Vec<Value>> {
        let holdings = vec![lead.clone(), backlog.clone(), implementer];
        let json = printed(&held(holdings, person(&[])).document(PAGE));
        assert_eq!(titles(&list(&json, "backlog")["records"]), ["Task 18"], "a section with a second project");
        let texts = |agent: &Value| agent["tags"].as_array().unwrap().iter().map(|t| t["text"].clone()).collect();
        list(&json, "active_tasks")["agents"].as_array().unwrap().iter().map(texts).collect()
    };
    let in_alpha = holding(30, "impl-sam", "a1", assigned(19, TaskStatus::InProgress, 0));
    assert_eq!(tags(in_alpha), [["lead"], ["lead"]]);
    let elsewhere = in_beta(holding(30, "impl-sam", "a1", assigned(19, TaskStatus::InProgress, 1)));
    assert_eq!(tags(elsewhere), [["lead", "alpha"], ["lead", "beta"]]);
}

/// An agent with a principal in each of two projects is one agent in the active tasks, under every
/// name it works by there and both projects, each of its rows naming its own; the other agent's
/// rows, all of its one project, name none. The names, the projects and the agent's id go by the
/// order of its principals, never by that of its rows: a question asked of the second, which stands
/// before the tasks of both, changes none of them. It is one agent all the same where the subject of
/// its second principal spells the session's own thread by the session's key.
#[test]
fn an_agent_with_principals_in_two_projects_is_one_agent_of_the_active_tasks() {
    let works = |n: u8, in_project| section(SectionKind::Assigned, vec![task(n, TaskStatus::InReview, "", in_project)]);
    let asked = section(SectionKind::AskedOfYou, vec![ask(16, from(1), 1)]);
    let agents = |own_thread_in_beta: &str, second: Vec<Section>| -> Vec<Value> {
        let holdings = vec![
            holding(20, "lead-sam", "main", vec![works(17, 0)]),
            in_beta(holding(21, "lead-ines", own_thread_in_beta, second)),
            holding(30, "impl-sam", "a1", vec![works(19, 0)]),
        ];
        let json = printed(&held(holdings, person(&[])).document(PAGE));
        let said = |agent: &Value| {
            let texts = |tags: &Value| tags.as_array().unwrap().iter().map(|t| t["text"].clone()).collect::<Vec<_>>();
            let rows: Vec<_> = agent["records"].as_array().unwrap().iter().map(|r| texts(&r["tags"])).collect();
            json!([agent["id"], agent["title"], texts(&agent["tags"]), rows])
        };
        list(&json, "active_tasks")["agents"].as_array().unwrap().iter().map(said).collect()
    };
    let the_lead = |rows: Value| json!([id(20).to_base64(), "lead-sam and lead-ines", ["lead", "alpha", "beta"], rows]);
    let the_implementer = json!([id(30).to_base64(), "impl-sam", ["lead", "alpha"], [["in review"]]]);
    let tasks = [json!(["in review", "in alpha"]), json!(["in review", "in beta"])];
    let question = json!(["from tester", "in beta"]);
    for own_thread in ["main", "s1"] {
        assert_eq!(agents(own_thread, vec![works(18, 1)]), [the_lead(json!(tasks)), the_implementer.clone()]);
        assert_eq!(
            agents(own_thread, vec![asked.clone(), works(18, 1)]),
            [the_lead(json!([question, tasks[0], tasks[1]])), the_implementer.clone()]
        );
    }
}

/// A record two principals of the session would list is listed once: a question one agent of the
/// session asked another stands among the active tasks of the one it asks, and not in what waits on
/// others besides, since it waits on no one outside the session. So does one it asked of no one in
/// particular, where the other is the triage agent that answers first for it. One that could not be
/// read is counted once, in the same section, whether one of them asked the other or neither could
/// read what both were asked.
#[test]
fn a_record_two_principals_would_list_is_listed_once() {
    let (asked_of_both, between_them) = (id(60), id(61));
    let asked_of = |unreadable, asked| Section { unreadable, ..section(SectionKind::AskedOfYou, asked) };
    let of_no_one = ask(12, by(Addressee::NoOne), 0);
    let asks = section(SectionKind::YouAsked, vec![ask(10, by(to(30)), 0), ask(11, by(to(40)), 0), of_no_one]);
    let asks = Section { unreadable: vec![between_them], ..asks };
    let asked = vec![ask(10, from(20), 0), ask(12, from(20), 0)];
    let triage = holding(30, "triage-sam", "a1", vec![asked_of(vec![asked_of_both, between_them], asked)]);
    let holdings = vec![
        holding(20, "lead-sam", "main", vec![asks, asked_of(vec![asked_of_both], Vec::new())]),
        Holding { role: Some(AgentRole::Triage), ..triage },
    ];
    let json = printed(&held(holdings, person(&[])).document(PAGE));
    let active = list(&json, "active_tasks");
    assert_eq!(titles(&active["records"]), ["Question 10? The whole of it.", "Question 12? The whole of it."]);
    assert_eq!(agents_named(active), [&agent("triage-sam", "asked of"); 2]);
    assert_eq!(active["lines"], json!(["fwd could not read 2 of the questions asked of this session's agents."]));
    let others = list(&json, "waits_on_others");
    assert_eq!(titles(&others["records"]), ["Question 11? The whole of it."]);
    assert_eq!(others["lines"], json!([]), "whom the question between them asks is known");
}
