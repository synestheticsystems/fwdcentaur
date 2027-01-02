//! The document as a whole: the address of the session's companion view, its other states, its
//! keys, what no string of it holds, and the caps of its strings.

use super::active_intentions::intention;
use super::memories::{memory, own_thread, subagent};
use super::memory::{AttachedMemory, SessionPrincipal};
use super::*;
use ankurah::property::PropertyError;

/// The document gives the address of the session's companion view: after the page's address, the
/// project it opens on, then the page's own route for the session, which the page reads back as that
/// session's. With no active principal it names no project, also where one that retired left a task on
/// hold.
#[test]
fn the_document_gives_the_address_of_the_sessions_companion_view() {
    let lead = holding(20, "lead-sam", "main", vec![section(SectionKind::Assigned, vec![on_hold(17, "", "")])]);
    let mut retired = held(Vec::new(), person(&[]));
    retired.records.retired = BTreeSet::from([lead.principal]);
    retired.records.left_on_hold = vec![lead.clone()];
    for (view, query) in [
        (held(vec![lead], person(&[])), format!("?p={}", project(0).uuid)),
        (held(Vec::new(), person(&[])), String::new()),
        (retired, String::new()),
    ] {
        let json = printed(&view.document(PAGE));
        assert_eq!(json["companion"], format!("{PAGE}{query}#/sessions/s1"));
        let address = json["companion"].as_str().expect("an address");
        let route = address.strip_prefix(&format!("{PAGE}{query}")).expect("after the page and its project");
        assert_eq!(Route::parse(route), Route::session("s1"));
    }
}

/// The address names the project that holds the most of what the session's active principals hold,
/// whichever of them holds it: not the first by name, where the own thread holds nothing or less. Of
/// projects that hold as many, one of the own thread's goes before one that subagents alone work in,
/// then the first by name; and where nothing is held, the first active principal's.
#[test]
fn the_address_names_the_project_where_the_most_is_held() {
    // First by name, and the last by its record's id.
    let aleph = ProjectRecord { name: "aleph".into(), ..project(2) };
    let (alpha, beta) = (project(0), project(1));
    let working = |n: u8, agent: &str, project: &ProjectRecord, tasks: &[u8]| {
        let in_it = |t: &u8| Record { project: project.clone(), ..task(*t, TaskStatus::Open, "", 0) };
        let sections = vec![section(SectionKind::Assigned, tasks.iter().map(in_it).collect())];
        Holding { project: project.clone(), ..holding(n, "sam", agent, sections) }
    };
    let own = |n, project, tasks: &[u8]| working(n, "main", project, tasks);
    let cases = [
        ("the own thread idle in the first", vec![own(20, &alpha, &[]), own(21, &beta, &[10])], &beta),
        ("more held in the later", vec![own(20, &alpha, &[10]), own(21, &beta, &[11, 12])], &beta),
        ("more held in the earlier", vec![own(20, &alpha, &[10, 11]), own(21, &beta, &[12])], &alpha),
        ("as many in both", vec![own(20, &aleph, &[10]), own(21, &alpha, &[11])], &aleph),
        ("as many where subagents alone work", vec![own(20, &beta, &[10]), working(30, "a1", &alpha, &[11])], &beta),
        (
            "as many of two subagents', the own thread idle in one",
            vec![own(20, &beta, &[]), working(30, "a1", &alpha, &[10]), working(31, "a2", &beta, &[11])],
            &beta,
        ),
        (
            "two subagents' together, and less of the own thread's",
            vec![own(20, &alpha, &[10]), working(30, "a1", &beta, &[11]), working(31, "a2", &beta, &[12])],
            &beta,
        ),
        (
            "the own thread idle in each, subagents at work in one",
            vec![own(20, &alpha, &[]), own(21, &beta, &[]), working(30, "a1", &beta, &[10])],
            &beta,
        ),
        ("nothing held", vec![own(20, &alpha, &[]), own(21, &beta, &[])], &alpha),
        ("nothing held, by subagents alone", vec![working(30, "a1", &beta, &[])], &beta),
    ];
    let goes_elsewhere = |(what, holdings, expected): (&'static str, Vec<Holding>, &ProjectRecord)| {
        let address = held(holdings, person(&[])).document(PAGE).companion;
        (address != Some(format!("{PAGE}?p={}#/sessions/s1", expected.uuid))).then_some(what)
    };
    let elsewhere: Vec<&str> = cases.into_iter().filter_map(goes_elsewhere).collect();
    assert_eq!(elsewhere, Vec::<&str>::new());
}

