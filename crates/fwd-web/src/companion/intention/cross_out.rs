//! Cross out…: crossing an intention out means one of two things, and the person says which, in
//! plain words, rather than meeting one bare ×: "This is not my intention", which withdraws it for
//! every principal that holds it (`fwd_core::intentions::withdraw`), or "Not for this session",
//! which takes it off this session's principals alone and leaves it wherever else it is held
//! (`fwd_core::intentions::unassign_from`). The row offers only the choices the document's actions
//! name, so that an intention in another's words offers the second alone, and a choice offered
//! alone is made already. An optional reason goes with either: as a withdrawal's reason, where an
//! empty one takes the reason the document gives, or as the removal's note. One button, named for
//! the choice, commits it, with no second confirmation; a refusal says why beneath it, and the
//! choice and the reason stay. The page keeps a removal from the moment it is sent
//! (`removals.rs`), since the row can go before the person has seen what became of it.

use super::removals::{Removals, Standing};
use super::{placed, stamp, Unassign, Withdraw};
use crate::companion::section::SectionAt;
use crate::companion::Connected;
use crate::session;
use ankurah::EntityId;
use fwd_core::intentions;
use fwd_core::session_view::Document;
use leptos::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::spawn_local;

/// What crossing the intention out means.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Choice {
    NotMyIntention,
    NotForThisSession,
}

impl Choice {
    /// The choice in the person's words, and what it does.
    fn words(self) -> (&'static str, &'static str) {
        match self {
            Choice::NotMyIntention => ("This is not my intention", "Withdraw from every session that holds it."),
            Choice::NotForThisSession => ("Not for this session", "Keep it wherever else it is held."),
        }
    }

    /// What the button that commits it says, and says while it is being sent.
    fn commit(self, sending: bool) -> &'static str {
        match (self, sending) {
            (Choice::NotMyIntention, false) => "Withdraw everywhere",
            (Choice::NotMyIntention, true) => "Withdrawing…",
            (Choice::NotForThisSession, false) => "Remove from this session",
            (Choice::NotForThisSession, true) => "Removing…",
        }
    }
}

/// The choices a row offers, `withdraw` and `unassign` being its actions to withdraw the intention
/// and to take it off this session, where it has them.
fn choices(withdraw: Option<&Withdraw>, unassign: Option<&Unassign>) -> Vec<Choice> {
    [withdraw.map(|_| Choice::NotMyIntention), unassign.map(|_| Choice::NotForThisSession)]
        .into_iter()
        .flatten()
        .collect()
}

/// The reason a withdrawal gives: what the person `typed`, or where they typed nothing, the
/// document's `default`; nothing where there is none, which fwd refuses, saying that an intention is
/// withdrawn with a reason.
fn withdrawal_reason(typed: &str, default: Option<&str>) -> String {
    if typed.trim().is_empty() {
        return default.unwrap_or_default().to_string();
    }
    typed.to_string()
}

