//! Signing a person in to the cloud server: OpenID Connect's authorization code flow with PKCE, run
//! in the browser as a public client with no secret, against the identity provider `/config.json`
//! names; then the ID token goes to the server, which checks it and answers with a session of its
//! own.
//!
//! [`begin`] makes the one-time material, keeps it in the tab and sends the browser to the
//! provider. The provider sends it back to [`CALLBACK_PATH`], a page of this app, where [`finish`]
//! checks the state, trades the code for the ID token at the provider's token endpoint, and hands
//! the token and its nonce to the server. [`PersonSession`] keeps the session the server answers
//! with until it expires or the person signs out.

mod attempt;
mod person_session;
mod provider;

use crate::cloud_api::{self, ApiFailure, Config};
use attempt::Attempt;
pub use attempt::AttemptFailure;
pub use person_session::{NoStorage, PersonSession};
pub use provider::ProviderFailure;
use provider::{read_callback, Endpoints};

/// The page the provider sends the browser back to, which the provider allows as a redirect of the
/// web app's client, on the cloud origin and on `127.0.0.1` for a run on this computer.
pub const CALLBACK_PATH: &str = "/auth/callback";

/// Why the person is not signed in.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SignInFailure {
    #[error(transparent)]
    Attempt(#[from] AttemptFailure),
    #[error(transparent)]
    Provider(#[from] ProviderFailure),
    #[error("This answer from the identity provider is not for the sign-in this tab started. Sign in again.")]
    OtherState,
    #[error("The server did not start a session: {0}")]
    Server(#[from] ApiFailure),
    #[error(transparent)]
    NotKept(#[from] NoStorage),
    #[error("This page cannot tell its own address, which the sign-in returns to.")]
    NoOrigin,
    #[error("The browser would not go to the sign-in page at {0}.")]
    NotSent(String),
}

/// Sends the browser to the provider to sign the person in, to come back to `return_to`, a path of
/// this app with its query and fragment. Once this succeeds the browser is leaving the page.
pub async fn begin(config: &Config, return_to: String) -> Result<(), SignInFailure> {
    let endpoints = Endpoints::discover(&config.issuer).await?;
    let attempt = Attempt::new(return_to)?;
    attempt.stash()?;
    let address = endpoints.authorization_address(&config.client_id, &redirect_uri()?, &attempt);
    let location = web_sys::window().ok_or(SignInFailure::NoOrigin)?.location();
    location.assign(address.as_str()).map_err(|_| SignInFailure::NotSent(address.origin().ascii_serialization()))
}

/// Whether this tab has a sign-in under way, for [`finish`] to finish: one that [`begin`] started,
/// and that no answer from the provider has spent.
pub fn is_under_way() -> bool {
    Attempt::is_kept()
}

/// Finishes the sign-in that the provider answered with `query`, the query of the callback page's
/// address, and keeps the session: the person's session, and the path to return to.
pub async fn finish(config: &Config, query: &str) -> Result<(PersonSession, String), SignInFailure> {
    // The attempt is taken first, so that it is spent whatever the answer, and the provider's own
    // reason for a refusal is told before the lack of an attempt.
    let attempt = Attempt::take();
    let callback = read_callback(query)?;
    let attempt = attempt?;
    if callback.state != attempt.state {
        return Err(SignInFailure::OtherState);
    }
    let endpoints = Endpoints::discover(&config.issuer).await?;
    let id_token = endpoints.id_token(&callback.code, &config.client_id, &redirect_uri()?, &attempt).await?;
    let session = cloud_api::start_session(&config.server, &id_token, &attempt.nonce).await?;
    session.save()?;
    Ok((session, attempt.return_to))
}

/// This page's origin followed by [`CALLBACK_PATH`]: the redirect URI that the authorization request
/// names, and the token request repeats.
fn redirect_uri() -> Result<String, SignInFailure> {
    let origin = web_sys::window().and_then(|window| window.location().origin().ok()).ok_or(SignInFailure::NoOrigin)?;
    Ok(format!("{origin}{CALLBACK_PATH}"))
}
