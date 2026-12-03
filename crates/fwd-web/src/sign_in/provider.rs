//! What the page asks the identity provider, as OpenID Connect sets it out, and how it reads the
//! answers: the discovery document that names the provider's endpoints, the authorization
//! request the browser is sent with, the answer the browser brings back, and the token request
//! that trades the code for an ID token.

use serde::Deserialize;
use url::Url;

use super::Attempt;
use crate::http::{self, Body, Method};

/// What the page asks the provider to tell of the person: the ID token itself (`openid`), and
/// the name (`profile`) and email address (`email`) that the server passes back for the page to
/// show.
const OIDC_SCOPES: &str = "openid profile email";

/// The provider's endpoints that a sign-in uses, from its discovery document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoints {
    pub authorization: Url,
    pub token: Url,
}

/// What the provider said instead of signing the person in, or why its answer could not be
/// used.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ProviderFailure {
    #[error("Could not reach the identity provider at {address}: {reason}")]
    Unreachable { address: String, reason: http::Unreachable },
    #[error("The identity provider's discovery document at {address} cannot be used: {reason}")]
    Undiscoverable { address: String, reason: String },
    #[error("The identity provider at {expected} calls itself {stated}, so the page does not sign in with it.")]
    OtherIssuer { expected: String, stated: String },
    #[error("The identity provider did not sign you in: {0}")]
    Refused(String),
    #[error("The identity provider sent the browser back with neither a code nor a reason.")]
    NoCode,
    #[error("The identity provider would not trade the sign-in for an ID token (status {status}): {reason}")]
    NoToken { status: u16, reason: String },
}

#[derive(Deserialize)]
struct DiscoveryDocument {
    issuer: String,
    authorization_endpoint: String,
    token_endpoint: String,
}

impl Endpoints {
    /// Reads the discovery document of the provider whose issuer is `issuer`.
    pub async fn discover(issuer: &str) -> Result<Endpoints, ProviderFailure> {
        let address = discovery_address(issuer);
        let answer = http::send(Method::Get, &address, None, None)
            .await
            .map_err(|reason| ProviderFailure::Unreachable { address: address.clone(), reason })?;
        if answer.status != 200 {
            return Err(ProviderFailure::Undiscoverable {
                address,
                reason: format!("it answered with status {}", answer.status),
            });
        }
        Endpoints::read(issuer, &answer.body).map_err(|reason| match reason {
            Undiscoverable::OtherIssuer(stated) => ProviderFailure::OtherIssuer { expected: issuer.to_owned(), stated },
            Undiscoverable::Unreadable(reason) => ProviderFailure::Undiscoverable { address, reason },
        })
    }

    /// Reads a discovery document, which must state `issuer` as its issuer exactly (OpenID
    /// Connect Discovery, section 4.3): a document that names another would hand the page
    /// another provider's endpoints.
    fn read(issuer: &str, document: &str) -> Result<Endpoints, Undiscoverable> {
        let document: DiscoveryDocument =
            serde_json::from_str(document).map_err(|error| Undiscoverable::Unreadable(error.to_string()))?;
        if document.issuer != issuer {
            return Err(Undiscoverable::OtherIssuer(document.issuer));
        }
        let endpoint = |text: &str| {
            Url::parse(text)
                .ok()
                .filter(|url| matches!(url.scheme(), "http" | "https"))
                .ok_or_else(|| Undiscoverable::Unreadable(format!("its endpoint {text:?} is no web address")))
        };
        Ok(Endpoints {
            authorization: endpoint(&document.authorization_endpoint)?,
            token: endpoint(&document.token_endpoint)?,
        })
    }

    /// Where the browser goes to sign the person in: the authorization endpoint, asked for a
    /// code (`response_type=code`) with the attempt's state, nonce and S256 challenge.
    pub fn authorization_address(&self, client_id: &str, redirect_uri: &str, attempt: &Attempt) -> Url {
        let mut address = self.authorization.clone();
        address
            .query_pairs_mut()
            .append_pair("response_type", "code")
            .append_pair("client_id", client_id)
            .append_pair("redirect_uri", redirect_uri)
            .append_pair("scope", OIDC_SCOPES)
            .append_pair("state", &attempt.state)
            .append_pair("nonce", &attempt.nonce)
            .append_pair("code_challenge", &attempt.challenge())
            .append_pair("code_challenge_method", "S256");
        address
    }

