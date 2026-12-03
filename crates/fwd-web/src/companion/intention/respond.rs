//! Respond: the person's own words on an intention, most often what the agents holding it have got
//! wrong, the main act of its opened row, made as a comment on it (`fwd_core::intentions::respond`),
//! which reaches every agent that holds it. Enter sends and Shift+Enter starts a new line, as in
//! every box on the page that sends something. The box keeps its words until the daemon has them,
//! and a response that fails says why beneath it: one the connection's drop left unconfirmed says
//! that it may or may not have been recorded, since nothing shows an intention's comments for the
//! person to look. Once the daemon has it, the words show once above the box, with whom it was sent
//! to, and the box is ready for another.

use super::{placed, sent_to, stamp, Offer};
use crate::companion::Connected;
use crate::keys;
use crate::session;
use ankurah::EntityId;
use fwd_core::intentions;
use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

/// What the Respond box holds: what the person writes, whether a response is being sent, why the
/// last one failed, and the words of the last one the daemon has.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
struct Draft {
    words: String,
    sending: bool,
    why: Option<String>,
    sent: Option<String>,
}

impl Draft {
    /// The words to send now, trimmed: none while a response is being sent, or where there are none.
    fn send(&mut self) -> Option<String> {
        let words = self.words.trim();
        if self.sending || words.is_empty() {
            return None;
        }
        let words = words.to_string();
        self.sending = true;
        self.why = None;
        Some(words)
    }

    /// The response of `words` ended with `outcome`: once the daemon has it, the box shows them
    /// once, and empties unless the person wrote something new meanwhile; where it failed, the box
    /// keeps what the person wrote and says why.
    fn ended(&mut self, words: String, outcome: Result<(), String>) {
        self.sending = false;
        match outcome {
            Ok(()) => {
                if self.words.trim() == words {
                    self.words.clear();
                }
                self.sent = Some(words);
            }
            Err(why) => self.why = Some(why),
        }
    }
}

/// The Respond box of the intention `intention`, labelled by the prompt of `offer`, the document's
/// action, which responds as its principal, the session's principals that hold it being `holders`.
#[component]
pub fn Respond(intention: EntityId, offer: Offer, holders: Signal<Vec<String>>) -> impl IntoView {
    let Offer { by, prompt, .. } = offer;
    // Nothing is sent while the connection to the daemon is lost; the words stay in the box.
    let Connected(connected) = expect_context::<Connected>();
    let draft = RwSignal::new(Draft::default());
    let sending = Memo::new(move |_| draft.with(|d| d.sending));
    let why = Memo::new(move |_| draft.with(|d| d.why.clone()));
    let sent = Memo::new(move |_| draft.with(|d| d.sent.clone()));
    let submit = move || {
        if !connected.get_untracked() {
            return;
        }
        let Some(words) = draft.try_update(Draft::send).flatten() else { return };
        spawn_local(async move {
            let outcome = respond(intention, by, &words).await;
            draft.try_update(|d| d.ended(words, outcome));
        });
    };
    let field = format!("respond-{}", intention.to_base64());
    let keys_hint = format!("{field}-keys");
    view! {
        <div class="answer">
            {move || sent.get().map(|words| view! {
                <div class="response-receipt" role="status">
                    <p class="response-words">{words}</p>
                    <p class="action-status">{move || sent_to("Recorded here", &holders.get())}</p>
                </div>
            })}
            <form class="answer-form" on:submit=move |ev| {
                ev.prevent_default();
                submit();
            }>
                <label for=field.clone()>
                    {move || if sent.with(Option::is_some) { "Respond again".to_string() } else { prompt.clone() }}
                </label>
                <textarea id=field rows=3 placeholder="What should the agent understand?" aria-describedby=keys_hint.clone()
                    prop:value=move || draft.with(|d| d.words.clone())
                    on:input=move |ev| draft.update(|d| d.words = event_target_value(&ev))
                    on:keydown=move |ev| {
                        if keys::is_send(&ev) {
                            ev.prevent_default();
                            submit();
                        }
                    }></textarea>
                <div class="record-footer">
                    <button type="submit" class="btn primary" disabled=move || sending.get() || !connected.get()>
                        {move || if sending.get() { "Sending…" } else { "Send" }}
                    </button>
                </div>
                <p class="keyboard-hint" id=keys_hint>"Enter sends · Shift+Enter for a new line"</p>
                {move || why.get().map(|why| view! { <p class="action-status error" role="status">{why}</p> })}
            </form>
        </div>
    }
}

