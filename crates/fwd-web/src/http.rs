//! How the cloud page sends an HTTP request: the browser's `fetch`, to its own origin, the server
//! or the identity provider. A request that gets any answer comes back as its status and body, for
//! the caller to read; one that gets none is [`Unreachable`].

use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;
use web_sys::{Headers, Request, RequestCache, RequestInit, Response};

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
pub struct Answer {
    pub status: u16,
    pub body: String,
}

/// Why a request got no answer, in the browser's words: the network failed, the address did not
/// resolve, or the browser withheld the answer because the other origin does not allow this one
/// to read it.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct Unreachable(pub String);

/// Sends a request to `url` and waits for the whole answer. A `bearer` goes in the
/// `Authorization` header. Nothing is answered from the browser's cache, because every request
/// the page makes asks after something that changes.
pub async fn send(
    method: Method,
    url: &str,
    bearer: Option<&str>,
    body: Option<Body<'_>>,
) -> Result<Answer, Unreachable> {
    let window =
        web_sys::window().ok_or_else(|| Unreachable("this page has no window to send requests from".to_owned()))?;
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
    let request = Request::new_with_str_and_init(url, &init).map_err(described)?;
    let response: Response =
        JsFuture::from(window.fetch_with_request(&request))
            .await
            .map_err(described)?
            .dyn_into()
            .map_err(|_| Unreachable("the browser's fetch gave something other than a response".to_owned()))?;
    let text = JsFuture::from(response.text().map_err(described)?).await.map_err(described)?;
    let body = text
        .as_string()
        .ok_or_else(|| Unreachable("the browser read the answer's body as something other than text".to_owned()))?;
    Ok(Answer { status: response.status(), body })
}

/// The browser's account of a failure, which is a JavaScript error or a string.
fn described(error: wasm_bindgen::JsValue) -> Unreachable {
    let text = match error.dyn_ref::<js_sys::Error>() {
        Some(error) => String::from(error.message()),
        None => error.as_string().unwrap_or_else(|| format!("{error:?}")),
    };
    Unreachable(text)
}
