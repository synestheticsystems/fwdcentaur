//! An intention's row in the companion view, and what the person does with it from there: tell the
//! agents that hold it where it is wrong, correct its title, or cross it out, without leaving the
//! view beside the chat. The list keeps titles alone, and every control lives in the opened row:
//! under the intention's words, Respond, the main act (`respond.rs`); then, quieter, Edit title,
//! which edits the title where it stands (`retitle.rs`), and Cross out…, which asks whether the
//! intention is not the person's at all or only not this session's (`cross_out.rs`); its short id
//! at the right. Which of them a row offers, as which of the person's principals each acts, and the
//! words that name each and label its box come from the actions the document lists for it
//! ([`Offers`]), so that the page restates neither the rules that decide them nor their wording.
//! Each act is fwd's own (`fwd_core::intentions`), made as the document's principal in the
//! intention's project, through the app's write path (`session::while_writing`), and each writes a
//! comment that tells the agents holding the intention what was done; where what the person is told
//! differs for a write the connection's drop left unconfirmed and one refused, [`write`] tells the
//! two apart. An intention that has ended is struck through, its document's lines saying how and
//! that it stays on the session until taken off; one the person removed from this session leaves
//! the document, and the page keeps the removal where its row stood (`removals.rs`). A control the
//! person opened stays open, with what they wrote, when the intention changes meanwhile, and says
//! what it can no longer do.

mod cross_out;
mod removals;
mod respond;
mod retitle;

pub use removals::{RemovalReceipt, Removals};

use super::record::{Head, Words};
use crate::fmt::CopyId;
use crate::session::{self, graph};
use ankurah::EntityId;
use anyhow::bail;
use cross_out::CrossOut;
use fwd_core::intentions::IntentionParts;
use fwd_core::model::PlacementView;
use fwd_core::ops::and_list;
use fwd_core::project_graph::{Followed, ProjectGraph, ProjectGraphError};
use fwd_core::session_view::{Act, Action, Document, ListKind, Row, Tone};
use leptos::prelude::*;
use respond::Respond;
use retitle::Retitle;
use std::future::Future;
use wasm_bindgen_futures::spawn_local;

/// What the person can do with an intention from its row, as the actions the document lists for it
/// say them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Offers {
    respond: Option<Offer>,
    retitle: Option<Offer>,
    withdraw: Option<Withdraw>,
    unassign: Option<Unassign>,
}

/// An act a row offers: the person's principal it acts as, and, as the document words them, the
/// label that names it and the prompt that labels the box the person types its text in.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Offer {
    by: EntityId,
    label: String,
    prompt: String,
}

/// The intention withdrawn, for every principal that holds it, with `default` as the reason where
/// the person gives none.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Withdraw {
    offer: Offer,
    default: Option<String>,
}

/// The intention taken off `from`, the principals of the session's own thread that hold it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Unassign {
    offer: Offer,
    from: Vec<EntityId>,
}

impl Offers {
    /// What `actions`, a row's, offer.
    fn of(actions: &[Action]) -> Offers {
        let mut offers = Offers::default();
        for action in actions {
            let offer = Offer {
                by: action.by,
                label: action.label.clone(),
                prompt: action.input.as_ref().map(|input| input.prompt.clone()).unwrap_or_default(),
            };
            match &action.act {
                Act::Respond => offers.respond = Some(offer),
                Act::Retitle => offers.retitle = Some(offer),
                Act::Withdraw => {
                    let default = action.input.as_ref().and_then(|input| input.default.clone());
                    offers.withdraw = Some(Withdraw { offer, default });
                }
                Act::Unassign { from } => offers.unassign = Some(Unassign { offer, from: from.clone() }),
                Act::Answer => {}
            }
        }
        offers
    }

    /// Whether the row offers Cross out…: either of its two choices.
    fn crosses_out(&self) -> bool {
        self.withdraw.is_some() || self.unassign.is_some()
    }
}

/// What the person is doing with the row, beyond writing a response, which stays as it is
/// meanwhile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Doing {
    Nothing,
    Retitling,
    CrossingOut,
}