/// What a response that may have reached the daemon or not says, since nothing shows an
/// intention's comments for the person to look.
const UNCONFIRMED: &str = "The connection to the daemon dropped while this was being sent, so it may or may not have been recorded, and sending it again may record it twice.";

/// Responds to the intention `intention` with `words`, as `by`: done once the daemon has it, else
/// why not, in a sentence ([`told`]).
async fn respond(intention: EntityId, by: EntityId, words: &str) -> Result<(), String> {
    let (there, record) = placed(intention).await.map_err(|why| format!("{why:#}"))?;
    let mut made = None;
    let written = session::while_writing(async {
        let response = intentions::respond(&there, by, &record, words).await;
        made = Some(response.as_ref().map(|_| ()).map_err(|why| format!("{why:#}")));
        response
    })
    .await;
    if written.is_ok() {
        stamp(there, by);
    }
    told(made, written.map(|_| ()).map_err(|why| format!("{why:#}")))
}

/// What became of a response, from what the act itself answered, `made`, none where the write never
/// began, and what the write as a whole answered, `written`, which says otherwise only when the
/// connection to the daemon dropped while it ran: done; unconfirmed, where the act was made, or
/// failed with the connection gone, since the daemon may have it all the same; else why not.
fn told(made: Option<Result<(), String>>, written: Result<(), String>) -> Result<(), String> {
    match (made, written) {
        (_, Ok(())) => Ok(()),
        (Some(Ok(())), Err(_)) => Err(UNCONFIRMED.into()),
        (Some(Err(own)), Err(why)) if own != why => Err(UNCONFIRMED.into()),
        (_, Err(why)) => Err(why),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORDS: &str = "You got this one wrong: it's the list page only.";

    fn written(words: &str) -> Draft {
        Draft { words: words.into(), ..Draft::default() }
    }

    /// A response that failed leaves the box with the person's words and why, ready to send again;
    /// none is sent twice at once, and a box with nothing in it sends nothing.
    #[test]
    fn a_response_that_failed_keeps_the_persons_words_and_says_why() {
        let mut draft = written(&format!("  {WORDS}\n"));
        assert_eq!(draft.send().as_deref(), Some(WORDS));
        assert_eq!(draft.send(), None, "sent twice");
        draft.ended(WORDS.into(), Err("the connection to the daemon is lost, so nothing was sent".into()));
        assert_eq!(draft.words, format!("  {WORDS}\n"));
        assert_eq!(draft.why.as_deref(), Some("the connection to the daemon is lost, so nothing was sent"));
        assert_eq!(draft.sent, None);
        assert_eq!(draft.send().as_deref(), Some(WORDS), "sent again");
        assert_eq!(draft.why, None, "why it failed goes once it is sent again");
        assert_eq!(written(" \n").send(), None);
    }

    /// A response is done once the write is; where the connection dropped while it ran, whether the
    /// act was made or failed, it is unconfirmed, never a refusal; a refusal, and a write that never
    /// began, say why as the act or the write said it.
    #[test]
    fn a_response_the_connections_drop_left_unconfirmed_says_it_may_have_been_recorded() {
        let refused = "the intention is withdrawn already".to_string();
        let dropped = "the connection to the daemon dropped while this was being sent".to_string();
        assert_eq!(told(Some(Ok(())), Ok(())), Ok(()));
        assert_eq!(told(Some(Ok(())), Err(dropped.clone())), Err(UNCONFIRMED.to_string()));
        let failed_as_it_dropped = Err(format!("{dropped}: {refused}"));
        assert_eq!(told(Some(Err(refused.clone())), failed_as_it_dropped), Err(UNCONFIRMED.to_string()));
        assert_eq!(told(Some(Err(refused.clone())), Err(refused.clone())), Err(refused));
        let lost = "the connection to the daemon is lost, so nothing was sent".to_string();
        assert_eq!(told(None, Err(lost.clone())), Err(lost));
    }

    /// Once the daemon has a response, the box shows its words and empties, unless the person wrote
    /// something new while it was being sent, which stays.
    #[test]
    fn a_response_the_daemon_has_shows_once_and_empties_the_box_unless_more_was_written() {
        let mut draft = written(WORDS);
        let words = draft.send().expect("sent");
        draft.ended(words, Ok(()));
        assert_eq!((draft.words.as_str(), draft.sent.as_deref()), ("", Some(WORDS)));

        let mut draft = written(WORDS);
        let words = draft.send().expect("sent");
        draft.words.push_str(" And the search page.");
        draft.ended(words, Ok(()));
        assert_eq!(draft.words, format!("{WORDS} And the search page."));
        assert_eq!(draft.sent.as_deref(), Some(WORDS));
    }
}
