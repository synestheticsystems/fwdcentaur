//! The moves of a decision, as the page's buttons: accept or reject a proposal, supersede or repeal a
//! ruling in force ([`offers`]). Each asks first for the reason it keeps as a comment on the decision,
//! and a supersession for the ruling that takes its place too, in a form that opens beneath the
//! buttons. They stand under the head of a decision's panel, as a task's do under its head, and in a
//! card's own row where the card is about a decision.

use crate::session::{self, graph};
use crate::thread::unsent::Apart;
use crate::{keys, store};
use ankurah::EntityId;
use fwd_core::model::DecisionStatus;
use fwd_core::ops;
use fwd_core::rules::DecisionMove;
use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

/// A move offered on a decision, and whether its button is the page's primary one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Offer {
    mv: DecisionMove,
    primary: bool,
}

impl Offer {
    /// The classes of the move's button: the page's own buttons, as a task's panel draws Approve
    /// and Reject, so a move reads as one. Drawn as small grey words, as a row's "comment" is,
    /// they read as part of the line before them, and Daniel found nothing there to accept a
    /// proposal with (2026-09-28).
    fn class(self) -> &'static str {
        if self.primary {
            "btn primary"
        } else {
            "btn"
        }
    }
}

/// The moves offered on a decision in `status`, in the order its buttons show: Accept (the
/// primary one) and Reject on a proposal, Supersede and Repeal on a ruling in force, and none on a
/// decision that has closed or whose status cannot be read, or that is not known to be the page's
/// project's (`is_this_projects`), since the page's writes go to that project and the core refuses
/// them on another's.
fn offers(status: Option<DecisionStatus>, is_this_projects: bool) -> Vec<Offer> {
    if !is_this_projects {
        return Vec::new();
    }
    [DecisionMove::Accept, DecisionMove::Reject, DecisionMove::Supersede, DecisionMove::Repeal]
        .into_iter()
        .filter(|mv| Some(mv.moves_from()) == status)
        .map(|mv| Offer { mv, primary: mv == DecisionMove::Accept })
        .collect()
}

/// The form of a move that waits for its reason, and for a supersession for the ruling that takes the
/// decision's place. Both belong to one opening of the form, so that it never keeps a choice it no longer
/// shows.
#[derive(Clone, Copy)]
struct MoveForm {
    /// The move the form is open for; none while it is closed.
    mv: RwSignal<Option<DecisionMove>>,
    note: RwSignal<String>,
    successor: RwSignal<Option<EntityId>>,
}

impl MoveForm {
    fn new() -> MoveForm {
        MoveForm { mv: RwSignal::new(None), note: RwSignal::new(String::new()), successor: RwSignal::new(None) }
    }

    /// Opens the form for `mv`, from nothing. Open for it already, it keeps what is written in it: the move's
    /// button stands above the form with the word of the form's own, and a press of the one for the other
    /// must cost nothing.
    fn open(self, mv: DecisionMove) {
        if self.mv.get_untracked() != Some(mv) {
            self.start(Some(mv));
        }
    }

    /// Closes the form, cancelled or its move made.
    fn close(self) {
        self.start(None);
    }

    fn start(self, mv: Option<DecisionMove>) {
        self.mv.try_set(mv);
        self.note.try_set(String::new());
        self.successor.try_set(None);
    }
}

