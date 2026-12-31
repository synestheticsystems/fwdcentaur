//! Where this copy of the cloud page finds its server and the identity provider people sign in
//! with. One build serves the hosted page and a run on a developer's computer; what tells them
//! apart is `/config.json`, which the server serves beside the page and the page reads when it
//! starts:
//!
//! ```json
//! { "server": "https://svc.example.com", "issuer": "https://id.example.com", "client_id": "app_example" }
//! ```

use crate::http::{self, Method};
use serde::Deserialize;
use url::Url;

/// Where the file is, beside the page.
const CONFIG_PATH: &str = "/config.json";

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
}
