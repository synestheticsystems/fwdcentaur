//! What the built `fwd` prints of a converted folder that its daemon serves: to the script that switches a machine to
//! such a folder, and to whoever lists the records there or looks at one.

use std::collections::BTreeSet;

use ankurah::EntityId;
use fwd_store_convert_0_10::files::sqlite::open_immutable;
use rusqlite::Connection;
use serde_json::{json, Map, Value as Json};
use tempfile::TempDir;

use super::found::by_the_judge;
use super::served::Served;
use super::*;

/// The commands that list every record of a kind in a project, each with the query for those of the former store. That
/// of scopes leaves out one that has ended, and the fixture has none.
const LISTS: [(&[&str], &str); 4] = [
    (&["scope", "list"], "SELECT id FROM scope WHERE project = ?"),
    (&["decision", "list"], "SELECT id FROM decision WHERE project = ?"),
    (&["principal", "list", "--all"], "SELECT id FROM principal WHERE project = ?"),
    // An intention alone has both a place and a description.
    (&["intention", "list"], "SELECT id FROM placement WHERE project = ? AND description IS NOT NULL"),
];

/// The relations that `graph` gives: each that is in force and touches a task of the project.
const RELATIONS_OF_TASKS: &str = "SELECT id FROM relation WHERE project = ?1 AND status IN ('accepted', 'proposed')
    AND EXISTS (SELECT * FROM task WHERE task.project = ?1 AND task.id IN (from_id, to_id))";

/// What `task show` is to give of a task that had no hold, or one while it was open or in progress. Its `context` is
/// held where the JSON of every record is, in the library's tests, and so is that of a message.
const TASK: &str = "SELECT json_object('id', id, 'title', title, 'status', iif(hold IS NULL, status, 'on_hold'),
    'hold_reason', hold, 'what', ifnull(what, ''), 'why', ifnull(why, ''), 'done_when', ifnull(done_when, ''),
    'needs_review', json(iif(needs_review, 'true', 'false')), 'not_before', not_before, 'priority', priority,
    'labels', json(labels), 'assignee', assignee, 'created_by', created_by, 'created', created, 'updated', updated,
    'closed', closed, 'closed_reason', closed_reason) FROM task WHERE title = ?";

/// What `message show` is to give of a message that someone wrote. No message of the fixture has a scope, and the
/// former table no column for one.
const MESSAGE: &str = "SELECT json_object('id', id, 'content', content, 'author', author, 'created', created,
    'priority', priority, 'status', status, 'task', task, 'anchor', anchor, 'scope', NULL, 'decision', decision,
    'reply_to', reply_to, 'thread', thread, 'edited', edited, 'edited_by', edited_by) FROM message WHERE content = ?";

/// What `message show` is to give of the comment of a hold on a task that someone is assigned to.
const COMMENT_OF_A_HOLD: &str = "SELECT json_object('content', hold, 'author', assignee, 'task', id, 'edited', NULL,
    'migrated', 'ankurah-0.10/hold-reason') FROM task WHERE title = ?";

struct Project {
    /// What a command is given for it.
    uuid: String,
    /// The id that its record had.
    record: String,
}

/// The fixture's former store, as SQLite reads it.
struct Former {
    store: Connection,
    /// By their names.
    projects: BTreeMap<String, Project>,
    /// The id that each record has now, by the one that it had.
    now: BTreeMap<String, EntityId>,
}

impl Former {
    fn read() -> Self {
        let store = open_immutable(&fixture("migrated").join("store.sqlite")).unwrap();
        let mut projects = store.prepare("SELECT name, uuid, id FROM project").unwrap();
        let read = projects.query_map([], |row| Ok((row.get(0)?, Project { uuid: row.get(1)?, record: row.get(2)? })));
        let read = read.unwrap().map(Result::unwrap).collect();
        drop(projects);
        let scratch = TempDir::new().unwrap();
        Self { store, projects: read, now: by_the_judge(&scratch.path().join("report")) }
    }

    /// The ids that the records of `project` which `query` selects have now.
    fn ids(&self, query: &str, project: &Project) -> BTreeSet<String> {
        let mut query = self.store.prepare(query).unwrap();
        let had = query.query_map([&project.record], |row| row.get::<_, String>(0)).unwrap();
        had.map(|had| self.now[&had.unwrap()].to_base64()).collect()
    }

