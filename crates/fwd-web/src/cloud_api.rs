//! The cloud server's HTTP API, for what the server must do itself: start a person's session from
//! the identity provider's ID token, list and make the person's projects, give the ticket that opens
//! its socket, and let the person approve or deny a wallboard's pairing. What the pages show of a
//! project they read through the page's node instead (`session`). Where the server is, the page
//! reads from its settings (`config`).

mod config;

pub use config::Config;

use crate::http::{self, Body, Method};
use crate::session::HostedProject;
use crate::sign_in::PersonSession;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use url::Url;

const SESSION_PATH: &str = "/api/session";
const PROJECTS_PATH: &str = "/api/projects";
const PENDING_DEVICE_PATH: &str = "/api/device/pending";
const APPROVE_DEVICE_PATH: &str = "/api/device/approve";
const SOCKET_TICKET_PATH: &str = "/api/socket-ticket";

/// The server's account of a refusal, `{ "code", "message" }`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ApiError {
    pub code: String,
    pub message: String,
}

/// Why the server did not do what was asked.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ApiFailure {
    #[error("Could not reach the server: {0}")]
    Unreachable(#[from] http::Unreachable),
    /// The server's own account, in words for a person.
    #[error("{}", .error.message)]
    Refused { status: u16, error: ApiError },
    #[error("The server gave an answer this page cannot read (status {status}): {reason}")]
    Unreadable { status: u16, reason: String },
}

impl ApiFailure {
    /// Whether the server refused the token the request carried, or found none: then every request
    /// with that token would fail, so a person must sign in again, and a wallboard be paired again.
    /// The status alone says so, since what stands in front of the server can answer for it with a
    /// body of its own, or with none.
    pub fn refuses_credential(&self) -> bool {
        matches!(self, ApiFailure::Refused { status: 401, .. } | ApiFailure::Unreadable { status: 401, .. })
    }

    /// Whether the server may have done what was asked all the same: anything but its own refusal
    /// says only that the page never read how the request ended.
    pub fn may_have_been_done(&self) -> bool {
        !matches!(self, ApiFailure::Refused { .. })
    }
}

/// Hands the server the identity provider's ID token, with the nonce the sign-in sent, for a
/// session of the server's own.
pub async fn start_session(server: &Url, id_token: &str, nonce: &str) -> Result<PersonSession, ApiFailure> {
    #[derive(Serialize)]
    struct SessionRequest<'a> {
        id_token: &'a str,
        nonce: &'a str,
    }
    let body = serde_json::to_string(&SessionRequest { id_token, nonce }).expect("two strings write as JSON");
    let answer = send(server, None, Method::Post, SESSION_PATH, Some(&body)).await?;
    read_answer(answer)
}

/// A project as the server lists it for the person.
#[derive(Deserialize)]
struct ListedProject {
    uuid: String,
    name: String,
}

impl From<ListedProject> for HostedProject {
    fn from(listed: ListedProject) -> HostedProject {
        HostedProject { id: listed.uuid, name: listed.name, error: None }
    }
}

/// A wallboard's pairing that waits for the person, as the server finds it by its user code.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct PendingPairing {
    pub user_code: String,
    /// Seconds until the code expires.
    pub expires_in: u64,
}

/// What opens the server's socket to a node: the server upgrades a connection only at an address
/// that carries a ticket, which only a token it accepts gets, so that no one without one can join
/// its system. It lasts as long as the token it was made from, through every reconnection.
#[derive(Deserialize)]
pub struct SocketTicket {
    pub ticket: String,
}

impl SocketTicket {
    /// The ticket in the server's answer to a request for one.
    pub fn read(answer: http::Answer) -> Result<SocketTicket, ApiFailure> {
        read_answer(answer)
    }
}

/// The server's API as one person, or one paired wallboard: every request carries their token.
#[derive(Clone)]
pub struct Api {
    server: Url,
    token: String,
}

/// Names the server alone: the token is a credential, which no log may hold.
impl std::fmt::Debug for Api {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Api").field("server", &self.server.as_str()).finish_non_exhaustive()
    }
}

impl Api {
    pub fn new(server: Url, token: String) -> Api {
        Api { server, token }
    }

    pub fn server(&self) -> &Url {
        &self.server
    }

    pub fn token(&self) -> &str {
        &self.token
    }

    /// The ticket that opens the server's socket to a node presenting this API's token.
    pub async fn socket_ticket(&self) -> Result<SocketTicket, ApiFailure> {
        SocketTicket::read(self.send(Method::Post, SOCKET_TICKET_PATH, None).await?)
    }

    /// The person's projects.
    pub async fn projects(&self) -> Result<Vec<HostedProject>, ApiFailure> {
        let listed: Vec<ListedProject> = read_answer(self.send(Method::Get, PROJECTS_PATH, None).await?)?;
        Ok(listed.into_iter().map(HostedProject::from).collect())
    }

    /// Makes a project named `name`, owned by the person.
    pub async fn create_project(&self, name: &str) -> Result<HostedProject, ApiFailure> {
        let body = serde_json::json!({ "name": name }).to_string();
        let made: ListedProject = read_answer(self.send(Method::Post, PROJECTS_PATH, Some(&body)).await?)?;
        Ok(made.into())
    }

