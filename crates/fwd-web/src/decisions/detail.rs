//! The panel of one decision: its head with the moves it takes and the scope it governs, its record with
//! its references, and then what came after it. The Decisions page shows it beside the list, and the panel
//! over a companion view by itself.

use crate::comment_box::{CommentBox, Subject};
use crate::decision_row::{self, moves};
use crate::empty::{Empty, Nothing};
use crate::fmt::{CopyId, FieldGroup};
use crate::referents::{Mode, Models};
use crate::session::graph;
use crate::thread::{self, Hooks, Model, OnReplyEnded, ThreadState};
use crate::{lozenges, modes, references, scope_filter, session, store};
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

/// One choice of the panel's picker of what a decision governs.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Reach {
    /// The scope; none for the whole project, which detaches the decision from any scope.
    scope: Option<EntityId>,
    label: String,
}

impl Reach {
    /// The value of its option. The picker's first option, which chooses nothing, has the empty one.
    fn value(&self) -> String {
        self.scope.map_or_else(|| "project".into(), |scope| scope.to_base64())
    }
}

/// The choices the panel's picker offers for a decision that governs `governs`, in order: the whole project
/// first, then each scope as `ordered` lists them (`scope_filter::ordered_scopes`: its name, active scopes
/// first, then by name), without the one it governs already, which stands beside the picker.
fn reaches(governs: Option<EntityId>, ordered: &[(EntityId, String)]) -> Vec<Reach> {
    let whole = Reach { scope: None, label: "no scope: the whole project".into() };
    let scopes = ordered.iter().cloned().map(|(id, label)| Reach { scope: Some(id), label });
    std::iter::once(whole).chain(scopes).filter(|reach| reach.scope != governs).collect()
}

/// What stands after what a decision governs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Beside {
    /// Nothing: the core refuses to attach a decision of another project from this page.
    Nothing,
    /// The button that opens the picker.
    Change,
    /// The picker, in the button's place.
    Picker,
}

/// What stands after what a decision governs, the page being one that may attach it (`may_attach`) or not,
/// and the picker being `open` or not.
fn beside(may_attach: bool, open: bool) -> Beside {
    match (may_attach, open) {
        (false, _) => Beside::Nothing,
        (true, false) => Beside::Change,
        (true, true) => Beside::Picker,
    }
}

/// What a decision governs: its scope, as `lozenge` draws it, or the whole project, in words.
fn governed(scope: Option<EntityId>, lozenge: impl FnOnce(EntityId) -> AnyView) -> AnyView {
    match scope {
        Some(scope) => lozenge(scope),
        None => view! { <span class="muted">"the whole project"</span> }.into_any(),
    }
}