/// The form that crosses out the intention `intention`, titled `title`, of the section `at` of the
/// document `doc`, offering to withdraw it as `withdraw` says and to remove it from this session as
/// `unassign` says, where the row offers each. `close` puts the row back at rest.
#[component]
pub fn CrossOut(
    doc: Signal<Option<Document>>,
    at: SectionAt,
    intention: EntityId,
    title: Signal<String>,
    withdraw: Signal<Option<Withdraw>>,
    unassign: Signal<Option<Unassign>>,
    close: Callback<()>,
) -> impl IntoView {
    let removals = expect_context::<RwSignal<Removals>>();
    let Connected(connected) = expect_context::<Connected>();
    let offered = Memo::new(move |_| withdraw.with(|w| unassign.with(|u| choices(w.as_ref(), u.as_ref()))));
    let picked = RwSignal::new(None::<Choice>);
    // A choice offered alone is made already; one no longer offered is not made.
    let choice = Memo::new(move |_| {
        offered.with(|offered| match offered.as_slice() {
            [only] => Some(*only),
            _ => picked.get().filter(|p| offered.contains(p)),
        })
    });
    let reason = RwSignal::new(String::new());
    let withdrawing = RwSignal::new(false);
    let withdrawal_failed = RwSignal::new(None::<String>);
    // The page's removal of the intention, where one is kept: whether it is being sent, and why it
    // failed.
    let removal = Memo::new(move |_| {
        removals.with(|r| match &r.get(intention)?.standing {
            Standing::Sending => Some((true, None)),
            Standing::Failed(why) => Some((false, Some(format!("{why:#}")))),
            Standing::Made => None,
        })
    });
    let sending = Signal::derive(move || withdrawing.get() || removal.with(|r| r.as_ref().is_some_and(|(s, _)| *s)));
    let why = move || match choice.get()? {
        Choice::NotMyIntention => withdrawal_failed.get(),
        Choice::NotForThisSession => removal.get().and_then(|(_, why)| why),
    };
    // The form closes once the person is done with it, and with it why a removal failed.
    let leave = move || {
        removals.try_update(|r| r.dismiss(intention));
        close.try_run(());
    };
    let commit = move || {
        if sending.get_untracked() || !connected.get_untracked() {
            return;
        }
        match choice.get_untracked() {
            Some(Choice::NotMyIntention) => {
                let Some(Withdraw { by, default }) = withdraw.get_untracked() else { return };
                let why = withdrawal_reason(&reason.get_untracked(), default.as_deref());
                withdrawing.set(true);
                withdrawal_failed.set(None);
                spawn_local(async move {
                    let outcome = withdraw_everywhere(intention, by, &why).await;
                    withdrawing.try_set(false);
                    match outcome {
                        Ok(()) => leave(),
                        Err(e) => {
                            withdrawal_failed.try_set(Some(format!("{e:#}")));
                        }
                    }
                });
            }
            Some(Choice::NotForThisSession) => {
                let Some(Unassign { by, from }) = unassign.get_untracked() else { return };
                let note = reason.get_untracked();
                let listed: Vec<EntityId> = doc.with_untracked(|d| {
                    let section = d.as_ref().and_then(|d| at.find(d));
                    section.map(|s| s.records.iter().map(|r| r.id).collect()).unwrap_or_default()
                });
                let given = Some(note.trim()).filter(|n| !n.is_empty()).map(str::to_string);
                let started = removals.try_update(|r| {
                    let place = r.place_of(at, listed, intention);
                    r.start(intention, place, title.get_untracked(), given)
                });
                if started != Some(true) {
                    return;
                }
                spawn_local(async move {
                    let outcome = take_off(intention, by, &from, &note).await;
                    removals.try_update(|r| r.end(intention, outcome));
                });
            }
            None => {}
        }
    };
    let choices_at = NodeRef::<leptos::html::Div>::new();
    // The keyboard goes to the first choice once the form is drawn.
    request_animation_frame(move || {
        let first = choices_at.try_get_untracked().flatten().and_then(|c| c.query_selector("input").ok().flatten());
        if let Some(first) = first.and_then(|f| f.dyn_into::<web_sys::HtmlElement>().ok()) {
            let _ = first.focus();
        }
    });
    let group = format!("cross-out-{}", intention.to_base64());
    let reason_id = format!("{group}-reason");
    view! {
        <form class="crossout-form"
            on:submit=move |ev| {
                ev.prevent_default();
                commit();
            }
            on:keydown=move |ev| {
                if ev.key() == "Escape" && !ev.is_composing() && !sending.get_untracked() {
                    ev.prevent_default();
                    leave();
                }
            }>
            <fieldset>
                <legend>"Cross out this intention"</legend>
                <div node_ref=choices_at>
                    <For each=move || offered.get() key=|choice| *choice children=move |offer| {
                        let (said, does) = offer.words();
                        view! {
                            <label class="crossout-option">
                                <input type="radio" name=group.clone() prop:checked=move || choice.get() == Some(offer)
                                    on:change=move |_| picked.set(Some(offer))
                                    on:keydown=|ev| {
                                        // Enter on a choice makes no commitment: the button
                                        // named for it does.
                                        if ev.key() == "Enter" {
                                            ev.prevent_default();
                                        }
                                    }/>
                                <span>{said}<small>{does}</small></span>
                            </label>
                        }
                    }/>
                </div>
            </fieldset>
            <div class="answer-form">
                <label for=reason_id.clone()>"Reason" <span class="muted">" (optional)"</span></label>
                <textarea id=reason_id rows=2 prop:value=move || reason.get()
                    on:input=move |ev| reason.set(event_target_value(&ev))></textarea>
            </div>
            <div class="record-footer">
                <button type="submit" class="btn crossout-submit"
                    disabled=move || choice.with(Option::is_none) || sending.get() || !connected.get()>
                    {move || choice.get().map_or("Cross out", |c| c.commit(sending.get()))}
                </button>
                <button type="button" class="btn subtle" disabled=move || sending.get() on:click=move |_| leave()>
                    "Cancel"
                </button>
            </div>
            {move || why().map(|why| view! { <p class="action-status error" role="status">{why}</p> })}
        </form>
    }
}

/// Withdraws the intention `intention` as `by`, saying `why`, once the daemon has it.
async fn withdraw_everywhere(intention: EntityId, by: EntityId, why: &str) -> anyhow::Result<()> {
    let (there, record) = placed(intention).await?;
    session::while_writing(intentions::withdraw(&there, by, &record, why, None, None)).await?;
    stamp(there, by);
    Ok(())
}

/// Takes the intention `intention` off `from`, the principals of the session's own thread that
/// hold it, as `by`, with `note`, once the daemon has it.
async fn take_off(intention: EntityId, by: EntityId, from: &[EntityId], note: &str) -> anyhow::Result<()> {
    let (there, record) = placed(intention).await?;
    let taken_off = session::while_writing(intentions::unassign_from(&there, by, &record, from, Some(note))).await?;
    if !taken_off.is_empty() {
        stamp(there, by);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(n: u8) -> EntityId {
        EntityId::from_bytes([n; 32])
    }

    /// Cross out… offers both choices where the row may withdraw the intention, and only to remove
    /// it from this session where the row may not, as for an intention in another's words.
    #[test]
    fn cross_out_offers_only_the_choices_the_rows_actions_name() {
        let withdraw = Withdraw { by: id(7), default: Some("not my intention".into()) };
        let unassign = Unassign { by: id(7), from: vec![id(1)] };
        assert_eq!(choices(Some(&withdraw), Some(&unassign)), [Choice::NotMyIntention, Choice::NotForThisSession]);
        assert_eq!(choices(None, Some(&unassign)), [Choice::NotForThisSession]);
        assert_eq!(choices(None, None), []);
    }

    /// A withdrawal with no reason typed gives the reason the document gives for none; one typed
    /// is given as typed; with neither, it gives none, for fwd to refuse.
    #[test]
    fn a_withdrawal_with_no_reason_typed_gives_the_documents_default() {
        assert_eq!(withdrawal_reason(" \n", Some("not my intention")), "not my intention");
        assert_eq!(withdrawal_reason("I meant the list page.", Some("not my intention")), "I meant the list page.");
        assert_eq!(withdrawal_reason("", None), "");
    }
}