    /// The pairing that waits under `user_code`, or none when the server knows no such code, or
    /// it has expired.
    pub async fn pending_pairing(&self, user_code: &str) -> Result<Option<PendingPairing>, ApiFailure> {
        let query = url::form_urlencoded::Serializer::new(String::new()).append_pair("user_code", user_code).finish();
        let answer = self.send(Method::Get, &format!("{PENDING_DEVICE_PATH}?{query}"), None).await?;
        if answer.status == 404 {
            return Ok(None);
        }
        read_answer(answer).map(Some)
    }

    /// Approves the pairing waiting under `user_code` for the project `project`, or denies it.
    pub async fn decide_pairing(&self, user_code: &str, project: &str, approve: bool) -> Result<(), ApiFailure> {
        let body = serde_json::json!({ "user_code": user_code, "project": project, "approve": approve }).to_string();
        read_done(self.send(Method::Post, APPROVE_DEVICE_PATH, Some(&body)).await?)
    }

    async fn send(&self, method: Method, path: &str, body: Option<&str>) -> Result<http::Answer, ApiFailure> {
        send(&self.server, Some(&self.token), method, path, body).await
    }
}

async fn send(
    server: &Url,
    token: Option<&str>,
    method: Method,
    path: &str,
    json: Option<&str>,
) -> Result<http::Answer, ApiFailure> {
    let address = server.join(path).expect("a route's path joins any server origin");
    let body = json.map(|text| Body { content_type: "application/json", text });
    Ok(http::send(method, address.as_str(), token, body).await?)
}

/// Reads an answer as the API sets it out: the route's body with a status of success, or an
/// [`ApiError`] with any other.
fn read_answer<A: DeserializeOwned>(answer: http::Answer) -> Result<A, ApiFailure> {
    let http::Answer { status, body } = answer;
    if (200..300).contains(&status) {
        return serde_json::from_str(&body)
            .map_err(|error| ApiFailure::Unreadable { status, reason: error.to_string() });
    }
    Err(refusal(status, &body))
}

/// Reads an answer that carries no body when the server did what was asked.
fn read_done(answer: http::Answer) -> Result<(), ApiFailure> {
    match answer.status {
        200..=299 => Ok(()),
        status => Err(refusal(status, &answer.body)),
    }
}

fn refusal(status: u16, body: &str) -> ApiFailure {
    match serde_json::from_str::<ApiError>(body) {
        Ok(error) => ApiFailure::Refused { status, error },
        Err(_) => ApiFailure::Unreadable { status, reason: "its answer is no error the API sets out".to_owned() },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    fn answer(status: u16, body: &str) -> http::Answer {
        http::Answer { status, body: body.to_owned() }
    }

    #[test]
    fn a_successful_answer_reads_as_the_routes_body_and_any_other_as_the_servers_refusal() {
        let uuid = "6f1c2c7e-4a43-4d8e-9a36-0c3a9d1b2e10";
        let made: ListedProject =
            read_answer(answer(201, &json!({ "uuid": uuid, "name": "Garden" }).to_string())).unwrap();
        let made = HostedProject::from(made);
        assert_eq!((made.id.as_str(), made.name.as_str(), made.error), (uuid, "Garden", None));
        let refused =
            read_answer::<Value>(answer(403, r#"{"code":"not_allowed","message":"Not on the list."}"#)).unwrap_err();
        assert_eq!(refused.to_string(), "Not on the list.");
        assert!(!refused.refuses_credential());
        assert!(matches!(read_answer::<Value>(answer(502, "<html>")), Err(ApiFailure::Unreadable { status: 502, .. })));
        assert_eq!(read_done(answer(204, "")), Ok(()));
    }

    // A 401 means the server no longer accepts the session, as after it changes its signing key,
    // and every request of the person's would then fail; a 403 is a refusal of one request.
    #[test]
    fn only_a_401_refuses_the_session() {
        let refused =
            read_done(answer(401, r#"{"code":"credential_refused","message":"Sign in again."}"#)).unwrap_err();
        assert!(refused.refuses_credential());
        for body in ["", "<html>401 Unauthorized</html>", r#"{"error":"unauthorized"}"#] {
            assert!(read_done(answer(401, body)).unwrap_err().refuses_credential(), "a 401 with the body {body:?}");
        }
        assert!(!read_done(answer(502, "<html>")).unwrap_err().refuses_credential());
        assert!(!ApiFailure::from(http::Unreachable::Late).refuses_credential());
        assert!(!read_done(answer(404, r#"{"code":"not_found","message":"No such code."}"#))
            .unwrap_err()
            .refuses_credential());
    }

    // A project may have been made, or a display allowed, though the page never read so.
    #[test]
    fn only_the_servers_own_refusal_says_that_a_request_was_not_carried_out() {
        let refused = read_done(answer(403, r#"{"code":"not_allowed","message":"Not on the list."}"#)).unwrap_err();
        assert!(!refused.may_have_been_done());
        assert!(ApiFailure::from(http::Unreachable::Late).may_have_been_done());
        assert!(read_done(answer(502, "<html>")).unwrap_err().may_have_been_done());
    }
}
