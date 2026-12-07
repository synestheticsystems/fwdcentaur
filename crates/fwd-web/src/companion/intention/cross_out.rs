//! Cross out…: crossing an intention out means one of two things, and the person says which, in
//! plain words, rather than meeting one bare ×: to withdraw it for every principal that holds it
//! (`fwd_core::intentions::withdraw`), or to take it off this session's principals alone and leave
//! it wherever else it is held (`fwd_core::intentions::unassign_from`). The row offers only the
//! choices the document's actions name, each in the words of its action, so that an intention in
//! another's words offers the second alone, and a choice offered alone is made already; under each,
//! the page says what it does. An optional reason goes with the choice made, its box labelled by
//! that action's prompt: as a withdrawal's reason, where an empty one takes the reason the document
//! gives, or as the removal's note. One button, named for the choice, commits it, with no second
//! confirmation; a refusal says why beneath it, and the choice and the reason stay. The person's
//! choice stays theirs: where the row stops offering it, as when the intention ends meanwhile, the
//! form says so and commits nothing rather than take up the other choice, and why each act sent from
//! the form failed stays in sight whichever is chosen. The page keeps a removal from the moment it
//! is sent (`removals.rs`), since the row can go before the person has seen what became of it.

use super::removals::{Removals, Standing};
use super::{placed, stamp, Offer, Unassign, Withdraw};
use crate::companion::follow::ReadCount;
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
    /// The choice as a form value and in the ids of its controls.
    fn key(self) -> &'static str {
        match self {
            Choice::NotMyIntention => "not-my-intention",
            Choice::NotForThisSession => "not-for-this-session",
        }
    }

    /// What the choice does, said under it.
    fn does(self) -> &'static str {
        match self {
            Choice::NotMyIntention => "Withdraw from every session that holds it.",
            Choice::NotForThisSession => "Keep it wherever else it is held.",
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

    /// What it is, sent, as said before why it failed.
    fn sent(self) -> &'static str {
        match self {
            Choice::NotMyIntention => "Withdrawing it everywhere",
            Choice::NotForThisSession => "Removing it from this session",
        }
    }
}

/// A choice the row offers, in the words of the document's action: the label that names it, and the
/// prompt that labels the box for why.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Offered {
    choice: Choice,
    label: String,
    prompt: String,
}

/// The choices a row offers, `withdraw` and `unassign` being its actions to withdraw the intention
/// and to take it off this session, where it has them.
fn offered(withdraw: Option<&Withdraw>, unassign: Option<&Unassign>) -> Vec<Offered> {
    let offer = |choice, offer: &Offer| Offered { choice, label: offer.label.clone(), prompt: offer.prompt.clone() };
    [
        withdraw.map(|w| offer(Choice::NotMyIntention, &w.offer)),
        unassign.map(|u| offer(Choice::NotForThisSession, &u.offer)),
    ]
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

/// The form's state apart from the reason the person types: their choice, in the words the row gave
/// it when they made it, and the withdrawal sent from the form, which the form keeps; the page keeps
/// a removal ([`Removals`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Form {
    picked: Option<Offered>,
    withdrawing: bool,
    withdrawal_failed: Option<String>,
}

/// Where a removal of the intention sent from this page stands, as the form reads it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Removing {
    sending: bool,
    failed: Option<String>,
}

/// What the form shows.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Shown {
    /// The person's choice, and whether the row still offers it.
    picked: Option<(Offered, bool)>,
    sending: bool,
    /// Why each act sent from the form failed, whichever choice is made now.
    failed: Vec<String>,
}

impl Form {
    /// The form as it opens on a row that offers `offered`: a choice offered alone is made already.
    fn opened(offered: &[Offered]) -> Form {
        let picked = match offered {
            [only] => Some(only.clone()),
            _ => None,
        };
        Form { picked, ..Form::default() }
    }

    /// What the form shows while the row offers `offered`, a removal sent from this page standing as
    /// `removing`: the choice made, kept whether the row offers it still or not, and every failure.
    fn shown(&self, offered: &[Offered], removing: &Removing) -> Shown {
        let picked = (self.picked.clone()).map(|p| {
            let still = offered.iter().any(|o| o.choice == p.choice);
            (p, still)
        });
        let failed = [
            self.withdrawal_failed.as_ref().map(|why| (Choice::NotMyIntention, why)),
            removing.failed.as_ref().map(|why| (Choice::NotForThisSession, why)),
        ];
        let failed = failed.into_iter().flatten().map(|(choice, why)| format!("{}: {why}", choice.sent())).collect();
        Shown { picked, sending: self.withdrawing || removing.sending, failed }
    }
}