    /// The object that `query` makes of the record that `named` names, with the ids that records have now.
    fn object(&self, query: &str, named: &str) -> Map<String, Json> {
        let object: String = self.store.query_row(query, [named], |row| row.get(0)).unwrap();
        let mut object: Map<String, Json> = serde_json::from_str(&object).unwrap();
        for value in object.values_mut() {
            if let Some(now) = value.as_str().and_then(|string| self.now.get(string)) {
                *value = json!(now.to_base64());
            }
        }
        object
    }
}

/// The ids that `records` have under `key`, which are as many.
fn ids<'a>(records: impl IntoIterator<Item = &'a Json>, key: &str) -> BTreeSet<String> {
    let mut ids = BTreeSet::new();
    for record in records {
        let id = record[key].as_str().unwrap_or_else(|| panic!("no {key}: {record}"));
        assert!(ids.insert(id.to_owned()), "{id} twice");
    }
    ids
}

/// Holds `printed` to `expected`, whose every key is to be there with its value. Commands print more than that.
fn assert_has(printed: &Json, expected: &Map<String, Json>) {
    let there = |key: &String| (key.clone(), printed.get(key).unwrap_or_else(|| panic!("no {key}: {printed}")).clone());
    assert_eq!(&expected.keys().map(there).collect::<Map<_, _>>(), expected);
}

/// The script knows the daemon by `pid`, and goes on where `projects` has each project with no `error`.
fn assert_status(served: &Served, former: &Former) {
    let status = served.prints(&["daemon", "status"]);
    assert_eq!(status["pid"], json!(served.pid()));
    let projects = status["projects"].as_array().unwrap();
    assert_eq!(ids(projects, "id"), former.projects.values().map(|project| project.uuid.clone()).collect());
    assert!(projects.iter().all(|project| project.get("error").is_none()), "{status}");
}

fn assert_lists(served: &Served, former: &Former, project: &Project) {
    let prints = |arguments: &[&str]| served.prints(&[&["--project", &project.uuid], arguments].concat());
    // The script counts these two and the decisions.
    let graph = prints(&["graph", "--all"]);
    let [tasks, relations] = ["tasks", "relations"].map(|key| ids(graph[key].as_array().unwrap(), "id"));
    assert_eq!(tasks, former.ids("SELECT id FROM task WHERE project = ?", project));
    assert_eq!(relations, former.ids(RELATIONS_OF_TASKS, project));
    for (command, query) in LISTS {
        assert_eq!(ids(prints(command).as_array().unwrap(), "id"), former.ids(query, project), "{command:?}");
    }

    let messages = prints(&["message", "list"]);
    let is_migrated = |message: &&Json| message.get("migrated").is_some();
    let (migrated, written): (Vec<&Json>, Vec<&Json>) = messages.as_array().unwrap().iter().partition(is_migrated);
    assert_eq!(ids(written, "id"), former.ids("SELECT id FROM message WHERE project = ?", project));
    let held = former.ids("SELECT id FROM task WHERE project = ? AND hold IS NOT NULL", project);
    assert_eq!(ids(migrated, "task"), held);
}

fn assert_shown(served: &Served, former: &Former, project: &Project) {
    let prints = |arguments: &[&str]| served.prints(&[&["--project", &project.uuid], arguments].concat());
    let on_hold = "Nail up the south board";
    for title in [on_hold, "Draw and hang the north pier's board"] {
        let task = former.object(TASK, title);
        assert_has(&prints(&["task", "show", task["id"].as_str().unwrap()]), &task);
    }

    let edited = former.object(MESSAGE, "The gauge reads low at dawn and at dusk.");
    let shown = prints(&["message", "show", edited["id"].as_str().unwrap()]);
    assert_has(&shown, &edited);
    assert_eq!(shown.get("migrated"), None);

    let comment = former.object(COMMENT_OF_A_HOLD, on_hold);
    let comments = prints(&["message", "list", "--on", comment["task"].as_str().unwrap()]);
    let [only] = &comments.as_array().unwrap()[..] else { panic!("{comments}") };
    assert_has(&prints(&["message", "show", only["id"].as_str().unwrap()]), &comment);
}

#[tokio::test]
async fn the_command_prints_the_records_of_a_converted_folder_as_the_former_store_has_them() {
    let former = Former::read();
    let mut served = Served::start();
    served.running().await;

    assert_status(&served, &former);
    for project in former.projects.values() {
        assert_lists(&served, &former, project);
    }
    assert_shown(&served, &former, &former.projects["harbor"]);
}