    /// Trades the code for the ID token at the token endpoint, as a public client: with the
    /// attempt's verifier, and no secret.
    pub async fn id_token(
        &self,
        code: &str,
        client_id: &str,
        redirect_uri: &str,
        attempt: &Attempt,
    ) -> Result<String, ProviderFailure> {
        let body = token_request(code, client_id, redirect_uri, attempt);
        let answer = http::send(
            Method::Post,
            self.token.as_str(),
            None,
            Some(Body { content_type: "application/x-www-form-urlencoded", text: &body }),
        )
        .await
        .map_err(|reason| ProviderFailure::Unreachable { address: self.token.to_string(), reason })?;
        read_token_answer(answer.status, &answer.body)
    }
}

/// Why a discovery document was not used.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Undiscoverable {
    Unreadable(String),
    /// The issuer the document states.
    OtherIssuer(String),
}

/// The provider's discovery document: its issuer, without a trailing slash, followed by
/// `/.well-known/openid-configuration`.
fn discovery_address(issuer: &str) -> String {
    format!("{}/.well-known/openid-configuration", issuer.trim_end_matches('/'))
}

/// What the provider sent the browser back with, read from the callback's query.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Callback {
    pub code: String,
    pub state: String,
}

/// Reads the query of the address the provider sent the browser back to: a code and the
/// state, or an error with its description (RFC 6749, section 4.1.2).
pub fn read_callback(query: &str) -> Result<Callback, ProviderFailure> {
    let field = |name: &str| {
        url::form_urlencoded::parse(query.trim_start_matches('?').as_bytes())
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.into_owned())
    };
    if let Some(error) = field("error") {
        let reason = match field("error_description").filter(|description| !description.is_empty()) {
            Some(description) => format!("{description} ({error})"),
            None => error,
        };
        return Err(ProviderFailure::Refused(reason));
    }
    match (field("code"), field("state")) {
        (Some(code), Some(state)) if !code.is_empty() => Ok(Callback { code, state }),
        _ => Err(ProviderFailure::NoCode),
    }
}

/// The form a public client posts to the token endpoint (RFC 6749, section 4.1.3, with RFC
/// 7636's verifier). The redirect URI must be the one the authorization request named.
fn token_request(code: &str, client_id: &str, redirect_uri: &str, attempt: &Attempt) -> String {
    url::form_urlencoded::Serializer::new(String::new())
        .append_pair("grant_type", "authorization_code")
        .append_pair("code", code)
        .append_pair("redirect_uri", redirect_uri)
        .append_pair("client_id", client_id)
        .append_pair("code_verifier", &attempt.verifier)
        .finish()
}

#[derive(Deserialize)]
struct TokenAnswer {
    id_token: String,
}

/// An error answer's fields (RFC 6749, section 5.2).
#[derive(Deserialize)]
struct TokenError {
    error: String,
    error_description: Option<String>,
}

