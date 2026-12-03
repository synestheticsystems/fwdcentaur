//! Pairing, so that a hosted wallboard shows a person's project without anyone typing on the display:
//! the display asks the server for a code (RFC 8628's device authorization), shows it as a QR code of
//! the address that approves it, in letters, and with its countdown, and asks for its token at the
//! interval the server gave until the person approves it from their own signed-in browser. A code that
//! is denied or expires is replaced by a new one. The token and the project it reads are kept in local
//! storage, so that a reloaded or restarted display shows the project again without pairing.

use leptos::prelude::*;
use serde::Deserialize;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;

const TOKEN: &str = "fwd.wallboard.token";
const PROJECT: &str = "fwd.wallboard.project";
/// The client the server knows every wallboard as.
const CLIENT_ID: &str = "fwd-wallboard";
const DEVICE_CODE_GRANT: &str = "urn:ietf:params:oauth:grant-type:device_code";
/// What RFC 8628 (section 3.5) has a `slow_down` answer add to the interval, for every later poll.
const SLOW_DOWN_SECONDS: u32 = 5;
/// How long the display waits to ask again for a code the server could not give.
const RETRY_MS: i32 = 5_000;

/// The project a paired display shows, and the token it reads it with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pairing {
    pub token: String,
    pub project: String,
}

impl Pairing {
    /// The pairing this display keeps, when it keeps both its parts.
    pub fn kept() -> Option<Self> {
        let storage = local_storage().ok()?;
        let read = |key| storage.get_item(key).ok().flatten().filter(|value: &String| !value.is_empty());
        Some(Self { token: read(TOKEN)?, project: read(PROJECT)? })
    }

    fn keep(&self) -> Result<(), String> {
        let storage = local_storage()?;
        let refused = |e: JsValue| format!("This browser would not keep the wallboard's pairing: {e:?}");
        storage.set_item(TOKEN, &self.token).map_err(refused)?;
        storage.set_item(PROJECT, &self.project).map_err(refused)
    }

    /// Forgets the kept pairing, so that the next load pairs again: for a token the server refused.
    pub fn forget() {
        if let Ok(storage) = local_storage() {
            let _ = storage.remove_item(TOKEN);
            let _ = storage.remove_item(PROJECT);
        }
    }
}

fn local_storage() -> Result<web_sys::Storage, String> {
    web_sys::window()
        .and_then(|w| w.local_storage().ok().flatten())
        .ok_or_else(|| "This browser gives the wallboard no local storage to keep its pairing in".to_string())
}

/// The server's answer to a request for a code (RFC 8628, section 3.2).
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
struct DeviceAuthorization {
    device_code: String,
    user_code: String,
    verification_uri: String,
    verification_uri_complete: String,
    expires_in: u32,
    interval: u32,
}

/// What one poll for the token found (RFC 8628, section 3.5).
#[derive(Debug, PartialEq, Eq)]
enum Poll {
    Approved(Pairing),
    Pending,
    SlowDown,
    Denied,
    Expired,
}

/// What the answer to a poll, its HTTP status and body, means. An answer the device flow does not
/// give is an error, and so is a body that cannot be read; neither ever repeats the body, which can
/// hold the token.
fn read_poll(status: u16, body: &str) -> Result<Poll, String> {
    #[derive(Deserialize)]
    struct Approved {
        access_token: String,
        project: String,
    }
    #[derive(Deserialize)]
    struct Refused {
        error: String,
    }
    if status == 200 {
        let approved: Approved =
            serde_json::from_str(body).map_err(|_| "The server's token answer could not be read".to_string())?;
        return Ok(Poll::Approved(Pairing { token: approved.access_token, project: approved.project }));
    }
    let unexpected = || format!("The server answered the wallboard's poll with HTTP {status}");
    let refused: Refused = serde_json::from_str(body).map_err(|_| unexpected())?;
    match (status, refused.error.as_str()) {
        (400, "authorization_pending") => Ok(Poll::Pending),
        (400, "slow_down") => Ok(Poll::SlowDown),
        (400, "access_denied") => Ok(Poll::Denied),
        // A code the server no longer holds (RFC 6749's `invalid_grant`), such as one whose token was
        // already given, has ended as surely as one that expired.
        (400, "expired_token" | "invalid_grant") => Ok(Poll::Expired),
        _ => Err(unexpected()),
    }
}

