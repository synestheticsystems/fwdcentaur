//! The pairing page (`/pair`), where a signed-in person lets a wallboard show one of their projects,
//! or refuses it. A wallboard that is not paired shows a code and a QR code of this page's address
//! with the code in its query; the person checks the code with the server, picks a project and
//! answers Allow or Deny. Allow gives the wallboard a token that reads everything the person owns,
//! for thirty days, so the page says exactly that before the person answers: whoever reads a code
//! out to someone, or sends them this page's address, can have their own display approved.
//!
//! The page boots no node: it asks the server's API alone.

use crate::app::cloud::session_over;
use crate::cloud_api::{Api, ApiFailure, PendingPairing};
use crate::new_project::NEW_PROJECT_PATH;
use crate::session::HostedProject;
use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

pub const PAIR_PATH: &str = "/pair";

/// The query parameter that carries the wallboard's code, as the server writes it into the address
/// the wallboard's QR code holds.
const CODE_PARAM: &str = "code";

/// Where the pairing stands.
#[derive(Clone)]
enum Step {
    /// No code yet: the page asks for the one the wallboard shows.
    AskCode,
    /// Asking the server about `code`.
    Checking,
    /// The server knows no such code, or it has expired.
    Unknown(String),
    /// The pairing waits for the person's answer.
    Waiting {
        pending: PendingPairing,
        projects: Vec<HostedProject>,
    },
    Allowed {
        project: String,
    },
    Denied,
    Failed(String),
}

#[component]
pub fn Pair(api: Api) -> impl IntoView {
    if framed() {
        return view! {
            <div class="boot-error">
                <h1>"Pair a wallboard"</h1>
                <p>"This page pairs a wallboard only in a tab of its own, not inside another page. Open the wallboard's address in a new tab."</p>
            </div>
        }
        .into_any();
    }
    let step = RwSignal::new(Step::AskCode);
    let check = {
        let api = api.clone();
        move |code: String| {
            let api = api.clone();
            step.set(Step::Checking);
            spawn_local(async move { step.set(checked(&api, &code).await) });
        }
    };
    if let Some(code) = query_code() {
        check(code);
    }
    view! {
        <div class="boot-error">
            <h1>"Pair a wallboard"</h1>
            {move || match step.get() {
                Step::AskCode => view! { <AskCode check=check.clone()/> }.into_any(),
                Step::Checking => view! { <p>"Checking the code…"</p> }.into_any(),
                Step::Unknown(code) => view! {
                    <p>{format!("No wallboard is waiting with the code {code}. Codes last ten minutes: look at the wallboard for the code it shows now.")}</p>
                    <AskCode check=check.clone()/>
                }.into_any(),
                Step::Waiting { pending, projects } => view! { <Decide api=api.clone() pending=pending projects=projects step=step/> }.into_any(),
                Step::Allowed { project } => view! {
                    <p>{format!("Allowed. The wallboard shows {project} within a few seconds.")}</p>
                }.into_any(),
                Step::Denied => view! { <p>"Denied. That wallboard gets nothing of yours."</p> }.into_any(),
                Step::Failed(why) => view! { <p>{why}</p> }.into_any(),
            }}
        </div>
    }
    .into_any()
}

/// Whether the page shows inside another page's frame. There a site could lay its own content over
/// Allow and have the person click it unawares, approving the site's own display, so the page then
/// offers no answer at all. A window whose top cannot be read is taken as framed.
fn framed() -> bool {
    let Some(window) = web_sys::window() else { return true };
    match window.top() {
        Ok(Some(top)) => !js_sys::Object::is(&top, &window),
        Ok(None) | Err(_) => true,
    }
}

/// Where the page goes once the server has looked up `code`: the pairing that waits, with the
/// person's projects to pick from, or why there is none.
async fn checked(api: &Api, code: &str) -> Step {
    let pending = match api.pending_pairing(code).await {
        Ok(Some(pending)) => pending,
        Ok(None) => return Step::Unknown(code.to_string()),
        Err(failure) => return refused(failure, "The server could not check the code"),
    };
    match api.projects().await {
        Ok(projects) => Step::Waiting { pending, projects },
        Err(failure) => refused(failure, "The server did not list your projects"),
    }
}

/// The step a refusal leads to: signed out when the server no longer accepts the session,
/// otherwise the server's reason after `doing`.
fn refused(failure: ApiFailure, doing: &str) -> Step {
    if failure.refuses_credential() {
        session_over();
    }
    Step::Failed(format!("{doing}: {failure}"))
}

/// What the page says when Allow or Deny failed: none when the server no longer accepts the session,
/// since the person then signs in again. That is asked first, because a refusal of the session whose
/// body is not the API's own reads otherwise as an answer the server may have taken.
fn answer_not_taken(failure: &ApiFailure) -> Option<String> {
    if failure.refuses_credential() {
        return None;
    }
    Some(if failure.may_have_been_done() {
        format!("The page cannot tell whether the server took your answer: {failure}. Look at the wallboard: if it still shows the code, open this page again.")
    } else {
        format!("The server did not take your answer: {failure}")
    })
}

/// The field for the code a wallboard shows, for a person who opened the page without one.
#[component]
fn AskCode(check: impl Fn(String) + Clone + 'static) -> impl IntoView {
    let code = RwSignal::new(String::new());
    let submit = move |ev: leptos::ev::SubmitEvent| {
        ev.prevent_default();
        let typed = typed_code(&code.get_untracked());
        if !typed.is_empty() {
            check(typed);
        }
    };
    view! {
        <form on:submit=submit>
            <p>"Type the code the wallboard shows."</p>
            <p>
                <input type="text" placeholder="BCDF-GHJK" prop:value=move || code.get() on:input=move |ev| code.set(event_target_value(&ev))/>
                " "
                <button class="btn primary" type="submit">"Check"</button>
            </p>
        </form>
    }
}

