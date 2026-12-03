//! The cloud server's settings and HTTP API, for what the server must do itself: start a person's
//! session from the identity provider's ID token, list and make the person's projects, and let the
//! person approve or deny a wallboard's pairing. What the pages show of a project they read through
//! the page's node instead (`session`).
//!
//! One build serves the hosted page and a run on a developer's computer; what tells them apart is
//! `/config.json`, served beside the page and read when it starts:
//!
//! ```json
//! { "server": "https://svc.example.com", "issuer": "https://id.example.com", "client_id": "app_example" }
//! ```

use crate::http::{self, Body, Method};
use crate::session::HostedProject;
use crate::sign_in::PersonSession;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use url::Url;

/// Where the settings are, beside the page.
const CONFIG_PATH: &str = "/config.json";
const SESSION_PATH: &str = "/api/session";
const PROJECTS_PATH: &str = "/api/projects";
const PENDING_DEVICE_PATH: &str = "/api/device/pending";
const APPROVE_DEVICE_PATH: &str = "/api/device/approve";
const SOCKET_TICKET_PATH: &str = "/api/socket-ticket";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    /// The server's origin, such as `https://svc.example.com`: where the page sends its API
    /// requests and opens its node's socket.
    pub server: Url,
    /// The identity provider's issuer, as its discovery document and its ID tokens state it: kept
    /// as written, because the two are compared as text.
    pub issuer: String,
    /// The web app's client id at the provider, a public client that signs in with PKCE and no
    /// secret, which the server checks an ID token's audience against.
    pub client_id: String,
}

/// Why the page has no settings to start with.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ConfigFailure {
    #[error("This copy of fwd could not load its settings, config.json: {0}")]
    Unreachable(#[from] http::Unreachable),
    #[error("This copy of fwd has no settings: config.json answered with status {0}.")]
    NotServed(u16),
    #[error("This copy of fwd has settings it cannot use. config.json {0}")]
    Unusable(#[from] Unusable),
}

/// What is wrong with the text of `config.json`, said of the file.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Unusable {
    #[error("does not read as the settings this page takes: {0}")]
    NotSettings(String),
    #[error("names {0:?} as the server, which is not an http or https origin: a scheme and a host, and a port if any, with nothing after them.")]
    NotAnOrigin(String),
    #[error("names {0:?} as the identity provider's issuer, which is not an http or https address.")]
    NotAnIssuer(String),
    #[error("gives the identity provider no client id.")]
    NoClientId,
}

/// The file as JSON carries it, before its rules are checked. A field it does not define fails to
/// read, so that a misspelt setting is reported rather than left unused.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ConfigFile {
    server: String,
    issuer: String,
    client_id: String,
}

impl Config {
    /// Fetches `/config.json` from the page's own origin, never from the browser's cache, so that a
    /// changed file takes effect at the next load.
    pub async fn fetch() -> Result<Config, ConfigFailure> {
        let answer = http::send(Method::Get, CONFIG_PATH, None, None).await?;
        match answer.status {
            200 => Ok(Config::read(&answer.body)?),
            status => Err(ConfigFailure::NotServed(status)),
        }
    }

    /// Reads the text of `config.json`.
    pub fn read(text: &str) -> Result<Config, Unusable> {
        let file: ConfigFile = serde_json::from_str(text).map_err(|error| Unusable::NotSettings(error.to_string()))?;
        let server = origin(&file.server).ok_or(Unusable::NotAnOrigin(file.server))?;
        if !Url::parse(&file.issuer).is_ok_and(|url| is_web(&url) && url.query().is_none() && url.fragment().is_none())
        {
            return Err(Unusable::NotAnIssuer(file.issuer));
        }
        if file.client_id.trim().is_empty() {
            return Err(Unusable::NoClientId);
        }
        Ok(Config { server, issuer: file.issuer, client_id: file.client_id })
    }
}

/// `text` as an http or https origin: a scheme, a host and an optional port, with nothing after
/// them but a slash. The server's routes are paths from the root of its origin.
fn origin(text: &str) -> Option<Url> {
    let url = Url::parse(text).ok()?;
    let bare = is_web(&url) && url.path() == "/" && url.query().is_none() && url.fragment().is_none();
    let anonymous = url.username().is_empty() && url.password().is_none();
    (bare && anonymous).then_some(url)
}

fn is_web(url: &Url) -> bool {
    matches!(url.scheme(), "http" | "https") && url.host().is_some()
}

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
    /// Whether the server refused the session token the request carried, or found none: then every
    /// request of the person's would fail, and they must sign in again.
    pub fn refuses_credential(&self) -> bool {
        matches!(self, ApiFailure::Refused { status: 401, .. })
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
        read_answer(self.send(Method::Post, SOCKET_TICKET_PATH, None).await?)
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

    fn file() -> Value {
        json!({ "server": "https://svc.example.com", "issuer": "https://id.example.com", "client_id": "app_example" })
    }

    fn read(file: &Value) -> Result<Config, Unusable> {
        Config::read(&file.to_string())
    }

    fn answer(status: u16, body: &str) -> http::Answer {
        http::Answer { status, body: body.to_owned() }
    }

    #[test]
    fn the_settings_name_the_server_the_issuer_and_the_client() {
        let config = read(&file()).unwrap();
        assert_eq!(config.server.as_str(), "https://svc.example.com/");
        assert_eq!(config.issuer, "https://id.example.com");
        assert_eq!(config.client_id, "app_example");
        let mut local = file();
        local["server"] = json!("http://127.0.0.1:8180");
        assert_eq!(read(&local).unwrap().server.as_str(), "http://127.0.0.1:8180/");
    }

    // A path, a query or a scheme other than http would send the page's requests somewhere the
    // server does not answer.
    #[test]
    fn a_server_address_that_is_no_origin_is_refused() {
        for address in [
            "https://svc.example.com/api",
            "https://svc.example.com/?x=1",
            "wss://svc.example.com",
            "svc.example.com",
            "",
        ] {
            let mut file = file();
            file["server"] = json!(address);
            assert_eq!(read(&file), Err(Unusable::NotAnOrigin(address.to_owned())), "{address}");
        }
    }

    #[test]
    fn an_issuer_that_is_no_web_address_or_a_blank_client_or_an_unknown_setting_is_refused() {
        for issuer in ["id.example.com", "ftp://id.example.com", "https://id.example.com/?tenant=1"] {
            let mut file = file();
            file["issuer"] = json!(issuer);
            assert_eq!(read(&file), Err(Unusable::NotAnIssuer(issuer.to_owned())), "{issuer}");
        }
        let mut blank = file();
        blank["client_id"] = json!(" ");
        assert_eq!(read(&blank), Err(Unusable::NoClientId));
        let mut misspelt = file();
        misspelt["servers"] = json!("https://svc.example.com");
        assert!(matches!(read(&misspelt), Err(Unusable::NotSettings(_))));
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
        assert!(!read_done(answer(404, r#"{"code":"not_found","message":"No such code."}"#))
            .unwrap_err()
            .refuses_credential());
    }
}
