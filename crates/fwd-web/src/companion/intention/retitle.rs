//! Edit title: the intention's title edited where it stands, since the title is an agent's
//! restatement of what the person wants, and that is where a misreading lives; the person's quoted
//! words beneath it are what they said, and stay as they are. The box takes the title's place, filled
//! from the record itself rather than from its row, whose title is cut at 200 characters and its
//! spacing collapsed. Enter saves and Escape cancels. A save writes the new title as the person's
//! principal in the intention's project, with the comment that tells its holders
//! (`fwd_core::intentions::reword`), unless the title changed while they edited it: then nothing is
//! written, their words stay in the box, and the box says what the title became, so that they save
//! again knowing what they put theirs in place of. Where the row stops offering to edit the title
//! while the box is open, as when the intention ends meanwhile, the box stays with the person's
//! words, saves nothing and says why, until they cancel.

use super::{placed, sent_to, stamp, Offer};
use crate::companion::Connected;
use crate::keys;
use crate::session;
use ankurah::property::PropertyError;
use ankurah::EntityId;
use fwd_core::intentions::{self, Parts};
use fwd_core::model::PlacementView;
use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

/// A title being edited: the record's title the box was filled with, or last told the person of,
/// and what they wrote.
#[derive(Debug, Clone, PartialEq, Eq)]
struct TitleEdit {
    from: String,
    draft: String,
}

impl TitleEdit {
    fn new(title: String) -> TitleEdit {
        TitleEdit { from: title.clone(), draft: title }
    }

    /// What a save writes, the record's title being `now`: what the person wrote, unless the title
    /// changed since they were shown it, when it writes nothing and takes `now` for the title they
    /// were shown, so that saving again writes theirs over it.
    fn save(&mut self, now: &str) -> Option<String> {
        if self.from != now {
            self.from = now.to_string();
            return None;
        }
        Some(self.draft.clone())
    }
}

/// What the box says where the row no longer offers to edit the title, `ended` saying whether the
/// intention has ended meanwhile; nothing while it does, `offered`.
fn no_longer_offered(offered: bool, ended: bool) -> Option<&'static str> {
    match (offered, ended) {
        (true, _) => None,
        (false, true) => Some("This intention has ended meanwhile, so its title can no longer be changed."),
        (false, false) => Some("Its title can no longer be changed from here."),
    }
}