/// The form that crosses out the intention `intention`, titled `title`, of the section `at` of the
/// document `doc`, offering to withdraw it as `withdraw` says and to remove it from this session as
/// `unassign` says, where the row offers each, `ended` saying whether it has ended. `close` puts the
/// row back at rest.
#[component]
pub fn CrossOut(
    doc: Signal<Option<Document>>,
    at: SectionAt,
    intention: EntityId,
    title: Signal<String>,
    withdraw: Signal<Option<Withdraw>>,
    unassign: Signal<Option<Unassign>>,
    ended: Signal<bool>,
    close: Callback<()>,
) -> impl IntoView {
    let removals = expect_context::<RwSignal<Removals>>();
    let count = expect_context::<Signal<ReadCount>>();
    let Connected(connected) = expect_context::<Connected>();
    let offers = Memo::new(move |_| withdraw.with(|w| unassign.with(|u| offered(w.as_ref(), u.as_ref()))));
    let form = RwSignal::new(Form::opened(&offers.get_untracked()));
    let reason = RwSignal::new(String::new());
    let removing = Memo::new(move |_| {
        removals.with(|r| match r.get(intention).map(|r| &r.standing) {
            Some(Standing::Sending) => Removing { sending: true, failed: None },
            Some(Standing::Failed(why)) => Removing { sending: false, failed: Some(format!("{why:#}")) },
            Some(Standing::Made { .. }) | None => Removing::default(),
        })
    });
    let shown = Memo::new(move |_| form.with(|f| offers.with(|o| removing.with(|r| f.shown(o, r)))));
    let sending = Memo::new(move |_| shown.with(|s| s.sending));
    let picked = Memo::new(move |_| shown.with(|s| s.picked.clone()));
    // The choice the row still offers, which the button commits.
    let committable =
        Memo::new(move |_| shown.with(|s| s.picked.as_ref().filter(|(_, still)| *still).map(|(p, _)| p.choice)));
    // The form closes once the person is done with it, and with it why a removal failed.
    let leave = move || {
        removals.try_update(|r| r.dismiss(intention));
        close.try_run(());
    };
    let commit = move || {
        if sending.get_untracked() || !connected.get_untracked() {
            return;
        }
        match committable.get_untracked() {
            Some(Choice::NotMyIntention) => {
                let Some(Withdraw { offer, default }) = withdraw.get_untracked() else { return };
                let why = withdrawal_reason(&reason.get_untracked(), default.as_deref());
                form.update(|f| {
                    f.withdrawing = true;
                    f.withdrawal_failed = None;
                });
                spawn_local(async move {
                    let outcome = withdraw_everywhere(intention, offer.by, &why).await;
                    form.try_update(|f| {
                        f.withdrawing = false;
                        f.withdrawal_failed = outcome.as_ref().err().map(|e| format!("{e:#}"));
                    });
                    if outcome.is_ok() {
                        leave();
                    }
                });
            }
            Some(Choice::NotForThisSession) => {
                let Some(Unassign { offer, from }) = unassign.get_untracked() else { return };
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
                    let outcome = take_off(intention, offer.by, &from, &note).await;
                    // A read begun from here on shows the session as the removal left it.
                    let Some(started) = count.try_with_untracked(|c| c.started) else { return };
                    removals.try_update(|r| r.end(intention, outcome, started));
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
                    <For each=move || offers.get() key=|offer| offer.choice children=move |offer: Offered| {
                        let choice = offer.choice;
                        let id = format!("{group}-{}", choice.key());
                        let does = format!("{id}-does");
                        view! {
                            <div class="crossout-option">
                                <input type="radio" id=id.clone() name=group.clone() value=choice.key() aria-describedby=does.clone()
                                    prop:checked=move || form.with(|f| f.picked.as_ref().is_some_and(|p| p.choice == choice))
                                    on:change={
                                        let offer = offer.clone();
                                        move |_| form.update(|f| f.picked = Some(offer.clone()))
                                    }
                                    on:keydown=|ev| {
                                        // Enter on a choice makes no commitment: the button
                                        // named for it does.
                                        if ev.key() == "Enter" {
                                            ev.prevent_default();
                                        }
                                    }/>
                                <span>
                                    <label for=id>{offer.label.clone()}</label>
                                    <small id=does>{choice.does()}</small>
                                </span>
                            </div>
                        }
                    }/>
                </div>
            </fieldset>
            {move || picked.get().map(|(picked, still)| {
                let gone = (!still).then(|| {
                    if ended.get() {
                        format!("This intention has ended meanwhile, so “{}” is no longer offered.", picked.label)
                    } else {
                        format!("“{}” is no longer offered for this intention.", picked.label)
                    }
                });
                view! {
                    {gone.map(|gone| view! { <p class="action-status" role="status">{gone}</p> })}
                    <div class="answer-form">
                        <label for=reason_id.clone()>{picked.prompt.clone()}</label>
                        <textarea id=reason_id.clone() rows=2 prop:value=move || reason.get()
                            on:input=move |ev| reason.set(event_target_value(&ev))></textarea>
                    </div>
                }
            })}
            <div class="record-footer">
                <button type="submit" class="btn crossout-submit"
                    disabled=move || committable.with(Option::is_none) || sending.get() || !connected.get()>
                    {move || {
                        let choice = picked.with(|p| p.as_ref().map(|(p, _)| p.choice));
                        choice.map_or("Cross out", |choice| choice.commit(sending.get()))
                    }}
                </button>
                <button type="button" class="btn subtle" disabled=move || sending.get() on:click=move |_| leave()>
                    "Cancel"
                </button>
            </div>
            {move || {
                shown.with(|s| s.failed.clone()).into_iter().map(|why| view! {
                    <p class="action-status error" role="status">{why}</p>
                }).collect::<Vec<_>>()
            }}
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

    fn offer(label: &str, prompt: &str) -> Offer {
        Offer { by: id(7), label: label.into(), prompt: prompt.into() }
    }

    fn withdraw() -> Withdraw {
        Withdraw { offer: offer("This is not my intention", "Why not mine"), default: Some("not my intention".into()) }
    }

    fn unassign() -> Unassign {
        Unassign { offer: offer("Not for this session", "Why not here"), from: vec![id(1)] }
    }

    /// Cross out… offers both choices, in their actions' words, where the row may withdraw the
    /// intention, and only to remove it from this session where it may not, as for an intention in
    /// another's words.
    #[test]
    fn cross_out_offers_only_the_choices_the_rows_actions_name_in_their_words() {
        let both = offered(Some(&withdraw()), Some(&unassign()));
        assert_eq!(
            both.iter().map(|o| o.choice).collect::<Vec<_>>(),
            [Choice::NotMyIntention, Choice::NotForThisSession]
        );
        assert_eq!((both[0].label.as_str(), both[0].prompt.as_str()), ("This is not my intention", "Why not mine"));
        let one = offered(None, Some(&unassign()));
        assert_eq!(one.iter().map(|o| o.choice).collect::<Vec<_>>(), [Choice::NotForThisSession]);
        assert!(offered(None, None).is_empty());
    }

    /// A choice offered alone from the start is made already; of two, none is.
    #[test]
    fn a_choice_offered_alone_from_the_start_is_made_already() {
        let one = offered(None, Some(&unassign()));
        assert_eq!(Form::opened(&one).picked.map(|p| p.choice), Some(Choice::NotForThisSession));
        let both = offered(Some(&withdraw()), Some(&unassign()));
        assert_eq!(Form::opened(&both).picked, None);
    }

    /// The person's choice stays theirs when the row stops offering it, as when the withdrawal they
    /// sent unconfirmed ended the intention in the page's own store: the form shows it as no longer
    /// offered, never the other choice in its place, even where that one is now offered alone.
    #[test]
    fn the_persons_choice_is_kept_when_the_row_stops_offering_it() {
        let both = offered(Some(&withdraw()), Some(&unassign()));
        let form = Form { picked: Some(both[0].clone()), ..Form::default() };
        let shown = form.shown(&both, &Removing::default());
        assert_eq!(shown.picked.map(|(p, still)| (p.choice, still)), Some((Choice::NotMyIntention, true)));
        let ended = offered(None, Some(&unassign()));
        let shown = form.shown(&ended, &Removing::default());
        assert_eq!(shown.picked.map(|(p, still)| (p.choice, still)), Some((Choice::NotMyIntention, false)));
    }

    /// Why a withdrawal failed stays in sight whichever choice is made now, beside why a removal
    /// failed, each saying which act it was; while either is being sent, the form is sending.
    #[test]
    fn why_a_withdrawal_failed_shows_whichever_choice_is_made() {
        let both = offered(Some(&withdraw()), Some(&unassign()));
        let dropped = "it may or may not have reached the daemon";
        let form = Form { picked: Some(both[1].clone()), withdrawing: false, withdrawal_failed: Some(dropped.into()) };
        let shown = form.shown(&both, &Removing::default());
        assert_eq!(shown.failed, [format!("Withdrawing it everywhere: {dropped}")]);
        assert!(!shown.sending);
        let removing = Removing { sending: false, failed: Some("refused".into()) };
        assert_eq!(
            form.shown(&both, &removing).failed,
            [format!("Withdrawing it everywhere: {dropped}"), "Removing it from this session: refused".to_string()]
        );
        assert!(form.shown(&both, &Removing { sending: true, failed: None }).sending);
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