fn read_token_answer(status: u16, body: &str) -> Result<String, ProviderFailure> {
    if status == 200 {
        let answer: TokenAnswer = serde_json::from_str(body).map_err(|error| ProviderFailure::NoToken {
            status,
            reason: format!("its answer carries no ID token: {error}"),
        })?;
        return Ok(answer.id_token);
    }
    let reason = match serde_json::from_str::<TokenError>(body) {
        Ok(TokenError { error, error_description: Some(description) }) => format!("{description} ({error})"),
        Ok(TokenError { error, error_description: None }) => error,
        Err(_) => "its answer gives no reason".to_owned(),
    };
    Err(ProviderFailure::NoToken { status, reason })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn attempt() -> Attempt {
        Attempt {
            verifier: "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk".to_owned(),
            state: "c3RhdGUtMDAwMDAwMDAwMA".to_owned(),
            nonce: "bm9uY2UtMDAwMDAwMDAwMA".to_owned(),
            return_to: "/".to_owned(),
        }
    }

    fn endpoints() -> Endpoints {
        Endpoints {
            authorization: Url::parse("https://id.example.com/oidc/authorize").unwrap(),
            token: Url::parse("https://id.example.com/oidc/token").unwrap(),
        }
    }

    fn document(issuer: &str) -> String {
        json!({
            "issuer": issuer,
            "authorization_endpoint": "https://id.example.com/oidc/authorize",
            "token_endpoint": "https://id.example.com/oidc/token",
            "jwks_uri": "https://id.example.com/oidc/jwks",
        })
        .to_string()
    }

    #[test]
    fn the_discovery_document_is_at_the_issuers_well_known_path() {
        for issuer in ["https://id.example.com", "https://id.example.com/"] {
            assert_eq!(
                discovery_address(issuer),
                "https://id.example.com/.well-known/openid-configuration",
                "{issuer}"
            );
        }
    }

    #[test]
    fn a_discovery_document_gives_the_endpoints_of_the_issuer_it_names() {
        assert_eq!(Endpoints::read("https://id.example.com", &document("https://id.example.com")), Ok(endpoints()));
    }

    // A document that names another issuer, even one written differently, would hand the page
    // another provider's endpoints.
    #[test]
    fn a_discovery_document_that_names_another_issuer_is_refused() {
        for stated in ["https://evil.example", "https://id.example.com/"] {
            assert_eq!(
                Endpoints::read("https://id.example.com", &document(stated)),
                Err(Undiscoverable::OtherIssuer(stated.to_owned()))
            );
        }
    }

    #[test]
    fn a_discovery_document_without_an_endpoint_or_with_one_that_is_no_web_address_is_refused() {
        let mut elsewhere = serde_json::from_str::<serde_json::Value>(&document("https://id.example.com")).unwrap();
        elsewhere["token_endpoint"] = json!("javascript:alert(1)");
        let mut missing = elsewhere.clone();
        missing.as_object_mut().unwrap().remove("token_endpoint");
        for document in [elsewhere, missing] {
            assert!(
                matches!(
                    Endpoints::read("https://id.example.com", &document.to_string()),
                    Err(Undiscoverable::Unreadable(_))
                ),
                "{document}"
            );
        }
    }

    #[test]
    fn the_authorization_request_asks_for_a_code_with_the_attempts_values() {
        let address =
            endpoints().authorization_address("app_example", "https://web.example.com/auth/callback", &attempt());
        assert_eq!(address.origin().ascii_serialization(), "https://id.example.com");
        assert_eq!(address.path(), "/oidc/authorize");
        let pairs: Vec<(String, String)> = address.query_pairs().into_owned().collect();
        let expected = [
            ("response_type", "code"),
            ("client_id", "app_example"),
            ("redirect_uri", "https://web.example.com/auth/callback"),
            ("scope", "openid profile email"),
            ("state", "c3RhdGUtMDAwMDAwMDAwMA"),
            ("nonce", "bm9uY2UtMDAwMDAwMDAwMA"),
            ("code_challenge", "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"),
            ("code_challenge_method", "S256"),
        ];
        assert_eq!(pairs, expected.map(|(key, value)| (key.to_owned(), value.to_owned())));
        assert!(address.as_str().contains("redirect_uri=https%3A%2F%2Fweb.example.com%2Fauth%2Fcallback"), "{address}");
    }

    #[test]
    fn a_callback_with_a_code_gives_the_code_and_the_state() {
        let callback = read_callback("?code=SplxlOBeZQQYbYS6WxSbIA&state=c3RhdGU%2B").unwrap();
        assert_eq!(callback, Callback { code: "SplxlOBeZQQYbYS6WxSbIA".to_owned(), state: "c3RhdGU+".to_owned() });
    }

    #[test]
    fn a_callback_with_an_error_says_why_in_the_providers_words() {
        let refused = read_callback("?error=access_denied&error_description=The+person+declined&state=s");
        assert_eq!(refused, Err(ProviderFailure::Refused("The person declined (access_denied)".to_owned())));
        assert_eq!(read_callback("error=invalid_scope"), Err(ProviderFailure::Refused("invalid_scope".to_owned())));
    }

    #[test]
    fn a_callback_without_a_code_or_a_state_is_refused() {
        for query in ["", "?state=s", "?code=c", "?code=&state=s"] {
            assert_eq!(read_callback(query), Err(ProviderFailure::NoCode), "{query}");
        }
    }

    #[test]
    fn the_token_request_carries_the_code_the_verifier_and_no_secret() {
        let body = token_request("Splx/lOB", "app_example", "https://web.example.com/auth/callback", &attempt());
        assert_eq!(
            body,
            "grant_type=authorization_code&code=Splx%2FlOB&redirect_uri=https%3A%2F%2Fweb.example.com%2Fauth%2Fcallback\
             &client_id=app_example&code_verifier=dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"
        );
    }

    #[test]
    fn a_token_answer_gives_its_id_token_and_a_refusal_its_reason() {
        let answer = json!({ "access_token": "a", "id_token": "eyJ.eyJ.c2ln", "token_type": "Bearer" }).to_string();
        assert_eq!(read_token_answer(200, &answer), Ok("eyJ.eyJ.c2ln".to_owned()));

        let refusal = json!({ "error": "invalid_grant", "error_description": "The code has expired" }).to_string();
        let reason = "The code has expired (invalid_grant)".to_owned();
        assert_eq!(read_token_answer(400, &refusal), Err(ProviderFailure::NoToken { status: 400, reason }));

        assert!(matches!(read_token_answer(200, "{}"), Err(ProviderFailure::NoToken { status: 200, .. })));
        let reason = "its answer gives no reason".to_owned();
        assert_eq!(read_token_answer(502, "<html>"), Err(ProviderFailure::NoToken { status: 502, reason }));
    }
}