/// Where the session's active principals hold no question and no task, the address names the project with
/// the most of the page's other rows, its intentions and its memories counted alike and each once, though the
/// own thread is bound in the first by name too. Between projects with as many it goes as between those with
/// as many questions and tasks. A memory attached to retired principals alone does not count, and one task
/// outweighs any number of intentions and memories.
#[test]
fn where_no_question_or_task_is_held_the_address_goes_by_the_intentions_and_the_memories() {
    let idle_in_both =
        || vec![holding(20, "lead-sam", "main", Vec::new()), in_beta(holding(21, "lead-sam", "main", Vec::new()))];
    let of = |n: u8, in_project: u8, to: &[SessionPrincipal]| AttachedMemory {
        project: project(in_project),
        ..memory(n, to)
    };
    let leads = |n: u8, in_project: u8| of(n, in_project, &[own_thread(0)]);
    let to_two = of(50, 0, &[own_thread(0), subagent(30, 0)]);
    let with_a_subagent = || [idle_in_both(), vec![holding(30, "impl-sam", "a1", Vec::new())]].concat();
    let subagent_in_the_first =
        || vec![in_beta(holding(21, "lead-sam", "main", Vec::new())), holding(30, "impl-sam", "a1", Vec::new())];
    let a_task_in_the_first = || {
        let mut holdings = idle_in_both();
        holdings[0].sections = vec![section(SectionKind::Assigned, vec![task(10, TaskStatus::Open, "", 0)])];
        holdings
    };
    let cases = [
        ("intentions in the later", idle_in_both(), vec![intention(40, 1)], vec![], 1),
        ("memories in the later", idle_in_both(), vec![], vec![leads(50, 1)], 1),
        (
            "more intentions than memories",
            idle_in_both(),
            vec![intention(40, 1), intention(41, 1)],
            vec![leads(50, 0)],
            1,
        ),
        ("more memories than intentions", idle_in_both(), vec![intention(40, 0)], vec![leads(50, 1), leads(51, 1)], 1),
        ("an intention in one, a memory in the other", idle_in_both(), vec![intention(40, 1)], vec![leads(50, 0)], 0),
        (
            "fewer intentions, and more of both together",
            idle_in_both(),
            vec![intention(40, 0), intention(41, 0), intention(42, 1)],
            vec![leads(50, 1), leads(51, 1)],
            1,
        ),
        (
            "as many where subagents alone work",
            subagent_in_the_first(),
            vec![intention(40, 1)],
            vec![of(50, 0, &[subagent(30, 0)])],
            1,
        ),
        ("a memory attached to two", with_a_subagent(), vec![intention(40, 1), intention(41, 1)], vec![to_two], 1),
        (
            "memories of a retired subagent's",
            idle_in_both(),
            vec![intention(40, 1)],
            vec![of(50, 0, &[subagent(32, 0)]), of(51, 0, &[subagent(32, 0)])],
            1,
        ),
        (
            "one task in the earlier",
            a_task_in_the_first(),
            vec![intention(40, 1), intention(41, 1)],
            vec![leads(50, 1), leads(51, 1)],
            0,
        ),
    ];
    let goes_elsewhere = |(what, holdings, intentions, memories, expected): (&'static str, _, _, _, u8)| {
        let address = Held { intentions, memories, ..held(holdings, person(&[])) }.document(PAGE).companion;
        (address != Some(format!("{PAGE}?p={}#/sessions/s1", project(expected).uuid))).then_some(what)
    };
    let elsewhere: Vec<&str> = cases.into_iter().filter_map(goes_elsewhere).collect();
    assert_eq!(elsewhere, Vec::<&str>::new());
}

