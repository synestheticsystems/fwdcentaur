//! How the cloud page sends an HTTP request: the browser's `fetch`, to its own origin, the server
//! or the identity provider. A request that gets any answer comes back as its status and body, for
//! the caller to read; one that gets none, or none within [`ANSWER_LIMIT_MS`], is [`Unreachable`].

use crate::session;
use futures::future::{select, Either};
use std::future::Future;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;
use web_sys::{AbortController, Headers, Request, RequestCache, RequestInit, Response, Window};

/// How long a request waits for its whole answer. The browser itself gives up only on a connection
/// it knows to be broken, so without a limit a server that takes a request and never answers would
/// hold the page for good. Every answer the page asks for is small, and is made at once.
const ANSWER_LIMIT_MS: i32 = 20_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
}

impl Method {
    fn as_str(self) -> &'static str {
        match self {
            Method::Get => "GET",
            Method::Post => "POST",
        }
    }
}

/// A body and the media type it is sent as.
pub struct Body<'a> {
    pub content_type: &'static str,
    pub text: &'a str,
}

/// An answer of any status.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    pub status: u16,
    pub body: String,
}

/// Why a request got no answer. The server may have carried it out all the same.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Unreachable {
    /// The browser's own words: the network failed, the address did not resolve, or the browser
    /// withheld the answer because the other origin does not allow this one to read it.
    #[error("{0}")]
    Failed(String),
    #[error("no answer came within {} seconds", ANSWER_LIMIT_MS / 1000)]
    Late,
}

/// Sends a request to `url` and waits for the whole answer, at most [`ANSWER_LIMIT_MS`]. A `bearer`
/// goes in the `Authorization` header. Nothing is answered from the browser's cache, because every
/// request the page makes asks after something that changes.
pub async fn send(
    method: Method,
    url: &str,
    bearer: Option<&str>,
    body: Option<Body<'_>>,
) -> Result<Answer, Unreachable> {
    let window = web_sys::window()
        .ok_or_else(|| Unreachable::Failed("this page has no window to send requests from".to_owned()))?;
    let headers = Headers::new().map_err(described)?;
    if let Some(token) = bearer {
        headers.set("Authorization", &format!("Bearer {token}")).map_err(described)?;
    }
    let init = RequestInit::new();
    init.set_method(method.as_str());
    init.set_cache(RequestCache::NoStore);
    if let Some(Body { content_type, text }) = body {
        headers.set("Content-Type", content_type).map_err(described)?;
        init.set_body(&text.into());
    }
    init.set_headers(&headers);
    let abort = AbortController::new().map_err(described)?;
    init.set_signal(Some(&abort.signal()));
    let request = Request::new_with_str_and_init(url, &init).map_err(described)?;
    let answer = unless_late(answer_to(&window, &request), session::sleep_ms(ANSWER_LIMIT_MS)).await;
    if answer == Err(Unreachable::Late) {
        abort.abort();
    }
    answer
}

/// What `exchange` gives, unless `limit` ends first: then the exchange is given up.
async fn unless_late(
    exchange: impl Future<Output = Result<Answer, Unreachable>>,
    limit: impl Future<Output = ()>,
) -> Result<Answer, Unreachable> {
    match select(Box::pin(exchange), Box::pin(limit)).await {
        Either::Left((answer, _)) => answer,
        Either::Right(((), _)) => Err(Unreachable::Late),
    }
}

/// Sends `request`, and reads its answer to the end of the body.
async fn answer_to(window: &Window, request: &Request) -> Result<Answer, Unreachable> {
    let response: Response = JsFuture::from(window.fetch_with_request(request))
        .await
        .map_err(described)?
        .dyn_into()
        .map_err(|_| Unreachable::Failed("the browser's fetch gave something other than a response".to_owned()))?;
    answered(response.status(), text_of(&response).await)
}

/// The whole body of `response`.
async fn text_of(response: &Response) -> Result<String, Unreachable> {
    let text = JsFuture::from(response.text().map_err(described)?).await.map_err(described)?;
    text.as_string().ok_or_else(|| {
        Unreachable::Failed("the browser read the answer's body as something other than text".to_owned())
    })
}

/// The answer of `status` whose body read as `body`. What a success gives is its body, so one whose
/// body broke off is no answer. Any other status says by itself that the request was refused or
/// failed, and stands, with an empty body, when the account that came with it broke off.
fn answered(status: u16, body: Result<String, Unreachable>) -> Result<Answer, Unreachable> {
    match body {
        Err(why) if (200..300).contains(&status) => Err(why),
        body => Ok(Answer { status, body: body.unwrap_or_default() }),
    }
}

/// The browser's account of a failure, which is a JavaScript error or a string.
fn described(error: wasm_bindgen::JsValue) -> Unreachable {
    let text = match error.dyn_ref::<js_sys::Error>() {
        Some(error) => String::from(error.message()),
        None => error.as_string().unwrap_or_else(|| format!("{error:?}")),
    };
    Unreachable::Failed(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::executor::block_on;
    use std::future::{pending, ready};

    // A server that takes the connection and never answers: the browser reports nothing, and only
    // the limit ends the wait.
    #[test]
    fn a_request_that_gets_no_answer_ends_at_its_limit() {
        assert_eq!(block_on(unless_late(pending(), ready(()))), Err(Unreachable::Late));
        assert_eq!(Unreachable::Late.to_string(), "no answer came within 20 seconds");
    }

    #[test]
    fn a_request_answered_or_failed_before_its_limit_gives_what_came() {
        let answer = Answer { status: 503, body: "later".to_owned() };
        assert_eq!(block_on(unless_late(ready(Ok(answer.clone())), pending())), Ok(answer));
        let failed = Unreachable::Failed("Failed to fetch".to_owned());
        assert_eq!(block_on(unless_late(ready(Err(failed.clone())), pending())), Err(failed));
    }

    #[test]
    fn a_refusal_whose_body_broke_off_keeps_its_status_and_a_success_without_its_body_is_no_answer() {
        let broke_off = Unreachable::Failed("Failed to fetch".to_owned());
        assert_eq!(answered(401, Err(broke_off.clone())), Ok(Answer { status: 401, body: String::new() }));
        assert_eq!(answered(200, Err(broke_off.clone())), Err(broke_off));
        assert_eq!(answered(200, Ok("{}".to_owned())), Ok(Answer { status: 200, body: "{}".to_owned() }));
    }
}
