//! An intention's row in the companion view, and what the person does with it from there (Daniel:
//! "I think we should be able to respond to or invalidate intentions in this UI. eg: "you got this
//! one wrong bud, it's xyz" or just [x] this one right out. not accurate. Or even just editing the
//! intentions in place."). The list keeps titles alone, and every control lives in the opened row:
//! under the intention's words, Respond, the main act (`respond.rs`); then, quieter, Edit title,
//! which edits the title where it stands (`retitle.rs`), and Cross out…, which asks whether the
//! intention is not the person's at all or only not this session's (`cross_out.rs`); its short id
//! at the right. Which of them a row offers, and as which of the person's principals each acts,
//! comes from the actions the document lists for it ([`Offers`]), so that the page restates none
//! of the rules that decide them. Each act is fwd's own (`fwd_core::intentions`), made as the
//! document's principal in the intention's project, through the app's write path
//! (`session::while_writing`), and each writes a comment that tells the agents holding the
//! intention what was done. An intention that has ended stays on the session until whoever holds
//! it takes it off, and its row says so, struck through; one the person removed from this session
//! leaves the document, and the page keeps the removal where its row stood (`removals.rs`).

mod cross_out;
mod removals;
mod respond;
mod retitle;

pub use removals::{RemovalReceipt, Removals};

use super::record::{Head, Words};
use super::section::SectionAt;
use crate::fmt::CopyId;
use crate::session::graph;
use ankurah::EntityId;
use anyhow::bail;
use cross_out::CrossOut;
use fwd_core::intentions::Parts;
use fwd_core::model::PlacementView;
use fwd_core::ops::and_list;
use fwd_core::project_graph::{Followed, ProjectGraph};
use fwd_core::session_view::{Act, Action, Document, Row, Tone};
use leptos::prelude::*;
use respond::Respond;
use retitle::Retitle;
use wasm_bindgen_futures::spawn_local;

/// What the person can do with an intention from its row, as the actions the document lists for it
/// say, each with the principal of theirs it acts as.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Offers {
    respond: Option<EntityId>,
    retitle: Option<EntityId>,
    withdraw: Option<Withdraw>,
    unassign: Option<Unassign>,
}

/// The intention withdrawn, for every principal that holds it, as `by`, with `default` as the
/// reason where the person gives none.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Withdraw {
    by: EntityId,
    default: Option<String>,
}

/// The intention taken off `from`, the principals of the session's own thread that hold it, as
/// `by`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Unassign {
    by: EntityId,
    from: Vec<EntityId>,
}