/// What is counted for the address is what its active principals have rows of, in whichever section and
/// whoever asked, each once and in the project it is in: a question one agent of the session asked another
/// is one, a question the person has answered is none, a record that moved counts where it is now, and what
/// a retired principal left on hold does not count.
#[test]
fn the_address_goes_by_the_rows_of_the_active_principals_each_once_where_it_is() {
    let assigned = |tasks| section(SectionKind::Assigned, tasks);
    let opened = |n, in_project| task(n, TaskStatus::Open, "", in_project);
    let lead_in_beta = || in_beta(holding(20, "lead-sam", "main", vec![assigned(vec![opened(10, 1)])]));
    let address = |view: &Held| view.document(PAGE).companion;
    let on = |n: u8| Some(format!("{PAGE}?p={}#/sessions/s1", project(n).uuid));

    let asks = holding(30, "impl-sam", "a1", vec![section(SectionKind::YouAsked, vec![ask(11, by(to(31)), 0)])]);
    let is_asked = holding(31, "impl-tom", "a2", vec![section(SectionKind::AskedOfYou, vec![ask(11, from(30), 0)])]);
    assert_eq!(address(&held(vec![lead_in_beta(), asks, is_asked], person(&[]))), on(1), "one question");

    let to_the_person = vec![section(SectionKind::YouAsked, vec![ask(12, by(to(1)), 0), ask(13, by(to(1)), 0)])];
    let holdings = vec![holding(21, "lead-sam", "main", to_the_person), lead_in_beta()];
    assert_eq!(address(&held(holdings.clone(), person(&[]))), on(0), "two questions that wait on the person");
    assert_eq!(address(&held(holdings, person(&[id(12), id(13)]))), on(1), "both answered");

    let asked_of_others = vec![ask(17, by(to(40)), 0), ask(18, by(to(40)), 0)];
    for (what, in_alpha) in [
        ("two tasks on hold", assigned(vec![on_hold(15, "", ""), on_hold(16, "", "")])),
        ("two questions that wait on others", section(SectionKind::YouAsked, asked_of_others)),
        (
            "two questions asked of an agent",
            section(SectionKind::AskedOfYou, vec![ask(19, from(1), 0), ask(22, from(1), 0)]),
        ),
    ] {
        let holdings = vec![holding(21, "lead-sam", "main", vec![in_alpha]), lead_in_beta()];
        assert_eq!(address(&held(holdings, person(&[]))), on(0), "{what}");
    }

    let moved = holding(20, "lead-sam", "main", vec![assigned(vec![opened(14, 1)])]);
    assert_eq!(address(&held(vec![moved], person(&[]))), on(1), "a task of beta's, held by a principal in alpha");

    let mut left = held(vec![lead_in_beta()], person(&[]));
    let parked = vec![on_hold(15, "", ""), on_hold(16, "", "")];
    left.records.left_on_hold = vec![holding(32, "impl-done", "a3", vec![assigned(parked)])];
    assert_eq!(address(&left), on(1), "what a retired principal left");
}

/// A session no principal is bound to says so in one line; with the daemon out of reach, the last
/// sections stay, with no page and a line saying so; before anything was read, the section of the
/// active intentions stands all the same, saying fwd cannot read them, not that none is assigned; a
/// read that failed says why in plain words with no id, and keeps them too; what keeps the reader
/// from answering is said on the document.
#[test]
fn the_documents_other_states_say_what_they_are_and_keep_the_last_sections() {
    let unbound = held(Vec::new(), person(&[])).document(PAGE);
    assert_eq!(
        unbound.lines,
        ["No fwd principal is bound to this session yet. Its agent names itself with `fwd principal add <name> --role <role>`, or a principal that exists already is bound to it (`fwd principal bind`)."]
    );
    assert_eq!(kinds(&printed(&unbound)), Vec::<&str>::new());

    let working = vec![section(SectionKind::Assigned, vec![task(17, TaskStatus::InProgress, "", 0)])];
    let shown = held(vec![holding(20, "lead-sam", "main", working)], person(&[])).document(PAGE);
    assert_eq!(kinds(&printed(&shown)), ["active_tasks"]);
    let lost = shown.out_of_reach();
    assert_eq!((lost.page.as_deref(), &lost.sections), (None, &shown.sections));
    assert_eq!(lost.companion, None, "no page to open while the daemon is out of reach");
    assert_eq!(
        lost.lines,
        ["fwd's daemon is out of reach; this is what it last said, and it will show again when the daemon answers."]
    );
    let never = Document::never_read();
    assert_eq!(never.lines, lost.lines);
    assert_eq!(
        printed(&never)["sections"],
        json!([{
            "section": "active_intentions", "prominence": "primary", "title": "Active Intentions",
            "lines": ["fwd cannot read the intentions assigned to this session right now."], "shown": 0, "of": 0,
            "over": false, "threshold": WAITING_THRESHOLD, "more": null, "records": [], "agents": [],
        }])
    );

    let missing = PropertyAccessError::Property(PropertyError::Missing);
    let error = anyhow::Error::new(missing).context(format!("reading {}", id(9).to_base64()));
    let failed = shown.unreadable(&error);
    assert_eq!((failed.page.as_deref(), &failed.sections), (Some(PAGE), &shown.sections));
    assert_eq!(failed.companion, shown.companion);
    assert_eq!(
        failed.lines,
        ["fwd could not read what this session holds: a field of a record it reads could not be read. This is what it last read; it tries again."]
    );
    let claimed = session_key::SessionsDisagree {
        conversation: id(9).to_base64(),
        sessions: BTreeSet::from([
            "local_x, for which fwd records it".into(),
            "local_y, for which fwd records it".into(),
        ]),
    };
    assert_eq!(
        shown.unreadable(&claimed.into()).lines,
        ["fwd could not read what this session holds: its conversation is recorded for more than one session, and fwd does not guess which it belongs to. This is what it last read; it tries again."]
    );
    let other = shown.unreadable(&anyhow!("no such table {}", id(9).to_base64()));
    assert_eq!(
        other.lines,
        ["fwd could not read what this session holds: the daemon did not give what it asked for. This is what it last read; it tries again."]
    );

    let mut nobody = person(&[]);
    nobody.handle = None;
    nobody.principals.clear();
    nobody.said = Some(
        "`--as` names an agent, and the view is a person's, so nothing here waits on you and nothing can be answered."
            .into(),
    );
    let sections = vec![section(SectionKind::YouAsked, vec![ask(10, by(to(1)), 0)])];
    let json = printed(&held(vec![holding(20, "lead-sam", "main", sections)], nobody).document(PAGE));
    assert_eq!(
        json["lines"],
        json!(["`--as` names an agent, and the view is a person's, so nothing here waits on you and nothing can be answered."])
    );
    assert_eq!(kinds(&json), ["waits_on_others"]);
}

