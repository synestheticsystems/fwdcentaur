//! Edit title: the intention's title edited where it stands, since the title is an agent's
//! restatement of what the person wants, and that is where a misreading lives; the person's quoted
//! words beneath it are what they said, and stay as they are. The box takes the title's place, filled
//! from the record itself rather than from its row, whose title is cut at 200 characters and its
//! spacing collapsed. Enter saves and Escape cancels. A save writes the new title as the person's
//! principal in the intention's project, with the comment that tells its holders
//! (`fwd_core::intentions::reword`), unless the title changed while they edited it: then nothing is
//! written, their words stay in the box, and the box says what the title became, so that they save
//! again knowing what they put theirs in place of. What they type while a save runs stays: once the
//! daemon has the title, the box closes only where it still holds what was saved, and otherwise
//! keeps their newer words and says which title was saved. A save the connection's drop left
//! unconfirmed may have changed the title in the page's own store alone, so the box remembers the
//! title it sent until a save the daemon confirms writes one: the record reading as that title is
//! no change made meanwhile, and a save that then has nothing to write never closes as saved, but
//! says that the daemon did not confirm the title this page shows. Where the row stops offering to
//! edit the title while the box is open, as when the intention ends meanwhile, the box stays with
//! the person's words, saves nothing and says why, until they cancel.

use super::{placed, sent_to, stamp, write, Offer, Written};
use crate::companion::Connected;
use crate::{keys, session};
use ankurah::property::PropertyAccessError;
use ankurah::EntityId;
use fwd_core::intentions::{self, IntentionParts};
use fwd_core::model::PlacementView;
use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

/// What a save the connection's drop left unconfirmed says.
const UNCONFIRMED: &str =
    "The connection to the daemon dropped while this was being saved, so the title may or may not have been saved.";

/// A title being edited: the record's title the box was filled with, or last told the person of,
/// what they wrote, and the title a save sent that the daemon did not confirm, until a save it
/// confirms writes one.
#[derive(Debug, Clone, PartialEq, Eq)]
struct TitleEdit {
    from: String,
    draft: String,
    unconfirmed: Option<String>,
}

impl TitleEdit {
    fn new(title: String) -> TitleEdit {
        TitleEdit { from: title.clone(), draft: title, unconfirmed: None }
    }

    /// What a save writes, the record's title being `now`: what the person wrote, trimmed as fwd
    /// keeps a title, unless the title changed since they were shown it, when it writes nothing and
    /// takes `now` for the title they were shown, so that saving again writes theirs over it. The
    /// title of a save the daemon did not confirm is no such change, since the page's own store may
    /// hold it all the same.
    fn save(&mut self, now: &str) -> Option<String> {
        if self.from != now && self.unconfirmed.as_deref() != Some(now) {
            self.from = now.to_string();
            return None;
        }
        Some(self.draft.trim().to_string())
    }

    /// What the box does once the save that sent `sent`, the record's title being `now`, ended as
    /// `written` says. One the daemon confirmed closes the box where the person's words are still
    /// what it sent, and otherwise keeps their newer words, the title it saved now the one they were
    /// shown; one confirmed that wrote a title forgets any the daemon did not confirm. One left
    /// unconfirmed is remembered, and one that then has nothing to write, the record reading as that
    /// title, closes nothing, since the title may be in the page's own store alone.
    fn ended(&mut self, sent: String, now: &str, written: Written<bool>) -> After {
        match written {
            Written::Failed(why) => After::Stays(Some(Status::Error(format!("{why:#}")))),
            Written::Unconfirmed => {
                self.unconfirmed = Some(sent);
                After::Stays(Some(Status::Error(UNCONFIRMED.into())))
            }
            Written::Confirmed(false) if self.unconfirmed.as_deref() == Some(now) => After::Stays(Some(Status::Error(
                format!("This page already shows “{now}” as its title, but the daemon did not confirm it, and may still hold the old one."),
            ))),
            Written::Confirmed(changed) => {
                if changed {
                    self.unconfirmed = None;
                }
                if self.draft.trim() == sent {
                    return After::Closes { changed };
                }
                let line = changed.then(|| Status::Note(format!("“{sent}” is saved; what you wrote since is not.")));
                self.from = sent;
                After::Stays(line)
            }
        }
    }
}

/// What the box does once a save has ended.
#[derive(Debug, PartialEq, Eq)]
enum After {
    /// It closes: the title is what the person wrote, which the save `changed` or found it was.
    Closes { changed: bool },
    /// It stays open with what the person wrote, saying this where there is anything to say.
    Stays(Option<Status>),
}

