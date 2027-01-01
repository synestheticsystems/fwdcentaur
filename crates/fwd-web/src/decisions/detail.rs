//! The panel of one decision: its head with the moves it takes and the scope it governs, its record with
//! its references, and then what came after it. The Decisions page shows it beside the list, and the panel
//! over a companion view by itself.

use crate::comment_box::{CommentBox, Subject};
use crate::decision_row::{self, moves};
use crate::empty::{Empty, Nothing};
use crate::fmt::{CopyId, FieldGroup};
use crate::referents::{Mode, Models};
use crate::session::graph;
use crate::thread::{self, Hooks, Model, ThreadState};
use crate::{fmt, lozenges, modes, references, scope_filter, session, store};
use ankurah::EntityId;
use fwd_core::ops;
use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

/// A decision's panel: its number and title, its short id, status and area, who ruled, the scope
/// it governs, the moves it takes, the full record, its references as lozenges (among them the
/// messages that mention it), then its comments, each move's among them, and a box for commenting.
#[component]
pub fn DecisionDetail(id: EntityId) -> impl IntoView {
    // The head and the record, each redrawn whenever the decision changes.
    let head = move || {
        let Some((d, title)) = store::decision(id) else {
            return view! { <Empty nothing=Nothing::Decision(id)/> }.into_any();
        };
        view! {
            <header class="detail-head">
                <h3>{format!("D{} {}", d.number().unwrap_or(0), title.title().unwrap_or_default())}</h3>
                <div class="pills">
                    <CopyId id=id/>
                    {d.status().ok().map(|s| view! { <span class=format!("pill decision-{s}")>{s.to_string()}</span> })}
                    {d.area().ok().flatten().map(|a| view! { <span class="pill area">{a}</span> })}
                </div>
                <div class="muted">{decision_row::ruled(&d)}</div>
            </header>
        }
        .into_any()
    };
    let record = move || {
        let (d, _) = store::decision(id)?;
        Some(view! {
            {references::labelled("Context", ops::text(d.context()).unwrap_or_default())}
            {references::labelled("Ruling", ops::text(d.decision()).unwrap_or_default())}
            {references::labelled("Consequences", ops::text(d.consequences()).unwrap_or_default())}
        })
    };
    // Everything but the head and the record is outside the closures that redraw with every change to
    // the decision, so the picker and a move's form keep their state and a group opened here stays open.
    // The moves and the comments are the acting principal's, so each principal has them anew.
    laid_out(
        head,
        view! {
            <Governs decision=id/>
            {move || session::acting().get().map(|p| view! { <Moves decision=id me=p.id()/> })}
        },
        view! {
            {record}
            // Why it closed, from the comment its closing move wrote, with names drawn: it redraws
            // with that note, not with the rest of the record.
            {decision_row::closing_section(id)}
            {lozenges::section(id, "References", &[])}
        },
        view! {
            {move || session::acting().get().map(|p| view! { <DecisionThread id=id me=p.id()/> })}
            <CommentBox about=Subject::Decision(id)/>
        },
    )
}

/// A decision's panel, from its parts: its `head`, and with it what may be done with the decision
/// (`controls`), then the `record`, and last what came `after` it, under a heading of its own.
fn laid_out(
    head: impl IntoView,
    controls: impl IntoView,
    record: impl IntoView,
    after: impl IntoView,
) -> impl IntoView {
    view! {
        <div class="detail">
            {head}
            {controls}
            {record}
            <section class="prose">
                <h4>"Moves and comments"</h4>
                {after}
            </section>
        </div>
    }
}

/// The moves the decision takes from `me` ([`moves::controls`]), and beneath them why the last one tried
/// was refused.
#[component]
fn Moves(decision: EntityId, me: EntityId) -> impl IntoView {
    let refusal = RwSignal::new(None::<String>);
    let report = Callback::new(move |why| refusal.set(Some(why)));
    let made = Callback::new(move |()| refusal.set(None));
    view! {
        {moves::controls(decision, me, report, Some(made))}
        {move || refusal.get().map(|why| view! { <p class="error">{why}</p> })}
    }
}

