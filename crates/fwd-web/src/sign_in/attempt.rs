//! One sign-in's one-time material: made when the person asks to sign in, kept in the tab's session
//! storage while the browser is away at the identity provider, and spent once when the provider
//! sends it back, whether the sign-in then succeeds or not.

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Where the attempt is kept: the tab's session storage, which outlives the trip to the provider
/// and is gone with the tab.
const STASH_KEY: &str = "fwd.sign_in";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attempt {
    /// PKCE's code verifier (RFC 7636): the provider gets its challenge with the authorization
    /// request and the verifier itself with the token request, so that only the tab that started a
    /// sign-in can trade its code for a token.
    pub verifier: String,
    /// Goes to the provider and comes back with the code, so that the tab takes no code it did not
    /// ask for.
    pub state: String,
    /// Goes to the provider, which puts it in the ID token; the server checks it there, so that a
    /// token is good for this sign-in only.
    pub nonce: String,
    /// The page to return to once signed in: its path, query and fragment.
    pub return_to: String,
}

/// Why an attempt could not be made, kept or found.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AttemptFailure {
    #[error("This browser gave the page no random numbers to sign in with: {0}")]
    NoRandomness(String),
    #[error("This browser would not let the page keep the sign-in under way (session storage is off or full).")]
    NoStorage,
    #[error("This tab has no sign-in under way, so it cannot finish one. Sign in again.")]
    NoneUnderWay,
    #[error("The sign-in this tab kept cannot be read back. Sign in again.")]
    Unreadable,
}

impl Attempt {
    /// A new attempt, with a verifier of 32 random bytes, which as base64url is 43 characters, the
    /// length RFC 7636 recommends, and a state and a nonce of 16 random bytes each.
    pub fn new(return_to: String) -> Result<Attempt, AttemptFailure> {
        Ok(Attempt { verifier: random_text(32)?, state: random_text(16)?, nonce: random_text(16)?, return_to })
    }

    /// The verifier's S256 challenge: the SHA-256 of its text, as base64url without padding.
    pub fn challenge(&self) -> String {
        URL_SAFE_NO_PAD.encode(Sha256::digest(self.verifier.as_bytes()))
    }

    /// Keeps the attempt for the page the provider sends the browser back to.
    pub fn stash(&self) -> Result<(), AttemptFailure> {
        let text = serde_json::to_string(self).expect("an attempt of four strings writes as JSON");
        session_storage()?.set_item(STASH_KEY, &text).map_err(|_| AttemptFailure::NoStorage)
    }

    /// Whether this tab keeps an attempt, which has not yet been spent. Where the browser keeps no
    /// session storage, no attempt is kept.
    pub fn is_kept() -> bool {
        session_storage().is_ok_and(|storage| storage.get_item(STASH_KEY).is_ok_and(|kept| kept.is_some()))
    }

    /// Takes the kept attempt out of storage, so that it is spent once.
    pub fn take() -> Result<Attempt, AttemptFailure> {
        let storage = session_storage()?;
        let text =
            storage.get_item(STASH_KEY).map_err(|_| AttemptFailure::NoStorage)?.ok_or(AttemptFailure::NoneUnderWay)?;
        storage.remove_item(STASH_KEY).map_err(|_| AttemptFailure::NoStorage)?;
        serde_json::from_str(&text).map_err(|_| AttemptFailure::Unreadable)
    }
}

/// `bytes` random bytes from the browser, as base64url without padding.
fn random_text(bytes: usize) -> Result<String, AttemptFailure> {
    let mut random = vec![0; bytes];
    getrandom::getrandom(&mut random).map_err(|error| AttemptFailure::NoRandomness(error.to_string()))?;
    Ok(URL_SAFE_NO_PAD.encode(random))
}

fn session_storage() -> Result<web_sys::Storage, AttemptFailure> {
    web_sys::window().and_then(|window| window.session_storage().ok().flatten()).ok_or(AttemptFailure::NoStorage)
}

#[cfg(test)]
mod tests {
    use super::*;

    // The example of RFC 7636, appendix B.
    #[test]
    fn a_challenge_is_the_base64url_sha256_of_the_verifier() {
        let attempt = Attempt {
            verifier: "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk".to_owned(),
            state: String::new(),
            nonce: String::new(),
            return_to: "/".to_owned(),
        };
        assert_eq!(attempt.challenge(), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
    }

    #[test]
    fn a_new_attempt_has_a_verifier_of_the_recommended_length_and_fresh_values() {
        let first = Attempt::new("/".to_owned()).unwrap();
        let second = Attempt::new("/".to_owned()).unwrap();
        assert_eq!(first.verifier.len(), 43);
        assert!(first.verifier.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_'));
        assert_eq!((first.state.len(), first.nonce.len()), (22, 22));
        assert_ne!(first.verifier, second.verifier);
        assert_ne!(first.state, second.state);
        assert_ne!(first.nonce, second.nonce);
    }
}
