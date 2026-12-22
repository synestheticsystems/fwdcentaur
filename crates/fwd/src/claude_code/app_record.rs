//! The Claude desktop app's own record of a principal session it hosts, the row in the app's
//! sidebar that an agent's identity stays with across the conversations held in it
//! (docs/DECISIONS.md, D280), read for one thing: which conversations the app lists as the
//! session's, its current one and its earlier ones, so that fwd keys the session by the app's id
//! for those alone (`fwd_core::session_key`; D277 and D278). The app's id alone is not enough: an
//! engine that an agent starts from inside a session (`claude -p` from a Bash command) inherits the
//! session's app id, and nothing it exposes tells it from the session's own engine, while the app's
//! record lists only the session's own conversations. The record is the app's, kept for itself and
//! documented nowhere: what is read here is what was measured on 2026-12-07 of 216 sessions'
//! records, and wherever the record's place or shape differs, it lists nothing and the session is
//! keyed by its conversation's id, as it was before the app's id was read, so a change on the app's
//! side costs the session its continuity and corrupts nothing. The rule is [`read`] alone, so that
//! a later experiment changes it in one place.

use fwd_core::session_key::AppRecord;
use serde::Deserialize;
use std::cmp::Reverse;
use std::path::{Path, PathBuf};

/// Where the app keeps its records of the sessions it hosts: under the home directory, as the app
/// keeps it on macOS. On any other system nothing is there, and nothing is listed.
pub fn folder() -> Option<PathBuf> {
    dirs::home_dir().map(|home| home.join("Library/Application Support/Claude/claude-code-sessions"))
}

/// What a folder whose copy of a record is left aside holds in its name: the app keeps there a link
/// to another folder of records, whose copies would be read twice.
const BACKUP: &str = ".symlink-backup";

/// The fields of a copy of a record read here, of the many it holds. The app leaves out the earlier
/// conversations of a session that has had one, and the current one of some records over 170 days
/// old; at a `/clear` it writes the current one as null, the one cleared moved to the earlier ones,
/// until the next message starts the new conversation and the app writes its id, tens of
/// milliseconds later (measured 2026-12-08).
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Copy {
    /// The app's id for the session.
    session_id: String,
    /// The session's current conversation, none from a `/clear` until the next message.
    cli_session_id: Option<String>,
    /// The session's earlier conversations, the earliest first.
    prior_cli_session_ids: Option<Vec<String>>,
    /// When the session was last active, in milliseconds since the epoch: the live copy is the one
    /// with the latest.
    last_activity_at: Option<i64>,
}

impl Copy {
    /// The conversations the copy lists, the latest first: its current one, where it has one, then
    /// its earlier ones from the latest, which are still the session's after a `/clear`.
    fn latest_first(self) -> Vec<String> {
        let earlier = self.prior_cli_session_ids.unwrap_or_default().into_iter().rev();
        self.cli_session_id.into_iter().chain(earlier).collect()
    }
}

/// What the app's record of the session whose app id is `app_session`, among the records in
/// `folder` ([`folder`] on this machine), lists: the conversations every readable copy lists, the
/// live copy's first, the latest first. The record is `<app_session>.json` in a folder two levels
/// down, of which the app keeps a copy wherever it kept its folders over time; a copy under a folder
/// whose name holds [`BACKUP`] is left aside. A session's list of conversations only grows, so a
/// stale copy that lists a conversation is still true evidence that it is the session's, and no
/// copy vetoes another: one that cannot be read, or names another session, is passed over. Only
/// where no copy could be read does it say so ([`AppRecord::Unread`]). What it passed over, and why,
/// it logs at debug level.
pub fn read(folder: &Path, app_session: &str) -> AppRecord {
    let file = format!("{app_session}.json");
    let mut copies: Vec<Copy> = copies(folder, &file).iter().filter_map(|path| copy(path, app_session)).collect();
    if copies.is_empty() {
        tracing::debug!("no copy of the desktop app's record {file} could be read under {}", folder.display());
        return AppRecord::Unread;
    }
    copies.sort_by_key(|c| Reverse(c.last_activity_at));
    let mut listed: Vec<String> = Vec::new();
    for conversation in copies.into_iter().flat_map(Copy::latest_first) {
        if !listed.contains(&conversation) {
            listed.push(conversation);
        }
    }
    AppRecord::Lists(listed)
}

/// Every copy of the record `file` two folders down in `folder`, but those under a backup's folder;
/// a folder that cannot be read is passed over.
fn copies(folder: &Path, file: &str) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for outer in kept(folder) {
        for inner in kept(&outer) {
            let copy = inner.join(file);
            if copy.is_file() {
                found.push(copy);
            }
        }
    }
    found
}

/// The folders in `folder`, links to folders included, but those whose name holds [`BACKUP`]; none
/// where it cannot be read.
fn kept(folder: &Path) -> Vec<PathBuf> {
    let entries = match std::fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(error) => {
            tracing::debug!("{} could not be read: {error}", folder.display());
            return Vec::new();
        }
    };
    let mut kept = Vec::new();
    for path in entries.filter_map(|entry| entry.ok().map(|entry| entry.path())) {
        let backup = path.file_name().and_then(|name| name.to_str()).is_some_and(|name| name.contains(BACKUP));
        if !backup && path.is_dir() {
            kept.push(path);
        }
    }
    kept
}