/// The intention `id` of the section `section` of the document `doc`, as `row`, which the record
/// looked up there, says it, open from the start when `opened`.
#[component]
pub fn Intention(
    doc: Signal<Option<Document>>,
    section: ListKind,
    id: EntityId,
    row: Memo<Option<Row>>,
    opened: bool,
) -> impl IntoView {
    let offers = Memo::new(move |_| row.with(|r| r.as_ref().map(|r| Offers::of(&r.actions)).unwrap_or_default()));
    let ended = Memo::new(move |_| {
        row.with(|r| r.as_ref().is_some_and(|r| r.tags.iter().any(|t| t.tone == Some(Tone::Ended))))
    });
    let title = Memo::new(move |_| row.with(|r| r.as_ref().map(|r| r.title.clone()).unwrap_or_default()));
    let holders = Memo::new(move |_| row.with(|r| r.as_ref().map(holders_of).unwrap_or_default()));
    let respond = Memo::new(move |_| offers.with(|o| o.respond.clone()));
    let retitle = Memo::new(move |_| offers.with(|o| o.retitle.clone()));
    let crosses_out = Memo::new(move |_| offers.with(Offers::crosses_out));
    // What the person opened stays open until they close it, whatever the document offers meanwhile.
    let doing = RwSignal::new(Doing::Nothing);
    // What the person's last act on the title did, said under the row until they act again.
    let said = RwSignal::new(None::<String>);
    let edit = NodeRef::<leptos::html::Button>::new();
    let cross = NodeRef::<leptos::html::Button>::new();
    // Back at rest, the keyboard returns to the button that left it.
    let back_from = move |was: NodeRef<leptos::html::Button>| {
        doing.set(Doing::Nothing);
        request_animation_frame(move || {
            if let Some(button) = was.try_get_untracked().flatten() {
                let _ = button.focus();
            }
        });
    };
    let begin = move |what: Doing| {
        said.set(None);
        doing.set(what);
    };
    view! {
        <li class="record intention-row" class:ended=move || ended.get()>
            // The editor opens on the offer as it stood, and says so where the row offers it no more.
            {move || (doing.get() == Doing::Retitling).then(|| retitle.get_untracked()).flatten().map(|offer| {
                view! {
                    <Retitle intention=id offer=offer offered=Signal::derive(move || retitle.with(Option::is_some))
                        ended=ended.into() holders=holders.into() said=said close=Callback::new(move |()| back_from(edit))/>
                }
            })}
            <details open=opened>
                <Head doc=doc row=row section=section hidden=Signal::derive(move || doing.get() == Doing::Retitling)/>
                <div class="record-body">
                    <Words row=row/>
                    // Hidden rather than taken away while the person does something else, so that
                    // what they were writing stays.
                    {move || respond.get().map(|offer| view! {
                        <div hidden=move || doing.get() != Doing::Nothing>
                            <Respond intention=id offer=offer holders=holders.into()/>
                        </div>
                    })}
                    {move || (doing.get() == Doing::CrossingOut).then(|| {
                        let withdraw = Signal::derive(move || offers.with(|o| o.withdraw.clone()));
                        let unassign = Signal::derive(move || offers.with(|o| o.unassign.clone()));
                        view! {
                            <CrossOut doc=doc section=section intention=id title=title.into() withdraw=withdraw unassign=unassign
                                ended=ended.into() close=Callback::new(move |()| back_from(cross))/>
                        }
                    })}
                    {move || said.get().map(|said| view! { <p class="action-status" role="status">{said}</p> })}
                    <div class="intention-tools">
                        {move || (doing.get() == Doing::Nothing).then(|| view! {
                            <div class="intention-buttons">
                                {move || retitle.get().map(|offer| view! {
                                    <button type="button" class="btn subtle" node_ref=edit
                                        on:click=move |_| begin(Doing::Retitling)>{offer.label}</button>
                                })}
                                {move || crosses_out.get().then(|| view! {
                                    <button type="button" class="btn subtle" node_ref=cross
                                        on:click=move |_| begin(Doing::CrossingOut)>"Cross out…"</button>
                                })}
                            </div>
                        })}
                        <CopyId id=id/>
                    </div>
                </div>
            </details>
        </li>
    }
}

/// The names of the session's principals that hold the intention of `row`, as the document gives
/// them; empty where it names none.
fn holders_of(row: &Row) -> Vec<String> {
    row.holders.clone().unwrap_or_default()
}

/// What an act on an intention says once the daemon has it, `done`, and whom its comment reached:
/// `holders`, the session's principals that hold the intention, as the document names them, and
/// whoever else holds it, in other sessions, whom the page cannot name.
fn sent_to(done: &str, holders: &[String]) -> String {
    match holders {
        [] => format!("{done} · sent to whoever holds it."),
        named => format!("{done} · sent to {} and whoever else holds it.", and_list(named)),
    }
}

