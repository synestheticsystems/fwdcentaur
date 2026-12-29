//! The form for a new project on a cloud page (`/projects/new`), which is also what a person with
//! no project yet sees: the server makes the project, owned by the person, and the page then loads
//! on it. A cloud page never makes a project itself, since only the server can give it its owner.

use crate::app::cloud::session_over;
use crate::cloud_api::{Api, ApiFailure};
use crate::session;
use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

pub const NEW_PROJECT_PATH: &str = "/projects/new";

/// The form for a new project, which the server makes owned by the person; the page then loads on
/// it. `first` when the person has none yet, which the form says, and then it offers no way back.
#[component]
pub fn NewProject(api: Api, first: bool) -> impl IntoView {
    let name = RwSignal::new(String::new());
    let failed = RwSignal::new(None::<String>);
    let making = RwSignal::new(false);
    let make = move |ev: leptos::ev::SubmitEvent| {
        ev.prevent_default();
        let wanted = name.get_untracked().trim().to_string();
        if wanted.is_empty() || making.get_untracked() {
            return;
        }
        making.set(true);
        let api = api.clone();
        spawn_local(async move {
            match api.create_project(&wanted).await {
                Ok(project) => session::load(&format!("/?{}={}", fwd_core::route::PROJECT_PARAM, project.id)),
                Err(failure) if failure.refuses_credential() => session_over(),
                Err(failure) => {
                    failed.set(Some(not_made(&failure)));
                    making.set(false);
                }
            }
        });
    };
    view! {
        <div class="boot-error">
            <h1>"New project"</h1>
            {first.then(|| view! { <p>"You have no projects yet. Name your first one; only you can see it."</p> })}
            <form on:submit=make>
                <p>
                    <input
                        type="text"
                        placeholder="Project name"
                        prop:value=move || name.get()
                        on:input=move |ev| name.set(event_target_value(&ev))
                    />
                    " "
                    <button class="btn primary" type="submit" disabled=move || making.get() || name.with(|n| n.trim().is_empty())>
                        "Make project"
                    </button>
                </p>
            </form>
            {move || failed.get().map(|failure| view! { <p>{failure}</p> })}
            {(!first).then(|| view! { <p><a href="/">"Back to your projects"</a></p> })}
        </div>
    }
}

/// What the form says when the server gave no project back. Where the project may have been made all
/// the same, sending the form again could make a second of the same name, so it says to look first.
fn not_made(failure: &ApiFailure) -> String {
    if failure.may_have_been_done() {
        return format!(
            "The page cannot tell whether the project was made: {failure}. Load your projects again and look for it before you make it once more."
        );
    }
    format!("The server did not make the project: {failure}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cloud_api::ApiError;
    use crate::http::Unreachable;

    #[test]
    fn a_project_that_may_have_been_made_is_looked_for_before_it_is_made_again() {
        let unanswered = not_made(&Unreachable::Late.into());
        assert!(unanswered.contains("cannot tell whether the project was made"), "{unanswered}");
        assert!(unanswered.contains("look for it before"), "{unanswered}");
        let error = ApiError { code: "bad_name".to_owned(), message: "That name is too long.".to_owned() };
        assert_eq!(
            not_made(&ApiFailure::Refused { status: 400, error }),
            "The server did not make the project: That name is too long."
        );
    }
}
