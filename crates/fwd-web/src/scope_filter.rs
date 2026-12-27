//! The one scope filter the Questions, Tasks, Decisions and Graph pages share, so that a person
//! follows one scope's work from page to page rather than everything in the project, choosing the
//! scope once (Daniel, 2026-09-29: "Feature request: Questions, Task, Decisions, and Graph all need
//! a unified Scope selector. (in the header? or elsewhere? ...)"; task 10ObR8Fi). It is a select in
//! the header, right after the project's ([`HeaderScope`]), offering "all scopes" first, then
//! "no scope", then each scope by its name, active scopes first, in the same words on the four
//! pages, each page saying on hover what it keeps by them ([`Keeps`]). On the Tasks and Graph pages
//! a scope keeps the tasks worked in it, among other scopes or alone (`store::task_scopes`; a task
//! may be worked in several since D136, "A task may be worked in several scopes", and is kept under
//! each), "no scope" the tasks worked in none and "all scopes" every task; on the Questions page the
//! same choices keep the questions about the scope's work (`questions.rs`); on the Decisions page
//! every choice keeps the rulings that govern the whole project, since those apply to every
//! scope's work, a scope adds its own and "all scopes" keeps every ruling (`decisions.rs`, whose
//! caption beside the list says so). Until 2026-10-03 "no scope" read "unassigned", which the
//! page now says only of a task nobody is assigned (Daniel, that day: "what does worked in mean?
//! that is weird. I feel like it should just say Scope(s)"; task PHfp4WUc).
//!
//! The choice belongs to the routes of the four pages, and the page keeps the last one a route named;
//! how a route and the page settle on one, and which the page opens on, is [`page_choice`]'s.

use crate::route;
use crate::{fmt, store};
use ankurah::EntityId;
use fwd_core::model::ScopeStatus;
use leptos::prelude::*;

pub use fwd_core::route::ScopeChoice;
pub use page_choice::{follow, PageScope};

mod page_choice;

/// What the page showing keeps by the filter, which the select says on hover.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Keeps {
    /// Tasks, by the scopes each is worked in (the Tasks and Graph pages).
    Tasks,
    /// Questions, by the scope each is about (the Questions page).
    Questions,
    /// Rulings, by the scope each governs (the Decisions page). Every choice keeps the rulings that
    /// govern the whole project, since those apply to every scope's work (docs/DECISIONS.md, D93).
    Rulings,
}

impl Keeps {
    /// What the page whose route's section is `section` (`Route::section`) keeps.
    fn of(section: &str) -> Keeps {
        match section {
            "questions" => Keeps::Questions,
            "decisions" => Keeps::Rulings,
            _ => Keeps::Tasks,
        }
    }

    /// What the select says it keeps, on hover.
    fn hint(self) -> &'static str {
        match self {
            Keeps::Tasks => "The scope whose tasks this page shows: those in it",
            Keeps::Questions => {
                "The scope whose questions this page shows: those about the scope itself, a task in it or a decision attached to it"
            }
            Keeps::Rulings => {
                "The scope whose rulings this page shows beside those that govern the whole project, which every choice keeps"
            }
        }
    }
}

/// How the select names `choice` on every page, `label` being a scope's name.
fn name(choice: ScopeChoice, label: &str) -> String {
    match choice {
        ScopeChoice::All => "all scopes".into(),
        ScopeChoice::NoScope => "no scope".into(),
        ScopeChoice::Scope(_) => label.into(),
    }
}

/// Every scope's id and label (its name), active scopes first, then by name: the order a scope
/// filter and a picker of scopes list them in.
pub fn ordered_scopes() -> Vec<(EntityId, String)> {
    let mut scopes: Vec<(bool, String, EntityId)> = store::scopes()
        .iter()
        .map(|(s, title)| {
            let not_active = s.status().ok() != Some(ScopeStatus::Active);
            (not_active, title.title().unwrap_or_default().to_lowercase(), s.id())
        })
        .collect();
    scopes.sort();
    scopes.into_iter().map(|(_, _, id)| (id, store::scope_label(id))).collect()
}

