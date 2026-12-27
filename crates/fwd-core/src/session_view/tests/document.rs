//! The document as a whole: the address of the session's companion view, its other states, its
//! keys and what no string of it holds, and the caps that keep it within the budget.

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
/// principals stay, with no page and a line saying so; before anything was read, the section of the
/// active intentions stands all the same, saying fwd cannot read them, not that none is assigned; a
/// read that failed says why in plain words with no id, and keeps them too; what keeps the reader
/// from answering is said on the document.
#[test]
fn the_documents_other_states_say_what_they_are_and_keep_the_last_principals() {
    let unbound = held(Vec::new(), person(&[])).document(PAGE);
    assert_eq!(
        unbound.lines,
        ["No fwd principal is bound to this session yet. Its agent names itself with `fwd principal add <name> --role <role>`."]
    );
    assert!(unbound.principals.is_empty());

    let shown = held(vec![holding(20, "lead-sam", "main", Vec::new(), 1)], person(&[])).document(PAGE);
    let lost = shown.out_of_reach();
    assert_eq!((lost.page.as_deref(), &lost.principals), (None, &shown.principals));
    assert_eq!(lost.companion, None, "no page to open while the daemon is out of reach");
    assert_eq!(
        lost.lines,
        ["fwd's daemon is out of reach; this is what it last said, and it will show again when the daemon answers."]
    );
    let never = Document::never_read();
    assert_eq!((&never.lines, never.principals.is_empty()), (&lost.lines, true));
    assert_eq!(
        printed(&never)["sections"],
        json!([{
            "section": "active_intentions", "prominence": "primary", "title": "Active Intentions",
            "lines": ["fwd cannot read the intentions assigned to this session right now."], "shown": 0, "of": 0,
            "more": null, "records": [],
        }])
    );

    let missing = PropertyAccessError::Property(PropertyError::Missing);
    let error = anyhow::Error::new(missing).context(format!("reading {}", id(9).to_base64()));
    let failed = shown.unreadable(&error);
    assert_eq!((failed.page.as_deref(), &failed.principals), (Some(PAGE), &shown.principals));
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
    let json = printed(&held(vec![holding(20, "lead-sam", "main", sections, 0)], nobody).document(PAGE));
    assert_eq!(
        json["lines"],
        json!(["`--as` names an agent, and the view is a person's, so nothing here waits on you and nothing can be answered."])
    );
    assert_eq!(json["principals"][0]["sections"][0]["section"], "waits_on_others");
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
    let json = printed(&held(vec![holding(20, "lead\u{7}-sam", "main", sections, 0)], person(&[])).document(PAGE));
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
    assert_eq!(keys(&json), expect(&["title", "page", "companion", "lines", "sections", "principals"]));
    let list_keys = ["section", "prominence", "title", "lines", "shown", "of", "more", "records"];
    assert_eq!(keys(&json["sections"][0]), expect(&list_keys));
    let group = &json["principals"][0];
    assert_eq!(keys(group), expect(&["id", "title", "own_thread", "tags", "lines", "sections"]));
    // What waits on the person alone says how soon it is wanted, on each row and as a count.
    let row_keys = [
        "id",
        "kind",
        "title",
        "title_is_cut",
        "about",
        "hold_reason",
        "tags",
        "lines",
        "attribution",
        "holders",
        "path",
        "actions",
    ];
    let list = &group["sections"][0];
    assert_eq!(keys(list), expect(&[&list_keys[..], &["blockers"]].concat()));
    let row = &list["records"][0];
    assert_eq!(keys(row), expect(&[&row_keys[..], &["priority"]].concat()));
    for other in &group["sections"].as_array().expect("sections")[1..] {
        assert_eq!(keys(other), expect(&list_keys));
        assert_eq!(keys(&other["records"][0]), expect(&row_keys));
    }
    assert_eq!(keys(&row["about"]), expect(&["title", "tone", "path"]));
    assert_eq!(keys(&row["tags"][0]), expect(&["text", "tone", "at"]));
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
    assert_eq!((&row["title"], &group["title"]), (&json!("First"), &json!("lead-sam")));
    assert_eq!(group["sections"][1]["records"][0]["tags"][0]["text"], "from someone fwd cannot find");
    assert_eq!(group["sections"][2]["records"][0]["lines"], json!(["Its text could not be read."]));
}

/// Titles, tags and lines are capped, so that a principal with an enormous name and a task with an
/// enormous title still give a document within the budget.
#[test]
fn every_string_is_capped_and_the_whole_document_stays_within_the_budget() {
    let enormous = "x".repeat(100_001);
    let mut long = task(17, TaskStatus::InProgress, "", 0);
    long.title = "word ".repeat(1000);
    let subagent = holding(21, &enormous, "a1", vec![section(SectionKind::Assigned, vec![long])], 0);
    let document = held(vec![subagent], person(&[])).document(PAGE);
    assert!(serde_json::to_string(&document).unwrap().len() <= fit::BUDGET);
    let group = &document.principals[0];
    assert_eq!(group.title.chars().count(), TITLE_LIMIT);
    assert!(group.tags.iter().all(|tag| tag.text.chars().count() <= TAG_LIMIT));
    assert!(group.sections[0].records[0].title.chars().count() <= TITLE_LIMIT);
}