impl Offers {
    /// What `actions`, a row's, offer.
    fn of(actions: &[Action]) -> Offers {
        let mut offers = Offers::default();
        for action in actions {
            let by = action.by;
            match &action.act {
                Act::Respond => offers.respond = Some(by),
                Act::Retitle => offers.retitle = Some(by),
                Act::Withdraw => {
                    let default = action.input.as_ref().and_then(|input| input.default.clone());
                    offers.withdraw = Some(Withdraw { by, default });
                }
                Act::Unassign { from } => offers.unassign = Some(Unassign { by, from: from.clone() }),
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

/// The intention `id` of the section `at` of the document `doc`, as `row`, which the record looked
/// up there, says it, open from the start when `opened`.
#[component]
pub fn Intention(
    doc: Signal<Option<Document>>,
    at: SectionAt,
    id: EntityId,
    row: Memo<Option<Row>>,
    opened: bool,
) -> impl IntoView {
    let offers = Memo::new(move |_| row.with(|r| r.as_ref().map(|r| Offers::of(&r.actions)).unwrap_or_default()));
    let ended = Memo::new(move |_| {
        row.with(|r| r.as_ref().is_some_and(|r| r.tags.iter().any(|t| t.tone == Some(Tone::Ended))))
    });
    let title = Memo::new(move |_| row.with(|r| r.as_ref().map(|r| r.title.clone()).unwrap_or_default()));
    let holders = Memo::new(move |_| {
        let from = offers.with(|o| o.unassign.as_ref().map(|u| u.from.clone()).unwrap_or_default());
        doc.with(|d| d.as_ref().map(|d| holders_named(d, &from)).unwrap_or_default())
    });
    let respond_by = Memo::new(move |_| offers.with(|o| o.respond));
    let retitle_by = Memo::new(move |_| offers.with(|o| o.retitle));
    let crosses_out = Memo::new(move |_| offers.with(Offers::crosses_out));
    let doing = RwSignal::new(Doing::Nothing);
    // What the row shows the person doing: back at rest once the document no longer offers it.
    let shown = Memo::new(move |_| match doing.get() {
        Doing::Retitling if retitle_by.get().is_none() => Doing::Nothing,
        Doing::CrossingOut if !crosses_out.get() => Doing::Nothing,
        doing => doing,
    });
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
            {move || (shown.get() == Doing::Retitling).then(|| retitle_by.get()).flatten().map(|by| {
                view! {
                    <Retitle intention=id by=by holders=holders.into() said=said
                        close=Callback::new(move |()| back_from(edit))/>
                }
            })}
            <details open=opened>
                <Head row=row at=at hidden=Signal::derive(move || shown.get() == Doing::Retitling)/>
                <div class="record-body">
                    <Words row=row/>
                    {move || ended.get().then(|| view! { <p class="intention-note">{move || still_held(&holders.get())}</p> })}
                    // Hidden rather than taken away while the person does something else, so that
                    // what they were writing stays.
                    {move || respond_by.get().map(|by| view! {
                        <div hidden=move || shown.get() != Doing::Nothing>
                            <Respond intention=id by=by holders=holders.into()/>
                        </div>
                    })}
                    {move || (shown.get() == Doing::CrossingOut).then(|| {
                        let withdraw = Signal::derive(move || offers.with(|o| o.withdraw.clone()));
                        let unassign = Signal::derive(move || offers.with(|o| o.unassign.clone()));
                        view! {
                            <CrossOut doc=doc at=at intention=id title=title.into() withdraw=withdraw unassign=unassign
                                close=Callback::new(move |()| back_from(cross))/>
                        }
                    })}
                    {move || said.get().map(|said| view! { <p class="action-status" role="status">{said}</p> })}
                    <div class="intention-tools">
                        {move || (shown.get() == Doing::Nothing).then(|| view! {
                            <div class="intention-buttons">
                                {move || retitle_by.get().is_some().then(|| view! {
                                    <button type="button" class="btn subtle" node_ref=edit
                                        on:click=move |_| begin(Doing::Retitling)>"Edit title"</button>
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

/// The names of `from`, principals of the session that hold an intention, as `document` names
/// their groups, in its order; one it does not name is left out.
fn holders_named(document: &Document, from: &[EntityId]) -> Vec<String> {
    document.principals.iter().filter(|g| from.contains(&g.id)).map(|g| g.title.clone()).collect()
}

/// What an act on an intention says once the daemon has it, `done`, and whom its comment reached,
/// `holders`, the session's principals that hold the intention, as the document names them; the
/// agents that hold it, where it names none.
fn sent_to(done: &str, holders: &[String]) -> String {
    match holders {
        [] => format!("{done} · sent to the agents that hold it."),
        named => format!("{done} · sent to {}.", and_list(named)),
    }
}

/// What the row of an intention that has ended says of it: that it stays on the session until
/// `holders`, the session's principals that hold it, take it off.
fn still_held(holders: &[String]) -> String {
    match holders {
        [] => "It stays on this session until its agent takes it off.".to_string(),
        [one] => format!("It stays on this session until {one} takes it off."),
        several => format!("It stays on this session until {} take it off.", and_list(several)),
    }
}

/// The intention `id`, followed wherever it is placed, and the graph of its project, where every
/// act on it is made, as the document's actions name the person's principal there.
async fn placed(id: EntityId) -> anyhow::Result<(ProjectGraph, (PlacementView, Parts))> {
    match graph().follow_placed::<Parts>(id).await? {
        Followed::Held { found, .. } => Ok((graph().graph_of(&found.0)?, found)),
        Followed::NotHeld => bail!("this page finds no such intention, so nothing was sent"),
    }
}

/// Records that `by` wrote just now, in `there`, the intention's project, where `by` is a
/// principal: `session::wrote` records it in the page's own project, which need not be the
/// intention's. The act stands whatever becomes of the stamp, so one that fails is logged.
fn stamp(there: ProjectGraph, by: EntityId) {
    spawn_local(async move {
        if let Err(e) = fwd_core::dormancy::wrote(&there, by).await {
            tracing::warn!("could not record that {} wrote from this page: {e}", by.to_base64());
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use fwd_core::session_view::{Group, Input, TITLE};

    fn id(n: u8) -> EntityId {
        EntityId::from_bytes([n; 32])
    }

    const BY: u8 = 7;

    fn action(act: Act, default: Option<&str>) -> Action {
        let input = Input { prompt: String::new(), multiline: true, default: default.map(str::to_string) };
        Action { label: String::new(), args: Vec::new(), input: Some(input), act, by: id(BY) }
    }

    fn respond() -> Action {
        action(Act::Respond, None)
    }

    fn unassign() -> Action {
        action(Act::Unassign { from: vec![id(1), id(2)] }, None)
    }

    /// An intention in the person's own words offers every act, each as the principal its action
    /// names, the withdrawal with the reason the document gives for none, and the removal from the
    /// principals it names; one in another's words offers only to respond and to remove it from
    /// this session, so that Cross out… shows that one choice; a row with no action offers nothing.
    #[test]
    fn a_row_offers_what_its_actions_name_and_nothing_else() {
        let own = [respond(), action(Act::Retitle, None), action(Act::Withdraw, Some("not my intention")), unassign()];
        let unassigning = Some(Unassign { by: id(BY), from: vec![id(1), id(2)] });
        assert_eq!(
            Offers::of(&own),
            Offers {
                respond: Some(id(BY)),
                retitle: Some(id(BY)),
                withdraw: Some(Withdraw { by: id(BY), default: Some("not my intention".into()) }),
                unassign: unassigning.clone(),
            }
        );
        let theirs = Offers::of(&[respond(), unassign()]);
        assert_eq!(theirs, Offers { respond: Some(id(BY)), unassign: unassigning, ..Offers::default() });
        assert!(theirs.crosses_out());
        let nothing = Offers::of(&[]);
        assert!(nothing == Offers::default() && !nothing.crosses_out());
        assert_eq!(Offers::of(&[action(Act::Answer, None)]), Offers::default(), "an answer is no intention's act");
    }

    /// The holders a response reaches are named as the document names the session's principals,
    /// in its order, one it does not name left out; with none named, the line says whom it reached
    /// without names.
    #[test]
    fn the_holders_an_act_reaches_are_named_as_the_document_names_them() {
        let group = |n: u8, name: &str| Group {
            id: id(n),
            title: name.into(),
            tags: Vec::new(),
            lines: Vec::new(),
            sections: Vec::new(),
        };
        let document = Document {
            title: TITLE.into(),
            page: None,
            companion: None,
            lines: Vec::new(),
            sections: Vec::new(),
            principals: vec![group(1, "lead-sam"), group(2, "lead-ines"), group(3, "helper")],
        };
        let named = holders_named(&document, &[id(2), id(1), id(9)]);
        assert_eq!(named, ["lead-sam", "lead-ines"]);
        assert_eq!(sent_to("Recorded here", &named), "Recorded here · sent to lead-sam and lead-ines.");
        assert_eq!(sent_to("Recorded here", &[]), "Recorded here · sent to the agents that hold it.");
        assert_eq!(still_held(&named[..1]), "It stays on this session until lead-sam takes it off.");
        assert_eq!(still_held(&named), "It stays on this session until lead-sam and lead-ines take it off.");
    }
}