/// The pairing that waits: its code, to compare with the wallboard's, what Allow grants, the
/// project the wallboard is to show, and the two answers.
#[component]
fn Decide(api: Api, pending: PendingPairing, projects: Vec<HostedProject>, step: RwSignal<Step>) -> impl IntoView {
    if projects.is_empty() {
        return view! {
            <p>"A wallboard shows one of your projects, and you have none yet."</p>
            <p><a href=NEW_PROJECT_PATH>"Make a project"</a>", then open this page again from the wallboard's code."</p>
        }
        .into_any();
    }
    let chosen = RwSignal::new(projects[0].id.clone());
    let sending = RwSignal::new(false);
    let answer = {
        let (code, projects) = (pending.user_code.clone(), projects.clone());
        move |approve: bool| {
            if sending.get_untracked() {
                return;
            }
            sending.set(true);
            let (api, code, project) = (api.clone(), code.clone(), chosen.get_untracked());
            let name = projects.iter().find(|p| p.id == project).map(|p| p.name.clone()).unwrap_or_default();
            spawn_local(async move {
                step.set(match api.decide_pairing(&code, &project, approve).await {
                    Ok(()) if approve => Step::Allowed { project: name },
                    Ok(()) => Step::Denied,
                    Err(failure) => match answer_not_taken(&failure) {
                        Some(why) => Step::Failed(why),
                        None => return session_over(),
                    },
                });
            });
        }
    };
    let (allow, deny) = (answer.clone(), answer);
    let minutes = pending.expires_in.div_ceil(60);
    view! {
        <p><strong>{WHAT_ALLOW_GIVES}</strong></p>
        <p>"Allow only a display you can see in front of you, showing this same code:"</p>
        <p style="font-family: ui-monospace, monospace; font-size: 2rem; letter-spacing: .12em; margin: 8px 0">{pending.user_code.clone()}</p>
        <p>"If someone sent you this link or read this code to you, choose Deny: Allow would let them read all of your projects."</p>
        <p>
            <label>
                "Show "
                <select on:change=move |ev| chosen.set(event_target_value(&ev))>
                    {projects
                        .into_iter()
                        .map(|p| view! { <option value=p.id.clone()>{p.name.clone()}</option> })
                        .collect::<Vec<_>>()}
                </select>
            </label>
        </p>
        <p>
            <button class="btn primary" disabled=move || sending.get() on:click=move |_| allow(true)>"Allow"</button>
            " "
            <button class="btn" disabled=move || sending.get() on:click=move |_| deny(false)>"Deny"</button>
        </p>
        <p>{format!("The code expires in about {minutes} minute{}.", if minutes == 1 { "" } else { "s" })}</p>
    }
    .into_any()
}

/// What Allow gives the display, said first and whole: the display's token reads everything the
/// person owns, whichever project it shows.
const WHAT_ALLOW_GIVES: &str = "Allow gives the display showing this code read access to everything you own in fwd, \
    in every one of your projects, for thirty days. It shows the project you pick below.";

/// The code the page's address carries, as a person typing it would give it.
fn query_code() -> Option<String> {
    let search = web_sys::window()?.location().search().ok()?;
    let params = web_sys::UrlSearchParams::new_with_str(&search).ok()?;
    params.get(CODE_PARAM).map(|code| typed_code(&code)).filter(|code| !code.is_empty())
}

/// A code as a person types it, in the form the server writes it: trimmed and in capitals.
fn typed_code(text: &str) -> String {
    text.trim().to_uppercase()
}

#[cfg(test)]
mod tests {
    use super::{answer_not_taken, typed_code, WHAT_ALLOW_GIVES};
    use crate::cloud_api::{ApiError, ApiFailure};
    use crate::http::Unreachable;

    #[test]
    fn the_page_says_allow_gives_read_access_to_everything_the_person_owns_for_thirty_days() {
        assert!(WHAT_ALLOW_GIVES.contains("read access to everything you own"));
        assert!(WHAT_ALLOW_GIVES.contains("for thirty days"));
        assert!(!WHAT_ALLOW_GIVES.contains("cannot change"), "it says what Allow gives, not what it withholds");
    }

    // What stands in front of the server can refuse the session with a body of its own or with none,
    // which the page cannot read.
    #[test]
    fn a_401_at_allow_or_deny_ends_the_session_whatever_its_body_and_no_other_failure_does() {
        let unreadable = |status| ApiFailure::Unreadable { status, reason: "no error the API sets out".into() };
        let refused = |status| ApiFailure::Refused {
            status,
            error: ApiError { code: "refused".into(), message: "Not yours to answer.".into() },
        };
        assert_eq!(answer_not_taken(&unreadable(401)), None);
        assert_eq!(answer_not_taken(&refused(401)), None);
        for unsure in [unreadable(502), ApiFailure::from(Unreachable::Late)] {
            let says = answer_not_taken(&unsure).unwrap();
            assert!(says.starts_with("The page cannot tell whether the server took your answer: "), "{says}");
        }
        let says = answer_not_taken(&refused(403)).unwrap();
        assert_eq!(says, "The server did not take your answer: Not yours to answer.");
    }

    #[test]
    fn a_typed_code_is_trimmed_and_in_capitals() {
        assert_eq!(typed_code("  bcdf-ghjk "), "BCDF-GHJK");
        assert_eq!(typed_code("BCDF-GHJK"), "BCDF-GHJK");
        assert_eq!(typed_code("   "), "");
    }
}