/// One choice of the panel's picker of the scope a decision governs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reach {
    /// The scope; none for the whole project, which detaches the decision from any scope.
    pub scope: Option<EntityId>,
    pub label: String,
}

/// The choices the panel's picker offers, in order: the whole project first, then each scope as
/// `ordered` lists them (`scope_filter::ordered_scopes`: its name, active scopes first, then by
/// name). A scope the decision governs that the page does not hold (yet) is
/// offered last, by the start of its id, so the picker never shows another scope than the one the
/// decision governs.
pub fn reaches(governs: Option<EntityId>, ordered: &[(EntityId, String)]) -> Vec<Reach> {
    let whole = Reach { scope: None, label: "no scope: the whole project".into() };
    let unknown = governs.filter(|g| !ordered.iter().any(|(id, _)| id == g)).map(|g| (g, fmt::short(g)));
    let scopes = ordered.iter().cloned().chain(unknown).map(|(id, label)| Reach { scope: Some(id), label });
    std::iter::once(whole).chain(scopes).collect()
}

/// What choosing in the panel's picker does to a decision.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reattach {
    /// Attach it to this scope, in place of any other (`ops::attach_decision`).
    Attach(EntityId),
    /// Detach it from its scope, so that it governs the whole project (`ops::detach_decision`).
    Detach,
    /// Nothing: it governs what was chosen already.
    Keep,
}

/// What choosing `chosen` (a scope, or none for the whole project) does to a decision that
/// governs `governs`.
pub fn reattach(governs: Option<EntityId>, chosen: Option<EntityId>) -> Reattach {
    if governs == chosen {
        return Reattach::Keep;
    }
    chosen.map_or(Reattach::Detach, Reattach::Attach)
}

/// The scope a decision governs, as a picker that attaches the decision to a scope or to none, as
/// `fwd decision attach` and `detach` do: whoever the page acts as may change it, as anyone who may
/// comment on the decision may, and nobody is told (docs/DECISIONS.md, D93). The picker lists the
/// whole project first, then every scope, active ones first ([`reaches`]); an operation's refusal
/// shows beside it. The core refuses to attach a decision of another project, whose scope stands as
/// its lozenge, or "the whole project".
#[component]
fn Governs(decision: EntityId) -> impl IntoView {
    let error = RwSignal::new(None::<String>);
    // Nothing to say about a decision that has not arrived yet.
    let loaded = Memo::new(move |_| store::decision(decision).is_some());
    let governs = Memo::new(move |_| store::decision(decision).and_then(|(d, _)| ops::governs(&d).ok().flatten()));
    let may_attach = Memo::new(move |_| store::decision(decision).is_some_and(|(d, _)| store::is_this_projects(&d)));
    let offered = Memo::new(move |_| reaches(governs.get(), &scope_filter::ordered_scopes()));
    let choose = move |ev: leptos::ev::Event| {
        let chosen = event_target_value(&ev).parse::<EntityId>().ok();
        let Some(me) = session::me() else { return };
        let change = reattach(governs.get_untracked(), chosen);
        spawn_local(async move {
            let done = match change {
                Reattach::Attach(scope) => {
                    session::while_writing(ops::attach_decision(&graph(), me, decision, scope)).await
                }
                Reattach::Detach => session::while_writing(ops::detach_decision(&graph(), me, decision)).await,
                Reattach::Keep => Ok(()),
            };
            match done {
                Ok(()) => {
                    if !matches!(change, Reattach::Keep) {
                        session::wrote(me);
                    }
                    error.try_set(None)
                }
                Err(e) => error.try_set(Some(e.to_string())),
            };
        });
    };
    // The picker shows the scope the decision governs, whatever was chosen in it before: set once
    // its options are drawn, since an option's `selected` attribute stops moving a select once a
    // person has chosen in it, and the scope also changes from the command line.
    let select = NodeRef::<leptos::html::Select>::new();
    Effect::new(move |_| {
        let value = governs.get().map(|s| s.to_base64()).unwrap_or_default();
        offered.track();
        if let Some(select) = select.get() {
            select.set_value(&value);
        }
    });
    let options = move || {
        let current = governs.get();
        offered
            .get()
            .into_iter()
            .map(|r| {
                let value = r.scope.map(|s| s.to_base64()).unwrap_or_default();
                view! { <option value=value selected=r.scope == current>{r.label}</option> }
            })
            .collect::<Vec<_>>()
    };
    let picker = move || {
        view! {
            <span class="field scope-choice">
                <select node_ref=select on:change=choose aria-label="the scope the ruling governs"
                    title="attach the ruling to the scope whose work it governs, or to none, so that it governs the whole project">
                    {options}
                </select>
            </span>
        }
        .into_any()
    };
    let words = move || match governs.get() {
        Some(scope) => modes::draw(Mode::Full, Mode::Lozenge, scope, &Models::one(Model::Scope)),
        None => view! { <span class="muted">"the whole project"</span> }.into_any(),
    };
    view! {
        <div class="assignment" hidden=move || !loaded.get()>
            <FieldGroup label="governs">
                {move || if may_attach.get() { picker() } else { words() }}
                {move || error.get().map(|e| view! { <span class="error">{e}</span> })}
            </FieldGroup>
        </div>
    }
}