/// The scope a decision governs, as that scope's lozenge, or the whole project, and on a decision of the
/// page's project "change" after it, which opens a picker in its own place as a task's "+ scope" opens its
/// box. A choice attaches the decision to a scope or to none, as `fwd decision attach` and `detach` do:
/// whoever the page acts as may change it, as anyone who may comment on the decision may, and nobody is
/// told (docs/DECISIONS.md, D93). Escape, and leaving the picker, close it with nothing changed. Why the
/// core refused a choice stands after them.
#[component]
fn Governs(decision: EntityId) -> impl IntoView {
    let refusal = RwSignal::new(None::<String>);
    let open = RwSignal::new(false);
    // Nothing to say about a decision that has not arrived yet.
    let loaded = Memo::new(move |_| store::decision(decision).is_some());
    let governs = Memo::new(move |_| store::decision(decision).and_then(|(d, _)| ops::governs(&d).ok().flatten()));
    let may_attach = Memo::new(move |_| store::decision(decision).is_some_and(|(d, _)| store::is_this_projects(&d)));
    let beside = Memo::new(move |_| beside(may_attach.get(), open.get()));
    let offered = Memo::new(move |_| reaches(governs.get(), &scope_filter::ordered_scopes()));
    let attach = move |scope: Option<EntityId>| {
        let Some(me) = session::me() else { return };
        spawn_local(async move {
            let done = match scope {
                Some(scope) => session::while_writing(ops::attach_decision(&graph(), me, decision, scope)).await,
                None => session::while_writing(ops::detach_decision(&graph(), me, decision)).await,
            };
            if done.is_ok() {
                session::wrote(me);
            }
            refusal.try_set(done.err().map(|e| e.to_string()));
        });
    };
    // The keyboard's focus goes to the picker as it opens, and back to "change" where the keyboard or a
    // choice closed it; not where the person left the picker for something else.
    let (picker, change) = (NodeRef::<leptos::html::Select>::new(), NodeRef::<leptos::html::Button>::new());
    let gives_focus_back = StoredValue::new(false);
    let close = move || {
        gives_focus_back.set_value(true);
        open.set(false);
    };
    Effect::new(move |_| {
        if let Some(picker) = picker.get() {
            let _ = picker.focus();
        }
    });
    Effect::new(move |_| {
        if let Some(change) = change.get().filter(|_| gives_focus_back.get_value()) {
            gives_focus_back.set_value(false);
            let _ = change.focus();
        }
    });
    let choose = move |ev: leptos::ev::Event| {
        let value = event_target_value(&ev);
        let chosen = offered.with_untracked(|offered| offered.iter().find(|r| r.value() == value).cloned());
        if let Some(chosen) = chosen {
            close();
            attach(chosen.scope);
        }
    };
    let options = move || {
        let option = |(value, label)| view! { <option value=value>{label}</option> };
        offered.get().into_iter().map(|reach| option((reach.value(), reach.label))).collect_view()
    };
    let scope_lozenge = |scope| modes::draw(Mode::Full, Mode::Lozenge, scope, &Models::one(Model::Scope));
    view! {
        <div class="assignment" hidden=move || !loaded.get()>
            <FieldGroup label="governs">
                {move || governed(governs.get(), scope_lozenge)}
                {move || match beside.get() {
                    Beside::Nothing => ().into_any(),
                    Beside::Change => view! {
                        <button class="btn subtle tiny" node_ref=change title="Attach the ruling to another scope, or to none"
                            on:click=move |_| {
                                refusal.set(None);
                                open.set(true);
                            }>"change"</button>
                    }
                    .into_any(),
                    Beside::Picker => view! {
                        <span class="field scope-choice">
                            <select node_ref=picker on:change=choose aria-label="what the ruling governs from now on"
                                title="attach the ruling to the scope whose work it governs, or to none, so that it governs the whole project"
                                on:keydown=move |ev| {
                                    if ev.key() == "Escape" {
                                        // Used here, so the panel leaves the key alone (`keys.rs`).
                                        ev.prevent_default();
                                        close();
                                    }
                                }
                                on:blur=move |_| open.set(false)>
                                <option value="" selected disabled>"choose…"</option>
                                {options}
                            </select>
                        </span>
                    }
                    .into_any(),
                }}
                {move || refusal.get().map(|e| view! { <span class="error">{e}</span> })}
            </FieldGroup>
        </div>
    }
}

/// The rows beneath the decision, as a card shows them beneath a decision's row: its comments, those
/// its moves wrote among them, worked from the keyboard as every thread is. No row restates the
/// decision, which the panel's head names, nor why it closed, which its record says: the closing move's row
/// says which move it was.
#[component]
fn DecisionThread(id: EntityId, me: EntityId) -> impl IntoView {
    let (retold, reply_ended) = (Some(decision_row::closing_row_of(id)), OnReplyEnded::given());
    let hooks = Hooks { retold, reply_ended, ..Hooks::default() };
    thread::rows_beneath(ThreadState::new(me), id, id, Models::one(Model::Decision), hooks)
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

    /// The value after "governs", and what follows it, as a reader sees them.
    #[test]
    fn a_ruling_governs_its_scope_or_the_whole_project_in_words_and_only_the_pages_own_offers_a_change() {
        let lozenge = |scope: EntityId| view! { <a>{format!("the scope {}", scope.to_bytes()[0])}</a> }.into_any();
        assert!(governed(Some(scope(1)), lozenge).to_html().contains(">the scope 101<"));
        let whole = governed(None, lozenge).to_html();
        assert!(whole.contains(">the whole project<") && !whole.contains("the scope"), "{whole}");
        assert_eq!((beside(true, false), beside(true, true)), (Beside::Change, Beside::Picker));
        for open in [false, true] {
            assert_eq!(beside(false, open), Beside::Nothing, "a ruling of another project has the value alone");
        }
    }

    #[test]
    fn the_picker_offers_the_whole_project_first_then_every_scope_without_what_the_ruling_governs() {
        let ordered = vec![(scope(1), "Cloud Hosting".to_string()), (scope(2), "Open Core".into())];
        let offered = |governs| reaches(governs, &ordered).into_iter().map(|r| (r.scope, r.label)).collect::<Vec<_>>();
        let whole = || (None, "no scope: the whole project".to_string());
        let (cloud, core) = ((Some(scope(1)), "Cloud Hosting".to_string()), (Some(scope(2)), "Open Core".to_string()));
        assert_eq!(offered(None), [cloud, core.clone()], "it governs the whole project already");
        assert_eq!(offered(Some(scope(1))), [whole(), core]);
        assert_eq!(offered(Some(scope(9))).len(), 3, "attached to a scope the page does not hold");
        // The first option of the picker, which chooses nothing, has the empty value.
        assert!(reaches(Some(scope(1)), &ordered).iter().all(|reach| !reach.value().is_empty()));
    }
}