/// The address that approves a code, as the QR code a phone's camera opens: dark modules on white with
/// the quiet zone around them, which every reader expects, whatever the wallboard's theme.
fn qr_svg(address: &str) -> Result<String, String> {
    let code = qrcode::QrCode::new(address.as_bytes())
        .map_err(|e| format!("The pairing address cannot be drawn as a QR code: {e}"))?;
    Ok(code.render::<qrcode::render::svg::Color>().quiet_zone(true).build())
}

/// The code on the screen while the display pairs.
#[derive(Clone, Debug, PartialEq)]
struct Shown {
    user_code: String,
    verification_uri: String,
    qr: String,
}

/// What the pairing screen draws: the code it shows, none while it has none, and the whole seconds left
/// before that code expires, updated each second.
#[derive(Clone, Copy)]
pub struct Screen {
    shown: RwSignal<Option<Shown>>,
    remaining: RwSignal<u32>,
}

impl Default for Screen {
    fn default() -> Self {
        Self { shown: RwSignal::new(None), remaining: RwSignal::new(0) }
    }
}

impl Screen {
    /// Whether the screen shows a code now (tracked).
    pub fn showing(&self) -> bool {
        self.shown.with(Option::is_some)
    }
}

/// Pairs the display: shows codes on `screen` until a person approves one, then keeps the pairing and
/// returns it. While the server cannot be reached, `trouble` says so and the display keeps trying.
pub async fn pair(server: &str, screen: Screen, trouble: RwSignal<Option<String>>) -> Result<Pairing, String> {
    loop {
        let authorization = match authorize(server).await {
            Ok(authorization) => authorization,
            Err(why) => {
                screen.shown.set(None);
                trouble.set(Some(why));
                crate::session::sleep_ms(RETRY_MS).await;
                continue;
            }
        };
        trouble.set(None);
        if let Some(pairing) = await_approval(server, &authorization, screen, trouble).await? {
            screen.shown.set(None);
            pairing.keep()?;
            return Ok(pairing);
        }
    }
}

/// Shows the code and polls for its token until the person approves it, which gives the pairing, or
/// denies it or lets it expire, which gives none.
async fn await_approval(
    server: &str,
    authorization: &DeviceAuthorization,
    screen: Screen,
    trouble: RwSignal<Option<String>>,
) -> Result<Option<Pairing>, String> {
    screen.shown.set(Some(Shown {
        user_code: authorization.user_code.clone(),
        verification_uri: authorization.verification_uri.clone(),
        qr: qr_svg(&authorization.verification_uri_complete)?,
    }));
    let started = js_sys::Date::now();
    let expires = started + f64::from(authorization.expires_in) * 1000.0;
    let mut interval = authorization.interval;
    let mut next_poll = started + f64::from(interval) * 1000.0;
    loop {
        let now = js_sys::Date::now();
        if now >= expires {
            return Ok(None);
        }
        screen.remaining.set(((expires - now) / 1000.0).ceil() as u32);
        if now >= next_poll {
            match poll(server, &authorization.device_code).await {
                Ok(Poll::Approved(pairing)) => return Ok(Some(pairing)),
                Ok(Poll::Pending) => trouble.set(None),
                Ok(Poll::SlowDown) => interval += SLOW_DOWN_SECONDS,
                Ok(Poll::Denied | Poll::Expired) => return Ok(None),
                // The code stays valid while the server is out of reach, so the display keeps
                // showing it and polls again at the interval.
                Err(why) => trouble.set(Some(why)),
            }
            next_poll = js_sys::Date::now() + f64::from(interval) * 1000.0;
        }
        crate::session::sleep_ms(1_000).await;
    }
}

async fn authorize(server: &str) -> Result<DeviceAuthorization, String> {
    let form = web_sys::UrlSearchParams::new().map_err(|_| "The browser could not build the request")?;
    form.append("client_id", CLIENT_ID);
    let (status, body) = post(&format!("{server}/api/device/authorize"), &form).await?;
    if status != 200 {
        return Err(format!("The server would not give the wallboard a pairing code (HTTP {status})"));
    }
    serde_json::from_str(&body).map_err(|e| format!("The server's pairing code could not be read: {e}"))
}

async fn poll(server: &str, device_code: &str) -> Result<Poll, String> {
    let form = web_sys::UrlSearchParams::new().map_err(|_| "The browser could not build the request")?;
    form.append("grant_type", DEVICE_CODE_GRANT);
    form.append("device_code", device_code);
    form.append("client_id", CLIENT_ID);
    let (status, body) = post(&format!("{server}/api/device/token"), &form).await?;
    read_poll(status, &body)
}

