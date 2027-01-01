//! The person's session with the cloud server, as the server answered the sign-in: kept in the
//! browser's local storage, so that a reload or a second tab (the pairing page a wallboard's code
//! opens, say) stays signed in until the server's token expires, and cleared when the person signs
//! out.

use serde::{Deserialize, Serialize};

const STORAGE_KEY: &str = "fwd.session";

/// How long before its expiry a session is let go, so that no request leaves with a token that
/// expires on its way.
const EXPIRY_MARGIN_MS: i64 = 30_000;

/// The server's answer to a sign-in: its session token, which every request and the page's node
/// present, when the token expires, and who the person is.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PersonSession {
    pub token: String,
    /// Milliseconds since the Unix epoch.
    pub expires_ms: i64,
    pub person: Person,
}

/// Who signed in, as the server knows them: the id of their person record, which owns their
/// projects, and the name and email address the identity provider gave.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Person {
    pub id: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub email: Option<String>,
}

/// Leaves the token out: it is a credential, which no log may hold.
impl std::fmt::Debug for PersonSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PersonSession")
            .field("expires_ms", &self.expires_ms)
            .field("person", &self.person)
            .finish_non_exhaustive()
    }
}

/// This browser would not let the page keep the person's session.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("This browser would not let the page keep your sign-in, because its local storage is off or full.")]
pub struct NoStorage;

impl PersonSession {
    /// Whether the session's token is still good at `now_ms`, with [`EXPIRY_MARGIN_MS`] to spare.
    pub fn is_current(&self, now_ms: i64) -> bool {
        now_ms + EXPIRY_MARGIN_MS < self.expires_ms
    }

    /// The milliseconds from `now_ms` until the session is let go.
    pub fn remaining_ms(&self, now_ms: i64) -> i64 {
        self.expires_ms - EXPIRY_MARGIN_MS - now_ms
    }

    /// Who signed in, for the page to show: their name, or their email address, as the identity
    /// provider gave them.
    pub fn display_name(&self) -> Option<&str> {
        fn shown(text: &Option<String>) -> Option<&str> {
            text.as_deref().filter(|text| !text.trim().is_empty())
        }
        shown(&self.person.name).or(shown(&self.person.email))
    }

    /// The kept session, while it is current. One that has expired, or that this page cannot read,
    /// is removed, and the person is signed out.
    pub fn load() -> Option<PersonSession> {
        let storage = local_storage().ok()?;
        let text = storage.get_item(STORAGE_KEY).ok().flatten()?;
        match serde_json::from_str::<PersonSession>(&text) {
            Ok(session) if session.is_current(js_sys::Date::now() as i64) => Some(session),
            Ok(_) => {
                PersonSession::clear();
                None
            }
            Err(error) => {
                tracing::warn!("the kept session cannot be read, so the person is signed out: {error}");
                PersonSession::clear();
                None
            }
        }
    }

    pub fn save(&self) -> Result<(), NoStorage> {
        let text = serde_json::to_string(self).expect("a session writes as JSON");
        local_storage()?.set_item(STORAGE_KEY, &text).map_err(|_| NoStorage)
    }

    /// Forgets the session. Where the browser keeps no storage there is nothing to forget.
    pub fn clear() {
        if let Ok(storage) = local_storage() {
            // Removing an item from storage that the page can read throws only where storage is
            // off, and then nothing is kept.
            let _ = storage.remove_item(STORAGE_KEY);
        }
    }
}

fn local_storage() -> Result<web_sys::Storage, NoStorage> {
    web_sys::window().and_then(|window| window.local_storage().ok().flatten()).ok_or(NoStorage)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(expires_ms: i64, name: Option<&str>, email: Option<&str>) -> PersonSession {
        let person =
            Person { id: "cGVyc29u".to_owned(), name: name.map(str::to_owned), email: email.map(str::to_owned) };
        PersonSession { token: "t".to_owned(), expires_ms, person }
    }

    #[test]
    fn a_session_is_let_go_a_margin_before_it_expires() {
        let session = session(1_000_000, None, None);
        assert!(session.is_current(1_000_000 - EXPIRY_MARGIN_MS - 1));
        assert!(!session.is_current(1_000_000 - EXPIRY_MARGIN_MS));
        assert!(!session.is_current(2_000_000));
        assert_eq!(session.remaining_ms(900_000), 100_000 - EXPIRY_MARGIN_MS);
    }

    #[test]
    fn a_person_is_shown_by_name_else_by_email_address() {
        assert_eq!(session(0, Some("Ada Lovelace"), Some("ada@example.com")).display_name(), Some("Ada Lovelace"));
        assert_eq!(session(0, None, Some("ada@example.com")).display_name(), Some("ada@example.com"));
        assert_eq!(session(0, Some(" "), Some("ada@example.com")).display_name(), Some("ada@example.com"));
        assert_eq!(session(0, Some(" "), None).display_name(), None);
    }

    #[test]
    fn the_servers_answer_reads_with_or_without_a_name_and_an_address() {
        let answer = r#"{"token":"eyJ.eyJ.c2ln","expires_ms":1794643200000,"person":{"id":"cGVyc29u","name":null,"email":"ada@example.com"}}"#;
        let session: PersonSession = serde_json::from_str(answer).unwrap();
        assert_eq!(session.person.name, None);
        assert_eq!(session.display_name(), Some("ada@example.com"));
        let bare: PersonSession =
            serde_json::from_str(r#"{"token":"t","expires_ms":1,"person":{"id":"cGVyc29u"}}"#).unwrap();
        assert_eq!(bare.person.email, None);
    }
}
