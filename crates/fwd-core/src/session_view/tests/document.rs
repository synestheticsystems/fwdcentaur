//! The document as a whole: the address of the session's companion view, its other states, its
//! keys, what no string of it holds, and the caps of its strings.

use super::*;
use ankurah::property::PropertyError;

/// The document gives the address of the session's companion view, the page's own route for the
/// session after the page's address, which the page reads back as that session's.
#[test]
fn the_document_gives_the_address_of_the_sessions_companion_view() {
    let json = printed(&held(Vec::new(), person(&[])).document(PAGE));
    assert_eq!(json["companion"], format!("{PAGE}#/sessions/s1"));
    let route = json["companion"].as_str().and_then(|address| address.strip_prefix(PAGE)).expect("after the page");
    assert_eq!(Route::parse(route), Route::Session("s1".into()));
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