/// The document has the contract's keys and no others, at every level, and no string holds a
/// control or direction character but a line's own newlines, whatever the records' text and names
/// hold; a principal the view cannot find is named without its id; a text that could not be read
/// says so.
#[test]
fn the_document_has_the_contracts_keys_and_no_control_characters() {
    let mut tricky = ask(10, by(to(1)), 0);
    tricky.text = Some("First\r\nsecond\tline\u{0} and more words than a title\u{202E}".into());
    tricky.about = Some(id(98));
    let mut unread = task(17, TaskStatus::Open, "", 0);
    unread.text = None;
    let sections = vec![
        section(SectionKind::YouAsked, vec![tricky]),
        section(SectionKind::AskedOfYou, vec![ask(11, from(99), 0)]),
        section(SectionKind::Assigned, vec![unread]),
    ];
    let working = vec![task(18, TaskStatus::InProgress, "", 0), on_hold(19, "waits", "")];
    let working = vec![section(SectionKind::Assigned, working)];
    let holdings = vec![holding(20, "lead\u{7}-sam", "main", sections), holding(21, "impl\u{1b}-sam", "a1", working)];
    let attached = memory::AttachedMemory {
        id: id(50),
        title: "The websocket client\u{0}\nretries reads\u{202E} alone".into(),
        description: "A write\u{0} is\r\nnot sent\u{202E} again".into(),
        why: "two\trecords\u{7}".into(),
        writer: id(21),
        written: 0,
        project: project(1),
        touched: Some(0),
        to: vec![memory::SessionPrincipal { id: id(30), project: project(0), own_thread: false }],
    };
    let mut view = Held { memories: vec![attached], ..held(holdings, person(&[])) };
    view.names.insert(id(21), "impl\u{1b}-sam".into());
    let json = printed(&view.document(PAGE));
    let keys = |v: &Value| -> Vec<String> {
        let mut keys: Vec<String> = v.as_object().expect("an object").keys().cloned().collect();
        keys.sort();
        keys
    };
    let expect = |names: &[&str]| -> Vec<String> {
        let mut names: Vec<String> = names.iter().map(|n| n.to_string()).collect();
        names.sort();
        names
    };
    assert_eq!(keys(&json), expect(&["title", "page", "companion", "lines", "sections"]));
    let list_keys =
        ["section", "prominence", "title", "lines", "shown", "of", "over", "threshold", "more", "records", "agents"];
    let row_keys = [
        "id",
        "kind",
        "title",
        "title_is_cut",
        "about",
        "agent",
        "hold_reason",
        "tags",
        "age",
        "lines",
        "attribution",
        "holders",
        "path",
        "actions",
    ];
    // What waits on the person alone says how soon it is wanted, on each row and as a count.
    let waits = list(&json, "waits_on_you");
    assert_eq!(keys(waits), expect(&[&list_keys[..], &["blockers"]].concat()));
    let row = &waits["records"][0];
    assert_eq!(keys(row), expect(&[&row_keys[..], &["priority"]].concat()));
    let agent = &list(&json, "active_tasks")["agents"][0];
    assert_eq!(keys(agent), expect(&["id", "title", "tags", "records"]));
    assert_eq!(kinds(&json), ["waits_on_you", "active_tasks", "backlog", "on_hold", "memories"]);
    for other in json["sections"].as_array().expect("sections").iter().filter(|s| s["section"] != "waits_on_you") {
        assert_eq!(keys(other), expect(&list_keys), "{other}");
    }
    let first_row = |kind| &list(&json, kind)["records"][0];
    for other in [&agent["records"][0], first_row("backlog"), first_row("on_hold"), first_row("memories")] {
        assert_eq!(keys(other), expect(&row_keys), "{other}");
    }
    assert_eq!(keys(&row["about"]), expect(&["title", "tone", "path"]));
    let whose = &list(&json, "on_hold")["records"][0]["agent"];
    assert_eq!(whose, &json!({"name": "impl-sam", "whose": "assigned to impl-sam"}));
    assert_eq!(keys(&row["tags"][0]), expect(&["text", "tone", "at"]));
    assert_eq!(row["age"], json!({"active_hours": 0, "last_use": row["tags"][0]["at"]}));
    assert_eq!(keys(&row["actions"][0]), expect(&["label", "args", "input", "act", "by"]));
    assert_eq!(keys(&row["actions"][0]["input"]), expect(&["prompt", "multiline", "default"]));

    fn strings<'a>(v: &'a Value, key: &str, out: &mut Vec<(String, &'a str)>) {
        match v {
            Value::String(s) => out.push((key.to_string(), s)),
            Value::Array(items) => items.iter().for_each(|i| strings(i, key, out)),
            Value::Object(map) => map.iter().for_each(|(k, i)| strings(i, k, out)),
            _ => {}
        }
    }
    let mut all = Vec::new();
    strings(&json, "", &mut all);
    for (key, s) in all {
        let allowed = |c: char| key == "lines" && c == '\n';
        assert!(!s.chars().any(|c| (c.is_control() || c == '\u{202E}') && !allowed(c)), "{key}: {s:?}");
    }
    assert_eq!(row["lines"], json!(["second    line and more words than a title"]));
    assert_eq!((&row["title"], &agent["title"]), (&json!("First"), &json!("lead-sam")));
    assert_eq!(agent["records"][0]["tags"][0]["text"], "from someone fwd cannot find");
    assert_eq!(list(&json, "backlog")["records"][0]["lines"], json!(["Its text could not be read."]));
}

