//! The Claude desktop app's own record of a session it hosts, read for one thing: whether the app
//! vouches that a conversation is the session's, its current one or an earlier one, so that fwd
//! keys the session by the app's id (`fwd_core::session_key`; docs/DECISIONS.md, D277). The app's id
//! alone is not enough: an engine that an agent starts from inside a session (`claude -p` from a
//! Bash command) inherits the session's app id, and nothing it exposes tells it from the session's
//! own engine, while the app's record lists only the session's own conversations. The record is the
//! app's, kept for itself and documented nowhere: wherever its place or its shape differs from what
//! is read here, nothing is vouched for and the session is keyed by its conversation's id, as it was
//! before the app's id was read, so a change on the app's side costs the session its continuity and
//! corrupts nothing. The rule is [`vouches`] alone, so that a later experiment changes it in one
//! place.

use serde::Deserialize;
use std::path::{Path, PathBuf};

/// Where the app keeps its records of the sessions it hosts: under the home directory, as the app
/// keeps it on macOS. On any other system nothing is there, and nothing is vouched for.
pub fn folder() -> Option<PathBuf> {
    dirs::home_dir().map(|home| home.join("Library/Application Support/Claude/claude-code-sessions"))
}

/// What a folder whose copy of a record is left aside holds in its name: the app keeps a link to
/// another folder of records under it, whose copies would be read twice.
const BACKUP: &str = ".symlink-backup";

/// The fields of a record read here, of the many it holds.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    /// The app's id for the session.
    session_id: String,
    /// The session's current conversation.
    cli_session_id: String,
    /// The session's earlier conversations.
    prior_cli_session_ids: Vec<String>,
    /// When the session was last active, in milliseconds since the epoch.
    last_activity_at: i64,
}

/// Whether the app's record of the session whose app id is `app_session`, among the records in
/// `folder` ([`folder`] on this machine), lists `conversation` as the session's current conversation
/// or an earlier one. The record is `<app_session>.json` in a folder two levels down, of which the
/// app may keep several copies: the one with the latest activity is read, and a copy under a folder
/// whose name holds [`BACKUP`] is left aside. Anything that goes wrong is no vouching: no copy, a
/// folder or a copy that cannot be read, a copy that is no such record or lacks one of its fields,
/// and a record of another session.
pub fn vouches(folder: &Path, app_session: &str, conversation: &str) -> bool {
    let Ok(copies) = copies(folder, &format!("{app_session}.json")) else { return false };
    let mut latest: Option<Record> = None;
    for copy in copies {
        let Some(record) = read(&copy) else { return false };
        if latest.as_ref().is_none_or(|l| record.last_activity_at > l.last_activity_at) {
            latest = Some(record);
        }
    }
    latest.is_some_and(|record| {
        record.session_id == app_session
            && (record.cli_session_id == conversation || record.prior_cli_session_ids.iter().any(|c| c == conversation))
    })
}

/// Every copy of the record `file` two folders down in `folder`, but those under a backup's folder.
fn copies(folder: &Path, file: &str) -> std::io::Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    for outer in kept(folder)? {
        for inner in kept(&outer)? {
            let copy = inner.join(file);
            if copy.is_file() {
                found.push(copy);
            }
        }
    }
    Ok(found)
}

/// The folders in `folder`, links to folders included, but those whose name holds [`BACKUP`].
fn kept(folder: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut kept = Vec::new();
    for entry in std::fs::read_dir(folder)? {
        let path = entry?.path();
        let backup = path.file_name().and_then(|name| name.to_str()).is_some_and(|name| name.contains(BACKUP));
        if !backup && path.is_dir() {
            kept.push(path);
        }
    }
    Ok(kept)
}

/// The record a copy holds, none when it cannot be read as one.
fn read(copy: &Path) -> Option<Record> {
    serde_json::from_slice(&std::fs::read(copy).ok()?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    const APP: &str = "local_2b5d1f5a-66c8-4826-b823-26ed94dd90a3";
    const NOW: &str = "6a2dce9d-d911-43b7-989a-e858600c1a8e";
    const BEFORE: &str = "0f3c2b1a-1111-4111-8111-111111111111";
    /// The conversation of an engine started from inside the session, which inherits its app id.
    const NESTED: &str = "9e9e9e9e-2222-4222-8222-222222222222";

    /// A record of the session as the app writes one, with fields read here and one that is not.
    fn record(current: &str, prior: &[&str], active: i64) -> Value {
        json!({
            "sessionId": APP,
            "cliSessionId": current,
            "priorCliSessionIds": prior,
            "lastActivityAt": active,
            "title": "a session",
        })
    }

    /// Writes `record` as the copy in `folder`/`outer`/`inner`.
    fn write(folder: &Path, outer: &str, inner: &str, record: &Value) {
        let dir = folder.join(outer).join(inner);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(format!("{APP}.json")), record.to_string()).unwrap();
    }

    #[test]
    fn the_record_vouches_for_the_current_and_earlier_conversations_and_no_other() {
        let folder = tempfile::tempdir().unwrap();
        write(folder.path(), "account", "org", &record(NOW, &[BEFORE], 2));
        assert!(vouches(folder.path(), APP, NOW));
        assert!(vouches(folder.path(), APP, BEFORE));
        assert!(!vouches(folder.path(), APP, NESTED), "an engine started from the session is not listed");
        assert!(!vouches(folder.path(), "local_another", NOW), "another session has no record here");
    }

    /// Of several copies the one with the latest activity is read, and a backup's is left aside
    /// however recent it is.
    #[test]
    fn the_latest_copy_is_read_and_a_backups_is_left_aside() {
        let folder = tempfile::tempdir().unwrap();
        write(folder.path(), "account", "old-org", &record(BEFORE, &[], 1));
        write(folder.path(), "account", "org", &record(NOW, &[], 2));
        assert!(vouches(folder.path(), APP, NOW));
        assert!(!vouches(folder.path(), APP, BEFORE), "the older copy is not read");
        write(folder.path(), "account", "org.symlink-backup.20260705173011", &record(NESTED, &[], 3));
        write(folder.path(), "other.symlink-backup.1", "org", &record(NESTED, &[], 4));
        assert!(vouches(folder.path(), APP, NOW));
        assert!(!vouches(folder.path(), APP, NESTED));
    }

    /// Anything that goes wrong is no vouching: no folder, a copy that is not JSON, one that lacks a
    /// field, and one that names another session.
    #[test]
    fn whatever_goes_wrong_vouches_for_nothing() {
        let folder = tempfile::tempdir().unwrap();
        assert!(!vouches(&folder.path().join("absent"), APP, NOW));
        write(folder.path(), "account", "org", &record(NOW, &[], 2));
        let dir = folder.path().join("account/broken");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(format!("{APP}.json")), "{\"sessionId\": ").unwrap();
        assert!(!vouches(folder.path(), APP, NOW), "an unreadable copy");
        std::fs::remove_dir_all(&dir).unwrap();
        let mut lacking = record(NOW, &[], 3);
        lacking.as_object_mut().unwrap().remove("priorCliSessionIds");
        write(folder.path(), "account", "lacking", &lacking);
        assert!(!vouches(folder.path(), APP, NOW), "a copy without a field");
        std::fs::remove_dir_all(folder.path().join("account/lacking")).unwrap();
        let mut another = record(NOW, &[], 3);
        another["sessionId"] = json!("local_another");
        write(folder.path(), "account", "another", &another);
        assert!(!vouches(folder.path(), APP, NOW), "the latest copy names another session");
    }
}