/// What the box says beneath it: what a save did, or why it did not do what was asked.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Status {
    Note(String),
    Error(String),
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
    let status = RwSignal::new(None::<Status>);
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
                status.try_set(Some(Status::Error(format!("its title could not be read: {e:#}"))));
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
        status.set(None);
        spawn_local(async move {
            let saved = async {
                let (there, record) = placed(intention).await?;
                let now = title_of(&record)?;
                let Some(title) = edit.try_update(|e| e.as_mut().and_then(|e| e.save(&now))).flatten() else {
                    return Ok(Saved::ChangedMeanwhile(now));
                };
                let written = write(intentions::reword(&there, by, &record, Some(&title), None, None, None)).await;
                if matches!(written, Written::Confirmed(true)) {
                    stamp(there, by);
                }
                Ok::<_, anyhow::Error>(Saved::Sent { title, now, written })
            };
            // The whole save, and not the act alone: a page whose writes have stopped would otherwise
            // read its own unsaved title back as one the title became meanwhile.
            let saved = session::write(saved).await;
            saving.try_set(false);
            let after = match saved {
                Ok(Saved::Sent { title, now, written }) => {
                    edit.try_update(|e| e.as_mut().map(|e| e.ended(title, &now, written))).flatten()
                }
                Ok(Saved::ChangedMeanwhile(now)) => Some(After::Stays(Some(Status::Error(format!(
                    "While you edited it, its title became “{now}”. Save again to put yours in its place."
                ))))),
                Err(e) => Some(After::Stays(Some(Status::Error(format!("{e:#}"))))),
            };
            match after {
                Some(After::Closes { changed }) => {
                    if changed {
                        said.try_set(Some(sent_to("Title saved", &holders.try_get_untracked().unwrap_or_default())));
                    }
                    close.try_run(());
                }
                Some(After::Stays(line)) => {
                    status.try_set(line);
                }
                None => {}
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
            {move || status.get().map(|status| {
                let (said, error) = match status {
                    Status::Note(said) => (said, false),
                    Status::Error(why) => (why, true),
                };
                view! { <p class="action-status" class:error=error role="status">{said}</p> }
            })}
        </form>
    }
}

/// The title of the intention `record` holds, as the record itself has it.
fn title_of((_, (_, title, ..)): &(PlacementView, IntentionParts)) -> Result<String, PropertyAccessError> {
    title.title()
}

/// What a save did.
enum Saved {
    /// It sent `title`, the record's title being `now`, and its write ended as `written` says.
    Sent { title: String, now: String, written: Written<bool> },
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

    /// Once the daemon has a save, the box closes where the person's words are what it sent; where
    /// they typed more while it ran, their words stay, with the title it saved as the one they were
    /// shown, and the box says which title that is.
    #[test]
    fn words_typed_while_a_save_runs_stay_and_the_box_says_which_title_was_saved() {
        let shown = "Readers keep their place";
        let mut edit = TitleEdit::new(shown.into());
        edit.draft = "Readers find the list ".into();
        let sent = edit.save(shown).expect("written");
        assert_eq!(sent, "Readers find the list", "trimmed, as fwd keeps a title");
        assert_eq!(edit.clone().ended(sent.clone(), shown, Written::Confirmed(true)), After::Closes { changed: true });

        edit.draft.push_str("where they left it");
        let after = edit.ended(sent, shown, Written::Confirmed(true));
        let said = "“Readers find the list” is saved; what you wrote since is not.";
        assert_eq!(after, After::Stays(Some(Status::Note(said.into()))));
        assert_eq!(edit.draft, "Readers find the list where they left it");
        let again = edit.save("Readers find the list");
        assert_eq!(again.as_deref(), Some("Readers find the list where they left it"), "no change meanwhile");
    }

    /// A save the connection's drop left unconfirmed is remembered: the record then reading as the
    /// title it sent, as the page's own store may, is no change made meanwhile, and a save that has
    /// nothing to write never closes as saved but says the daemon did not confirm it, until a save
    /// the daemon confirms writes a title. With nothing unconfirmed, such a save closes.
    #[test]
    fn a_title_the_daemon_did_not_confirm_is_never_taken_for_saved() {
        let (old, new) = ("Readers keep their place", "Readers find the list where they left it");
        let mut edit = TitleEdit::new(old.into());
        edit.draft = new.into();
        let sent = edit.save(old).expect("written");
        assert_eq!(edit.ended(sent, old, Written::Unconfirmed), After::Stays(Some(Status::Error(UNCONFIRMED.into()))));

        for _ in 0..2 {
            let sent = edit.save(new).expect("the title it sent is no change made meanwhile");
            let after = edit.ended(sent, new, Written::Confirmed(false));
            let said = format!(
                "This page already shows “{new}” as its title, but the daemon did not confirm it, and may still hold the old one."
            );
            assert_eq!(after, After::Stays(Some(Status::Error(said))), "never closed as saved");
        }

        edit.draft = "Readers keep their places".into();
        let sent = edit.save(new).expect("written");
        assert_eq!(edit.ended(sent, new, Written::Confirmed(true)), After::Closes { changed: true });
        assert_eq!(edit.unconfirmed, None, "forgotten once a save the daemon confirms writes one");
        let mut unchanged = TitleEdit::new(old.into());
        let sent = unchanged.save(old).expect("written");
        assert_eq!(unchanged.ended(sent, old, Written::Confirmed(false)), After::Closes { changed: false });
    }

    /// A save that failed keeps the person's words and says why.
    #[test]
    fn a_save_that_failed_says_why() {
        let mut edit = TitleEdit::new("Readers keep their place".into());
        edit.draft = "Readers find the list".into();
        let sent = edit.save("Readers keep their place").expect("written");
        let refused = Written::Failed(anyhow::anyhow!("an intention's title cannot be blank"));
        let after = edit.ended(sent, "Readers keep their place", refused);
        assert_eq!(after, After::Stays(Some(Status::Error("an intention's title cannot be blank".into()))));
        assert_eq!(edit.draft, "Readers find the list");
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