/// A record's title, an agent's name and a tag are each capped, whatever the records hold: an
/// agent's name whether it stands over its work or on its row, and a tag where a project's name
/// makes one longer than its cap.
#[test]
fn every_string_the_records_give_is_capped() {
    let enormous = "x".repeat(100_001);
    let mut long = task(17, TaskStatus::InProgress, "", 0);
    long.title = "word ".repeat(1000);
    let subagent = || Holding {
        project: ProjectRecord { name: "alpha ".repeat(20), ..project(0) },
        ..holding(21, &enormous, "a1", vec![section(SectionKind::Assigned, vec![long.clone()])])
    };
    let alone = held(vec![subagent()], person(&[])).document(PAGE);
    let row = &alone.section(ListKind::ActiveTasks).unwrap().records[0];
    assert_eq!(row.title.chars().count(), TITLE_LIMIT);
    assert_eq!(row.agent.as_ref().unwrap().name.chars().count(), TITLE_LIMIT);
    // Beside an agent at work in another project, the agent's name comes with its project's.
    let working = vec![section(SectionKind::Assigned, vec![task(18, TaskStatus::InProgress, "", 1)])];
    let lead = Holding { project: project(1), ..holding(20, "lead-sam", "main", working) };
    let beside = held(vec![lead, subagent()], person(&[])).document(PAGE);
    let agent = &beside.section(ListKind::ActiveTasks).unwrap().agents[1];
    assert_eq!(agent.title.chars().count(), TITLE_LIMIT);
    let tags: Vec<usize> = agent.tags.iter().map(|tag| tag.text.chars().count()).collect();
    assert_eq!(tags, ["lead".len(), TAG_LIMIT], "what it is, and its project's name, cut");
}