/// The intention `id`, followed wherever it is placed, and the graph of its project, where every
/// act on it is made, as the document's actions name the person's principal there.
async fn placed(id: EntityId) -> anyhow::Result<(ProjectGraph, (PlacementView, IntentionParts))> {
    match graph().follow::<(PlacementView, IntentionParts)>(id).await? {
        Followed::Held { found, .. } => Ok((graph().graph_of(&found.0)?, found)),
        Followed::NotHeld => bail!("this page finds no such intention, so nothing was sent"),
    }
}

/// How an act on an intention, written through the app's write path, ended.
#[derive(Debug)]
enum Written<T> {
    /// The daemon has it: what the act answered.
    Confirmed(T),
    /// The connection to the daemon dropped while it was written, so the daemon may have it or not,
    /// whether the act was made in the page's own store or failed there.
    Unconfirmed,
    /// Nothing was written, for this reason: the act was refused, or the connection was lost before
    /// it began.
    Failed(anyhow::Error),
}

/// Writes `act`, an act on an intention, through the app's write path (`session::while_writing`),
/// telling a write the connection's drop left unconfirmed from one refused ([`written`]).
async fn write<T>(act: impl Future<Output = anyhow::Result<T>>) -> Written<T> {
    let mut made = None;
    let done = session::while_writing(async {
        let done = act.await;
        made = Some(done.as_ref().map(|_| ()).map_err(|why| format!("{why:#}")));
        done
    })
    .await;
    written(made, done)
}

/// How a write ended, from what the act itself answered, `made`, none where the write never began,
/// and what the write as a whole answered, `done`, which says otherwise only when the connection to
/// the daemon dropped while it ran, a reason the write path keeps to itself: confirmed; unconfirmed,
/// where the act was made, or failed with the connection gone, since the daemon may have it all the
/// same; else failed, as the act or the write said. On a server's page the graph holds the act to the
/// connection, and the act itself then answers that it may not have reached the server
/// (`ProjectGraphError::MayNotHaveReached`): unconfirmed too, and no refusal.
fn written<T>(made: Option<Result<(), String>>, done: anyhow::Result<T>) -> Written<T> {
    match (made, done) {
        (_, Ok(answered)) => Written::Confirmed(answered),
        (Some(Ok(())), Err(_)) => Written::Unconfirmed,
        (Some(Err(own)), Err(why)) if own != format!("{why:#}") => Written::Unconfirmed,
        (_, Err(why)) if matches!(why.downcast_ref(), Some(ProjectGraphError::MayNotHaveReached(_))) => {
            Written::Unconfirmed
        }
        (_, Err(why)) => Written::Failed(why),
    }
}