/// The copy at `path`, when it can be read as a record of the session `app_session`.
fn copy(path: &Path, app_session: &str) -> Option<Copy> {
    let read = std::fs::read(path).map_err(|e| e.to_string());
    match read.and_then(|bytes| serde_json::from_slice::<Copy>(&bytes).map_err(|e| e.to_string())) {
        Ok(copy) if copy.session_id == app_session => Some(copy),
        Ok(copy) => {
            tracing::debug!("{} names the session {}, not {app_session}", path.display(), copy.session_id);
            None
        }
        Err(error) => {
            tracing::debug!("{} could not be read as a record of the desktop app: {error}", path.display());
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    const APP: &str = "local_0a0a0a0a-0a0a-4a0a-8a0a-0a0a0a0a0a0a";
    const FIRST: &str = "44444444-4444-4444-8444-444444444444";
    const SECOND: &str = "55555555-5555-4555-8555-555555555555";
    const NOW: &str = "66666666-6666-4666-8666-666666666666";

    /// A record of the session as the app writes one: its current conversation, its earlier ones
    /// only where it has had any, as the app leaves the key out otherwise, and a field not read here.
    fn record(current: &str, prior: &[&str], active: i64) -> Value {
        let mut record =
            json!({"sessionId": APP, "cliSessionId": current, "lastActivityAt": active, "title": "a session"});
        if !prior.is_empty() {
            record["priorCliSessionIds"] = json!(prior);
        }
        record
    }

    /// Writes `record` as the copy in `folder`/`outer`/`inner`.
    fn write(folder: &Path, outer: &str, inner: &str, record: &Value) {
        let dir = folder.join(outer).join(inner);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(format!("{APP}.json")), record.to_string()).unwrap();
    }

    fn lists(conversations: &[&str]) -> AppRecord {
        AppRecord::Lists(conversations.iter().map(|c| c.to_string()).collect())
    }

    /// A session that has had one conversation, whose record has no earlier ones, lists that one;
    /// one that has had several lists them the latest first.
    #[test]
    fn a_record_lists_its_current_conversation_and_its_earlier_ones_the_latest_first() {
        let folder = tempfile::tempdir().unwrap();
        write(folder.path(), "account", "org", &record(FIRST, &[], 1));
        assert_eq!(read(folder.path(), APP), lists(&[FIRST]));
        write(folder.path(), "account", "org", &record(NOW, &[FIRST, SECOND], 2));
        assert_eq!(read(folder.path(), APP), lists(&[NOW, SECOND, FIRST]));
        assert_eq!(read(folder.path(), "local_another"), AppRecord::Unread, "another session has no record here");
    }

    /// From a `/clear` until the next message the app's record has no current conversation, the one
    /// cleared among the earlier ones, as the app leaves it: those are still the session's.
    #[test]
    fn a_record_after_a_clear_lists_its_earlier_conversations() {
        let folder = tempfile::tempdir().unwrap();
        let cleared = json!({
            "sessionId": APP,
            "cliSessionId": null,
            "priorCliSessionIds": [FIRST],
            "priorCliSessionLeftAt": {FIRST: 3},
            "lastActivityAt": 3,
        });
        write(folder.path(), "account", "org", &cleared);
        assert_eq!(read(folder.path(), APP), lists(&[FIRST]));
    }

    /// The copies of a record list together, the live copy's first, and a backup's is left aside.
    #[test]
    fn every_readable_copy_lists_and_a_backups_is_left_aside() {
        let folder = tempfile::tempdir().unwrap();
        write(folder.path(), "old-account", "org", &record(FIRST, &[], 1));
        write(folder.path(), "account", "org", &record(NOW, &[SECOND], 3));
        write(folder.path(), "account", "org.symlink-backup.20260705173011", &record("backup-only", &[], 4));
        write(folder.path(), "other.symlink-backup.1", "org", &record("backup-only", &[], 5));
        assert_eq!(read(folder.path(), APP), lists(&[NOW, SECOND, FIRST]));
    }

    /// No copy vetoes: one that is no JSON, one that lists no conversation, and one that names
    /// another session are passed over, and only where no copy can be read does the record say so.
    #[test]
    fn a_copy_that_cannot_be_read_is_passed_over() {
        let folder = tempfile::tempdir().unwrap();
        assert_eq!(read(&folder.path().join("absent"), APP), AppRecord::Unread);
        let dir = folder.path().join("account/broken");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(format!("{APP}.json")), "{\"sessionId\": ").unwrap();
        assert_eq!(read(folder.path(), APP), AppRecord::Unread, "the one copy is no record");
        let mut no_current = record(NOW, &[], 9);
        no_current.as_object_mut().unwrap().remove("cliSessionId");
        write(folder.path(), "account", "old", &no_current);
        assert_eq!(read(folder.path(), APP), lists(&[]), "a record over 170 days old can list nothing");
        let mut another = record(SECOND, &[], 8);
        another["sessionId"] = json!("local_another");
        write(folder.path(), "account", "another", &another);
        write(folder.path(), "account", "org", &record(NOW, &[], 2));
        assert_eq!(read(folder.path(), APP), lists(&[NOW]));
    }
}