/// The rows beneath the decision, as a card shows them beneath a decision's row: its comments, those
/// its moves wrote among them, worked from the keyboard as every thread is. No row restates the
/// decision, which the panel's head names.
#[component]
fn DecisionThread(id: EntityId, me: EntityId) -> impl IntoView {
    thread::rows_beneath(ThreadState::new(me), id, id, Models::one(Model::Decision), Hooks::default())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scope(n: u8) -> EntityId {
        EntityId::from_bytes([100 + n; 32])
    }

    /// What may be done with a decision stands under its head, before the record; its moves and comments
    /// have no part of either beneath their heading.
    #[test]
    fn a_decisions_panel_has_its_moves_under_its_head_and_only_what_came_after_it_beneath_the_last_heading() {
        let part = |words: &'static str| view! { <p>{words}</p> };
        let drawn = laid_out(part("D1 One page"), part("Supersede"), part("Ruling"), part("a comment")).to_html();
        let order = ["D1 One page", "Supersede", "Ruling", "Moves and comments", "a comment"];
        let places = order.map(|words| drawn.match_indices(words).map(|(at, _)| at).collect::<Vec<_>>());
        assert!(places.iter().all(|at| at.len() == 1), "each part once: {drawn}");
        assert!(places.is_sorted(), "{drawn}");
    }

    #[test]
    fn the_panel_offers_the_whole_project_first_then_every_scope_and_says_what_a_choice_does() {
        let ordered = vec![(scope(1), "Cloud Hosting".to_string()), (scope(2), "Open Core".into())];
        let offered = |governs| reaches(governs, &ordered).into_iter().map(|r| (r.scope, r.label)).collect::<Vec<_>>();
        let whole = (None, "no scope: the whole project".to_string());
        assert_eq!(
            offered(None),
            vec![whole.clone(), (Some(scope(1)), "Cloud Hosting".into()), (Some(scope(2)), "Open Core".into())]
        );
        // A scope the page does not hold (yet) is still offered, last, by the start of its id.
        let far = scope(9);
        assert_eq!(offered(Some(far)).last(), Some(&(Some(far), fmt::short(far))));
        assert_eq!(offered(Some(scope(1))).len(), 3, "a scope the page holds is offered once");
        // Choosing another scope attaches the decision there; the whole project detaches it; what
        // it governs already changes nothing.
        assert_eq!(reattach(None, Some(scope(1))), Reattach::Attach(scope(1)));
        assert_eq!(reattach(Some(scope(1)), Some(scope(2))), Reattach::Attach(scope(2)));
        assert_eq!(reattach(Some(scope(1)), None), Reattach::Detach);
        assert_eq!(reattach(Some(scope(1)), Some(scope(1))), Reattach::Keep);
        assert_eq!(reattach(None, None), Reattach::Keep);
    }
}