/// The buttons of the moves that the decision `id` takes from `me`, with the form that the chosen one
/// opens. Why a move was refused goes to `report`, and `made` is told of one that was made.
pub fn controls(id: EntityId, me: EntityId, report: Callback<String>, made: Option<Callback<()>>) -> impl IntoView {
    // Changes only when the decision arrives or goes; what is read of it below redraws on its own.
    let decision = Memo::new(move |_| store::decision(id));
    let form = MoveForm::new();
    let MoveForm { mv: pending, note, successor } = form;
    let unsent = Apart::new();
    let apply = move || {
        let Some(mv) = pending.get_untracked() else { return };
        let why = note.get_untracked();
        if why.trim().is_empty() {
            report.run("say why: the reason is kept as a comment on the decision".into());
            return;
        }
        let new = successor.get_untracked();
        spawn_local(async move {
            let done = match (mv, new) {
                (DecisionMove::Supersede, Some(new)) => {
                    session::while_writing(ops::supersede_decision(&graph(), me, id, new, &why)).await
                }
                (DecisionMove::Supersede, None) => Err(anyhow::anyhow!("choose the ruling that replaces it")),
                _ => session::while_writing(ops::move_decision(&graph(), me, id, mv, &why)).await.map(|_| ()),
            };
            match done {
                Ok(()) => {
                    session::wrote(me);
                    form.close();
                    if let Some(made) = made {
                        made.try_run(());
                    }
                }
                Err(e) => {
                    // The form cancelled meanwhile has dropped its note.
                    let held = (pending.try_get_untracked().flatten() == Some(mv)).then_some(note);
                    if let Some(reason) = unsent.put_back(held, why, e.to_string()) {
                        report.try_run(reason);
                    }
                }
            }
        });
    };
    let buttons = move || {
        let offered =
            decision.get().map(|(d, _)| offers(d.status().ok(), store::is_this_projects(&d))).unwrap_or_default();
        (!offered.is_empty()).then(|| {
            let offered = offered
                .into_iter()
                .map(
                    |o| view! { <button class=o.class() on:click=move |_| form.open(o.mv)>{move_label(o.mv)}</button> },
                )
                .collect::<Vec<_>>();
            view! { <div class="actions">{offered}</div> }
        })
    };
    let fields = move || {
        let mv = pending.get()?;
        let others = move || {
            store::decisions()
                .into_iter()
                .filter(|(d, _)| d.id() != id && d.status().ok() == Some(DecisionStatus::Accepted))
                .map(|(d, title)| {
                    let label = format!("D{} {}", d.number().unwrap_or(0), title.title().unwrap_or_default());
                    let chosen = successor.get_untracked() == Some(d.id());
                    view! { <option value=d.id().to_base64() selected=chosen>{label}</option> }
                })
                .collect::<Vec<_>>()
        };
        // The select shows the successor the move will use, and nothing else.
        let pick = (mv == DecisionMove::Supersede).then(|| {
            view! {
                <select prop:value=move || successor.get().map(|d| d.to_base64()).unwrap_or_default()
                    on:change=move |ev| successor.set(event_target_value(&ev).parse().ok())>
                    <option value="" selected=move || successor.get().is_none()>"replaced by…"</option>
                    {others}
                </select>
            }
        });
        Some(view! {
            <div class="note-box move-form">
                {pick}
                <input type="text" placeholder=format!("why it is {} (kept as a comment)", mv.participle())
                    prop:value=move || note.get()
                    on:input=move |ev| note.set(event_target_value(&ev))
                    on:keydown=move |ev| {
                        if keys::is_send(&ev) {
                            ev.prevent_default();
                            apply();
                        } else if ev.key() == "Escape" {
                            // Used here, so the panel leaves the key alone (`keys.rs`).
                            ev.prevent_default();
                            form.close();
                        }
                    }/>
                <button class="btn primary" on:click=move |_| apply()>{move_label(mv)}</button>
                <button class="btn subtle" on:click=move |_| form.close()>"Cancel"</button>
            </div>
        })
    };
    view! {
        {buttons}
        {fields}
        {unsent.view()}
    }
}

fn move_label(mv: DecisionMove) -> &'static str {
    match mv {
        DecisionMove::Accept => "Accept",
        DecisionMove::Reject => "Reject",
        DecisionMove::Supersede => "Supersede",
        DecisionMove::Repeal => "Repeal",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_proposal_offers_accept_and_reject_as_buttons_and_a_ruling_in_force_supersede_and_repeal() {
        use DecisionMove::*;
        use DecisionStatus::*;
        let buttons = |status| offers(Some(status), true).into_iter().map(|o| (o.mv, o.class())).collect::<Vec<_>>();
        assert_eq!(buttons(Proposed), vec![(Accept, "btn primary"), (Reject, "btn")]);
        assert_eq!(buttons(Accepted), vec![(Supersede, "btn"), (Repeal, "btn")]);
        for closed in [Rejected, Superseded, Repealed] {
            assert!(buttons(closed).is_empty(), "a {closed} decision offers no move");
        }
        assert!(offers(None, true).is_empty(), "nor does one whose status cannot be read");
        for open in [Proposed, Accepted] {
            assert!(offers(Some(open), false).is_empty(), "nor does an {open} decision not known to be the project's");
        }
    }

    /// A reason is written and the button that opened the form is pressed again: the reason stays, and for a
    /// supersession the ruling chosen. Another move's button, or Cancel and the same button, starts from
    /// nothing.
    #[test]
    fn a_second_press_on_a_moves_button_keeps_the_reason_and_the_successor() {
        use DecisionMove::*;
        let owner = Owner::new();
        owner.set();
        let form = MoveForm::new();
        let held = || (form.mv.get(), form.note.get(), form.successor.get());
        let successor = EntityId::from_bytes([7; 32]);
        let write = || {
            form.open(Supersede);
            form.note.set("The office asked for meters.".into());
            form.successor.set(Some(successor));
        };
        write();
        form.open(Supersede);
        assert_eq!(held(), (Some(Supersede), "The office asked for meters.".into(), Some(successor)));
        form.open(Repeal);
        assert_eq!(held(), (Some(Repeal), String::new(), None));
        write();
        form.close();
        assert_eq!(held(), (None, String::new(), None));
        form.open(Supersede);
        assert_eq!(held(), (Some(Supersede), String::new(), None));
    }
}
