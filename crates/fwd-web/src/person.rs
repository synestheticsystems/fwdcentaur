//! A person or an agent (a principal) in the four modes. Its lozenge is its handle, with its role beside
//! an agent's ("lead", "triage", "implementer", "reviewer", or "agent" for one with no role), and its
//! preview gives the display name and the role; on a page of the app it leads nowhere, since there is no
//! page for a person, and the preview says so. Its list item is one line (handle, display name where
//! that is another, role), its row the same line with nothing beneath (no conversation hangs beneath a
//! person), and its full mode that line with the unfinished tasks assigned to it, where it is one of the
//! project's own, as rows like a companion view's. A task's assignee, a `[[<id>]]` naming a principal
//! and an `@handle` in older text draw as its lozenge.

use crate::lozenges::{self, Target};
use crate::thread::{self, Actions, Link, Model, RowAt, ThreadState};
use crate::{empty, fmt, store};
use ankurah::EntityId;
use fwd_core::model::{AgentRole, PrincipalKind, PrincipalView};
use fwd_core::ops;
use leptos::prelude::*;
use std::cmp::Reverse;

/// The links a principal follows to the messages beneath it: none.
pub const FOLLOWS: &[Link] = &[];

/// What a principal is: "person", or an agent's role, or "agent" for one with none. An agent's
/// role is a default, not a rule (docs/design/data-model.md, "Rights"), so this only describes.
pub fn role(p: &PrincipalView) -> &'static str {
    match (p.kind().ok(), ops::role_of(p)) {
        (Some(PrincipalKind::Human), _) => "person",
        (_, Some(AgentRole::Lead)) => "lead",
        (_, Some(AgentRole::Triage)) => "triage",
        (_, Some(AgentRole::Implementer)) => "implementer",
        (_, Some(AgentRole::Reviewer)) => "reviewer",
        (_, None) => "agent",
    }
}

/// The handle, to name a principal where it shows again.
pub fn name(id: EntityId) -> Option<String> {
    store::principal(id).map(|p| store::named(p.handle().unwrap_or_default(), &p))
}

/// The lozenge mode: the handle, the role beside an agent's.
pub fn lozenge(id: EntityId) -> AnyView {
    lozenges::single(Target::Principal(id))
}

/// The display name `display` beside the handle, where it says something the handle does not.
fn beside_the_handle<'a>(handle: &str, display: &'a str) -> Option<&'a str> {
    (display != handle && !display.trim().is_empty()).then_some(display)
}

/// The list item mode: "impl-alice Alice's agent implementer".
pub fn list_item(id: EntityId) -> AnyView {
    (move || {
        let Some(p) = store::principal(id) else {
            let absent = format!("{}: {}", fmt::short(id), empty::absent(id, Some(Model::Principal)));
            return view! { <span class="list-item muted">{absent}</span> }.into_any();
        };
        let (handle, display) = (p.handle().unwrap_or_default(), p.display_name().unwrap_or_default());
        let display = beside_the_handle(&handle, &display).map(str::to_string);
        view! {
            <span class="list-item person-item">
                <span class="author">{handle}</span>
                {display.map(|display| view! { " " <span class="muted">{display}</span> })}
                " "
                <span class="pill">{role(&p)}</span>
            </span>
        }
        .into_any()
    })
    .into_any()
}

/// The embedded mode: the list item's line as a row, with nothing beneath it.
pub fn embedded(state: ThreadState, at: RowAt) -> AnyView {
    let line = list_item(at.id);
    thread::frame(state, at, line, Actions::default())
}

/// A task assigned to a principal, as a row of the principal's full view: the row, as wide as the view,
/// leads to the task at `href`, and its state stands at the end of the title's last line.
fn task_row(title: String, state: String, href: impl Fn() -> Option<String> + Send + Sync + 'static) -> impl IntoView {
    view! {
        <li>
            <a class="ruled-row" href=href>
                <span class="record-title">{title}</span>
                <span class="row-tags">{state}</span>
            </a>
        </li>
    }
}

/// The full mode: the principal's line, and the unfinished tasks assigned to it, the last changed first;
/// nothing beneath the line while it has none. A principal of another project is assigned that
/// project's tasks, which the page does not list, so nothing is said of its tasks.
pub fn full(id: EntityId) -> AnyView {
    let of_this_project = Memo::new(move |_| store::principal(id).is_some_and(|p| store::is_this_projects(&p)));
    let assigned = move || {
        if !of_this_project.get() {
            return Vec::new();
        }
        let mut tasks: Vec<_> = store::tasks()
            .into_iter()
            .filter(|(t, _)| ops::assignee_of(t).ok().flatten() == Some(id))
            .filter_map(|(t, (title, ..))| {
                let status = t.status().ok().filter(|status| !fmt::is_closed(*status))?;
                Some((Reverse(t.updated().unwrap_or(0)), t.id(), title.title().unwrap_or_default(), status))
            })
            .collect();
        tasks.sort_by_key(|(updated, task, ..)| (*updated, *task));
        tasks
            .into_iter()
            .map(|(_, task, title, status)| {
                task_row(title, fmt::status_label(status), move || lozenges::href(Target::Task(task)))
            })
            .collect::<Vec<_>>()
    };
    view! {
        <div class="detail">
            <header class="detail-head">{list_item(id)}</header>
            {move || Some(assigned()).filter(|rows| !rows.is_empty()).map(|rows| view! {
                <section class="prose">
                    <h4>"Unfinished tasks"</h4>
                    <ul class="plain-list ruled-rows">{rows}</ul>
                </section>
            })}
        </div>
    }
    .into_any()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A task's row says the task's title first and its state after it, in plain text, and names no id:
    /// the id is in its link alone.
    #[test]
    fn an_assigned_tasks_row_is_its_title_and_then_its_state_and_shows_no_id() {
        let task = EntityId::from_bytes([7; 32]);
        let href = move || Some(format!("#/tasks/{}", task.to_base64()));
        let html = task_row("Mark the old wreck".into(), "on hold".into(), href).to_html();
        let shown = html.split('<').filter_map(|tag| tag.split_once('>')).map(|(_, text)| text).collect::<Vec<_>>();
        let said = shown.into_iter().filter(|text| !text.trim().is_empty()).collect::<Vec<_>>();
        assert_eq!(said, ["Mark the old wreck", "on hold"], "{html}");
        assert!(html.contains(&format!("href=\"#/tasks/{}\"", task.to_base64())), "{html}");
    }

    /// An agent's display name is most often its handle: then the line says it once.
    #[test]
    fn a_display_name_is_said_beside_the_handle_only_where_it_is_another() {
        assert_eq!(beside_the_handle("map-lead", "map-lead"), None);
        assert_eq!(beside_the_handle("nora", "Nora Quill"), Some("Nora Quill"));
        assert_eq!(beside_the_handle("nora", " "), None);
    }
}