/// The box that edits the title of the intention `intention`, where its row's title stands, as
/// `offer`, the document's action, labels it and names the principal it acts as, while the row
/// still `offered` it and the intention has not `ended`, the session's principals that hold it being
/// `holders`. Once a new title is saved, `said` says so; `close` puts the row's title back.
#[component]
pub fn Retitle(
    intention: EntityId,
    offer: Offer,
    offered: Signal<bool>,
    ended: Signal<bool>,
    holders: Signal<Vec<String>>,
    said: RwSignal<Option<String>>,
    close: Callback<()>,
) -> impl IntoView {
    let Offer { by, prompt, .. } = offer;
    let Connected(connected) = expect_context::<Connected>();
    let held = Memo::new(move |_| no_longer_offered(offered.get(), ended.get()));
    // None until the record is read.
    let edit = RwSignal::new(None::<TitleEdit>);
    let saving = RwSignal::new(false);
    let why = RwSignal::new(None::<String>);
    let field = NodeRef::<leptos::html::Textarea>::new();
    spawn_local(async move {
        let read = async { Ok::<_, anyhow::Error>(title_of(&placed(intention).await?.1)?) };
        match read.await {
            Ok(title) => {
                edit.try_set(Some(TitleEdit::new(title)));
                // The keyboard goes to the box, its words selected, once it is drawn enabled.
                request_animation_frame(move || {
                    if let Some(field) = field.try_get_untracked().flatten() {
                        let _ = field.focus();
                        field.select();
                    }
                });
            }
            Err(e) => {
                why.try_set(Some(format!("its title could not be read: {e:#}")));
            }
        }
    });
    let save = move || {
        if saving.get_untracked()
            || edit.with_untracked(Option::is_none)
            || held.with_untracked(Option::is_some)
            || !connected.get_untracked()
        {
            return;
        }
        saving.set(true);
        why.set(None);
        spawn_local(async move {
            let saved = async {
                let (there, record) = placed(intention).await?;
                let now = title_of(&record)?;
                let Some(title) = edit.try_update(|e| e.as_mut().and_then(|e| e.save(&now))).flatten() else {
                    return Ok(Saved::ChangedMeanwhile(now));
                };
                let changed =
                    session::while_writing(intentions::reword(&there, by, &record, Some(&title), None, None, None))
                        .await?;
                if changed {
                    stamp(there, by);
                }
                Ok::<_, anyhow::Error>(Saved::Written { changed })
            };
            let saved = saved.await;
            saving.try_set(false);
            match saved {
                Ok(Saved::Written { changed }) => {
                    if changed {
                        said.try_set(Some(sent_to("Title saved", &holders.try_get_untracked().unwrap_or_default())));
                    }
                    close.try_run(());
                }
                Ok(Saved::ChangedMeanwhile(now)) => {
                    why.try_set(Some(format!(
                        "While you edited it, its title became “{now}”. Save again to put yours in its place."
                    )));
                }
                Err(e) => {
                    why.try_set(Some(format!("{e:#}")));
                }
            }
        });
    };
    let id = format!("retitle-{}", intention.to_base64());
    let keys_hint = format!("{id}-keys");
    view! {
        <form class="title-editor" on:submit=move |ev| {
            ev.prevent_default();
            save();
        }>
            <label for=id.clone()>{prompt}</label>
            <textarea id=id node_ref=field rows=2 aria-describedby=keys_hint.clone()
                disabled=move || edit.with(Option::is_none)
                prop:value=move || edit.with(|e| e.as_ref().map(|e| e.draft.clone()).unwrap_or_default())
                on:input=move |ev| {
                    let value = event_target_value(&ev);
                    edit.update(|e| {
                        if let Some(e) = e {
                            e.draft = value;
                        }
                    });
                }
                on:keydown=move |ev| {
                    if keys::is_send(&ev) {
                        ev.prevent_default();
                        save();
                    } else if ev.key() == "Enter" && !ev.is_composing() {
                        // A title is one line.
                        ev.prevent_default();
                    } else if ev.key() == "Escape" && !ev.is_composing() && !saving.get_untracked() {
                        ev.prevent_default();
                        close.run(());
                    }
                }></textarea>
            <div class="record-footer">
                <div class="intention-buttons">
                    <button type="submit" class="btn primary"
                        disabled=move || saving.get() || edit.with(Option::is_none) || held.with(Option::is_some) || !connected.get()>
                        {move || if saving.get() { "Saving…" } else { "Save" }}
                    </button>
                    <button type="button" class="btn subtle" disabled=move || saving.get() on:click=move |_| close.run(())>
                        "Cancel"
                    </button>
                </div>
                <span class="keyboard-hint" id=keys_hint>"Enter saves · Esc cancels"</span>
            </div>
            {move || held.get().map(|held| view! { <p class="action-status" role="status">{held}</p> })}
            {move || why.get().map(|why| view! { <p class="action-status error" role="status">{why}</p> })}
        </form>
    }
}

/// The title of the intention `record` holds, as the record itself has it.
fn title_of((_, (intention, _)): &(PlacementView, Parts)) -> Result<String, PropertyError> {
    intention.title()
}

/// What a save did.
enum Saved {
    /// It wrote the title, which `changed` it, or was the title already.
    Written { changed: bool },
    /// It wrote nothing: the title changed to this while the person edited it.
    ChangedMeanwhile(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A save writes what the person wrote over the title they were shown; where the title changed
    /// while they edited it, it writes nothing and keeps their words, and saving again writes them
    /// over the title it became.
    #[test]
    fn a_title_changed_while_the_person_edited_it_keeps_their_words_until_they_save_again() {
        let mut edit = TitleEdit::new("Readers keep their place".into());
        edit.draft = "Readers find the list where they left it".into();
        assert_eq!(edit.clone().save("Readers keep their place").as_deref(), Some(edit.draft.as_str()));
        assert_eq!(edit.save("Readers keep their places"), None, "changed meanwhile");
        assert_eq!(edit.draft, "Readers find the list where they left it");
        assert_eq!(edit.save("Readers keep their places").as_deref(), Some("Readers find the list where they left it"));
        assert_eq!(edit.save("Readers keep their place, again"), None, "and again");
    }

    /// The box says nothing while the row offers to edit the title; once it no longer does, it says
    /// why, that the intention has ended where it has, so that the person's words stay with a reason.
    #[test]
    fn a_box_the_row_no_longer_offers_says_why_it_saves_nothing() {
        assert_eq!(no_longer_offered(true, false), None);
        assert!(no_longer_offered(false, true).is_some_and(|said| said.contains("has ended meanwhile")));
        assert!(no_longer_offered(false, false).is_some());
    }
}