/// The header's scope filter, right after the project's selector so that the header reads project,
/// then scope. `chosen` is the page's choice ([`follow`]); while it is none (the page has yet to
/// pick the scope it opens on, or to tell which one its address names) no option shows as chosen.
/// It shows while the Questions, Tasks, Decisions or Graph page shows, saying on hover what that
/// page keeps by it ([`Keeps::of`]), and choosing takes that page to its route with the new choice.
/// On the Inbox, the Scopes page and a highlight's page, which list nothing by scope, it is hidden
/// but keeps its place, so that the nav's links beside it stay where they are from page to page:
/// its choices read alike on every page, so it is as wide on each.
#[component]
pub fn HeaderScope(chosen: Memo<Option<ScopeChoice>>) -> impl IntoView {
    let route = route::route();
    // The section of the page showing, while it lists by scope.
    let listing = Memo::new({
        let route = route.clone();
        move |_| route.with(|here| here.filtered().then(|| here.section()))
    });
    let on_change = move |ev: leptos::ev::Event| {
        if let Some(choice) = ScopeChoice::parse(&event_target_value(&ev)) {
            route::go(route.get_untracked().with_scope(choice));
        }
    };
    // Each scope's id and label, in the select's order; a change to anything else about a scope
    // changes neither, so it does not draw the options again.
    let choices = Memo::new(move |_| ordered_scopes());
    let options = move || {
        let current = chosen.get().and_then(ScopeChoice::scope);
        let choices = choices.get();
        // A scope the page has not received (yet) still shows as the one chosen.
        let unknown = current.filter(|id| !choices.iter().any(|(c, _)| c == id)).map(|id| (id, fmt::short(id)));
        choices
            .into_iter()
            .chain(unknown)
            .map(|(id, label)| {
                let label = name(ScopeChoice::Scope(id), &label);
                view! { <option value=id.to_base64() selected=current == Some(id)>{label}</option> }
            })
            .collect::<Vec<_>>()
    };
    // The select shows the page's choice, whatever it showed before: set once the options are
    // drawn, since an option's `selected` attribute stops moving a select once a person (or a
    // script) has chosen in it, and the route also changes by links. A value no option has shows
    // none chosen.
    let select = NodeRef::<leptos::html::Select>::new();
    Effect::new(move |_| {
        let value = chosen.get().map(ScopeChoice::token).unwrap_or_default();
        choices.track();
        if let Some(select) = select.get() {
            select.set_value(&value);
        }
    });
    let is = move |choice: ScopeChoice| move || chosen.get() == Some(choice);
    let hint = move || listing.get().map(|section| Keeps::of(section).hint());
    view! {
        <span class="topbar-scope" class:elsewhere=move || listing.with(Option::is_none)>
            <label class="field scope-filter" title=hint>
                "scope "
                <select node_ref=select on:change=on_change>
                    <option value=ScopeChoice::All.token() selected=is(ScopeChoice::All)>{name(ScopeChoice::All, "")}</option>
                    <option value=ScopeChoice::NoScope.token() selected=is(ScopeChoice::NoScope)>
                        {name(ScopeChoice::NoScope, "")}
                    </option>
                    {options}
                </select>
            </label>
        </span>
    }
}

#[cfg(test)]
mod tests {
    use super::ScopeChoice::{self, *};
    use super::{name, Keeps};
    use ankurah::EntityId;

    fn id(n: u8) -> EntityId {
        EntityId::from_bytes([n; 32])
    }

    #[test]
    fn the_choices_read_alike_on_every_page_which_says_on_hover_what_it_keeps() {
        assert_eq!(name(All, ""), "all scopes");
        assert_eq!(name(NoScope, ""), "no scope");
        assert_eq!(name(Scope(id(1)), "Cloud Hosting"), "Cloud Hosting");
        assert_eq!(Keeps::of("tasks"), Keeps::Tasks);
        assert_eq!(Keeps::of("graph"), Keeps::Tasks);
        assert_eq!(Keeps::of("questions"), Keeps::Questions);
        assert_eq!(Keeps::of("decisions"), Keeps::Rulings);
        assert!(Keeps::Tasks.hint().contains("tasks"));
        assert!(Keeps::Questions.hint().contains("questions"));
        // The Decisions page keeps the rulings for the whole project whatever the choice, and says so.
        assert!(Keeps::Rulings.hint().contains("govern the whole project"));
    }

    #[test]
    fn each_choice_keeps_its_own_tasks() {
        let (a, b, c) = (id(1), id(2), id(3));
        assert!(All.keeps(&[a]) && All.keeps(&[]) && All.keeps(&[a, b]));
        assert!(NoScope.keeps(&[]) && !NoScope.keeps(&[a]) && !NoScope.keeps(&[a, b]));
        assert!(Scope(a).keeps(&[a]) && !Scope(a).keeps(&[b]) && !Scope(a).keeps(&[]));
        // A task worked in several scopes is kept under each of them, and under no other
        // (docs/DECISIONS.md, D136, "A task may be worked in several scopes").
        assert!(Scope(a).keeps(&[a, b]) && Scope(b).keeps(&[a, b]) && !Scope(c).keeps(&[a, b]));
    }

    #[test]
    fn a_choice_reads_back_as_it_was_written_and_nothing_else_reads_as_one() {
        let a = EntityId::from_bytes([1; 32]);
        for choice in [All, NoScope, Scope(a)] {
            assert_eq!(ScopeChoice::parse(&choice.token()), Some(choice), "{}", choice.token());
        }
        assert_eq!(All.token(), "all");
        assert_eq!(NoScope.token(), "none");
        assert_eq!(ScopeChoice::parse("unassigned"), Some(NoScope), "as a route wrote it until 2026-10-03");
        assert_eq!(ScopeChoice::parse(""), None);
        assert_eq!(ScopeChoice::parse("nonsense"), None);
    }
}