/// Records that `by` wrote just now, as `session::wrote` records it, for a principal of another
/// project than the page's: `by` is the person's principal in the intention's project, and
/// `session::wrote` looks the principal up in the page's own project, where it finds none, so the
/// stamp is made here in `there`, the intention's project. The act stands whatever becomes of the
/// stamp, so one that fails is logged.
fn stamp(there: ProjectGraph, by: EntityId) {
    spawn_local(async move {
        if let Err(e) = session::write(fwd_core::dormancy::wrote(&there, by)).await {
            tracing::warn!("could not record that {} wrote from this page: {e}", by.to_base64());
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use ankurah::error::MutationError;
    use anyhow::anyhow;
    use fwd_core::session_view::{Input, RowKind};

    fn id(n: u8) -> EntityId {
        EntityId::from_bytes([n; 32])
    }

    const BY: u8 = 7;

    fn action(act: Act, label: &str, prompt: &str, default: Option<&str>) -> Action {
        let input = Input { prompt: prompt.into(), multiline: true, default: default.map(str::to_string) };
        Action { label: label.into(), args: Vec::new(), input: Some(input), act, by: id(BY) }
    }

    fn offer(label: &str, prompt: &str) -> Offer {
        Offer { by: id(BY), label: label.into(), prompt: prompt.into() }
    }

    fn respond() -> Action {
        action(Act::Respond, "Respond", "Your response", None)
    }

    fn unassign() -> Action {
        action(Act::Unassign { from: vec![id(1), id(2)] }, "Not for this session", "Why not here", None)
    }

    /// An intention in the person's own words offers every act, each as the principal its action
    /// names and in the words its action gives, the withdrawal with the reason the document gives
    /// for none, and the removal from the principals it names; one in another's words offers only
    /// to respond and to remove it from this session, so that Cross out… shows that one choice; a
    /// row with no action offers nothing.
    #[test]
    fn a_row_offers_what_its_actions_name_in_their_words_and_nothing_else() {
        let own = [
            respond(),
            action(Act::Retitle, "Edit title", "Title", None),
            action(Act::Withdraw, "This is not my intention", "Why not mine", Some("not my intention")),
            unassign(),
        ];
        let unassigning =
            Some(Unassign { offer: offer("Not for this session", "Why not here"), from: vec![id(1), id(2)] });
        assert_eq!(
            Offers::of(&own),
            Offers {
                respond: Some(offer("Respond", "Your response")),
                retitle: Some(offer("Edit title", "Title")),
                withdraw: Some(Withdraw {
                    offer: offer("This is not my intention", "Why not mine"),
                    default: Some("not my intention".into()),
                }),
                unassign: unassigning.clone(),
            }
        );
        let theirs = Offers::of(&[respond(), unassign()]);
        assert_eq!(
            theirs,
            Offers { respond: Some(offer("Respond", "Your response")), unassign: unassigning, ..Offers::default() }
        );
        assert!(theirs.crosses_out());
        let nothing = Offers::of(&[]);
        assert!(nothing == Offers::default() && !nothing.crosses_out());
        let answer = action(Act::Answer, "Answer", "Your answer", None);
        assert_eq!(Offers::of(&[answer]), Offers::default(), "an answer is no intention's act");
    }

    /// Whom an act's line names comes from the row: every holder the document names on it, in the
    /// document's order, and no one where it names none.
    #[test]
    fn an_intentions_holders_are_those_its_row_names_in_their_order() {
        let row = |holders: Option<Vec<String>>| Row {
            id: id(1),
            kind: RowKind::Intention,
            title: String::new(),
            title_is_cut: false,
            priority: None,
            about: None,
            agent: None,
            hold_reason: None,
            tags: Vec::new(),
            age: None,
            lines: Vec::new(),
            attribution: None,
            holders,
            path: None,
            actions: Vec::new(),
        };
        let named = ["lead-sam", "lead-ines"].map(String::from).to_vec();
        assert_eq!(holders_of(&row(Some(named.clone()))), named);
        assert_eq!(holders_of(&row(None)), Vec::<String>::new());
    }

    /// The line an act ends with names the session's principals that hold the intention, and never
    /// says they are all it reached, since the comment reaches whoever else holds it too; with none
    /// named, it names no one.
    #[test]
    fn an_acts_line_names_the_sessions_holders_without_claiming_they_are_all_it_reached() {
        let named = ["lead-sam", "lead-ines"].map(String::from);
        let line = sent_to("Recorded here", &named);
        assert!(line.contains("lead-sam") && line.contains("lead-ines"), "{line}");
        assert!(line.ends_with("and whoever else holds it."), "the holders it names are not all it reached: {line}");
        let unnamed = sent_to("Recorded here", &[]);
        assert_eq!(unnamed, "Recorded here · sent to whoever holds it.");
    }

    /// A write is confirmed once the write path says so; where the connection dropped while it ran,
    /// whether the act was made or failed, it is unconfirmed, never a refusal, also where the act
    /// itself answers so, as on a server's page; a refusal, and a write that never began, fail as the
    /// act or the write said, as one does that a page whose writes have stopped did not begin.
    #[test]
    fn a_write_the_connections_drop_left_unconfirmed_is_no_refusal() {
        let refused = "the intention is withdrawn already";
        let dropped = "the connection to the daemon dropped while this was being sent";
        let failed = |written: Written<()>| match written {
            Written::Failed(why) => format!("{why:#}"),
            other => panic!("{other:?} is no failure"),
        };
        assert!(matches!(written(Some(Ok(())), Ok(7)), Written::Confirmed(7)));
        assert!(matches!(written::<()>(Some(Ok(())), Err(anyhow!(dropped))), Written::Unconfirmed));
        let failed_as_it_dropped = Err(anyhow!(refused).context(dropped));
        assert!(matches!(written::<()>(Some(Err(refused.into())), failed_as_it_dropped), Written::Unconfirmed));
        assert_eq!(failed(written(Some(Err(refused.into())), Err(anyhow!(refused)))), refused);
        for cause in [None, Some(Box::new(MutationError::General("the answer was lost".into())))] {
            let answered = anyhow::Error::from(ProjectGraphError::MayNotHaveReached(cause)).context("the comment");
            assert!(matches!(written::<()>(Some(Err(format!("{answered:#}"))), Err(answered)), Written::Unconfirmed));
        }
        let stopped = ProjectGraphError::WritesStopped;
        assert_eq!(failed(written(None, Err(stopped.into()))), ProjectGraphError::WritesStopped.to_string());
        let lost = "the connection to the daemon is lost, so nothing was sent";
        assert_eq!(failed(written(None, Err(anyhow!(lost)))), lost);
    }
}