/// `POST url` with `form` as its form-encoded body, and the answer's status and body.
async fn post(url: &str, form: &web_sys::UrlSearchParams) -> Result<(u16, String), String> {
    let unreachable = || "The wallboard cannot reach the server".to_string();
    let init = web_sys::RequestInit::new();
    init.set_method("POST");
    init.set_body(form);
    let window = web_sys::window().ok_or_else(unreachable)?;
    let response: web_sys::Response = JsFuture::from(window.fetch_with_str_and_init(url, &init))
        .await
        .map_err(|_| unreachable())?
        .dyn_into()
        .map_err(|_| unreachable())?;
    let body = JsFuture::from(response.text().map_err(|_| unreachable())?)
        .await
        .ok()
        .and_then(|text| text.as_string())
        .ok_or_else(|| format!("The server's answer (HTTP {}) could not be read", response.status()))?;
    Ok((response.status(), body))
}

/// The pairing screen: the QR code of the address that approves the code, the code in large letters
/// (and in `data-user-code`, which a script reads over the browser's debugging port without decoding
/// the QR code), the address to type instead, and the time left.
#[component]
pub fn PairingScreen(screen: Screen, trouble: RwSignal<Option<String>>) -> impl IntoView {
    move || {
        screen.shown.get().map(|shown| {
            let attribute = shown.user_code.clone();
            view! {
                <section class="wallboard-pairing" data-user-code=attribute>
                    <div class="wallboard-pairing-qr" inner_html=shown.qr></div>
                    <div class="wallboard-pairing-text">
                        <p class="wallboard-pairing-lead">"To show your project here, scan the code or visit"</p>
                        <p class="wallboard-pairing-address">{shown.verification_uri}</p>
                        <p class="wallboard-pairing-lead">"and enter"</p>
                        <p class="wallboard-pairing-code">{shown.user_code}</p>
                        <p class="wallboard-pairing-countdown">
                            {move || format!("This code expires in {}", countdown(screen.remaining.get()))}
                        </p>
                        <p class="wallboard-pairing-trouble">{move || trouble.get()}</p>
                    </div>
                </section>
            }
        })
    }
}

/// Seconds as minutes and seconds, `9:05`.
fn countdown(seconds: u32) -> String {
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_answer_of_the_device_flow_reads_as_what_it_means_and_any_other_is_an_error() {
        let approved = r#"{"access_token":"a.b.c","token_type":"Bearer","expires_in":2592000,"project":"p-1"}"#;
        assert_eq!(
            read_poll(200, approved),
            Ok(Poll::Approved(Pairing { token: "a.b.c".into(), project: "p-1".into() }))
        );
        let refused = |error: &str| format!(r#"{{"error":"{error}","error_description":"…"}}"#);
        assert_eq!(read_poll(400, &refused("authorization_pending")), Ok(Poll::Pending));
        assert_eq!(read_poll(400, &refused("slow_down")), Ok(Poll::SlowDown));
        assert_eq!(read_poll(400, &refused("access_denied")), Ok(Poll::Denied));
        assert_eq!(read_poll(400, &refused("expired_token")), Ok(Poll::Expired));
        assert_eq!(read_poll(400, &refused("invalid_grant")), Ok(Poll::Expired));
        assert!(read_poll(400, &refused("invalid_client")).is_err());
        assert!(read_poll(500, &refused("authorization_pending")).is_err(), "only a 400 carries the flow's refusals");
        assert!(read_poll(502, "<html>bad gateway</html>").is_err());
        assert!(read_poll(200, r#"{"token_type":"Bearer"}"#).is_err(), "an approval names its token and project");
    }

    #[test]
    fn an_unreadable_approval_never_repeats_its_body() {
        let body = r#"{"access_token":"secret-token"}"#;
        assert!(!read_poll(200, body).unwrap_err().contains("secret-token"));
        assert!(!read_poll(401, body).unwrap_err().contains("secret-token"));
    }

    #[test]
    fn the_qr_code_is_an_svg_with_a_view_box_so_that_the_page_can_scale_it() {
        let svg = qr_svg("https://cloud.example.com/pair?code=BCDF-GHJK").unwrap();
        assert!(svg.contains("<svg") && svg.contains("viewBox="), "{svg}");
    }

    #[test]
    fn the_countdown_shows_minutes_and_two_digit_seconds() {
        assert_eq!(countdown(600), "10:00");
        assert_eq!(countdown(545), "9:05");
        assert_eq!(countdown(0), "0:00");
    }
}
