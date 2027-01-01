//! What becomes of a text sent from a box when its write fails, so that no text a person wrote is
//! ever dropped: a box goes on taking words while a write is under way, and is often emptied or
//! closed as the write begins. The text goes back in its box where that is open and empty. Where
//! the box holds new words by then, or has closed, the new words stay as they are, and the text
//! shows beside the box with the reason its write failed, to be copied and sent again, until the
//! person dismisses it.

use leptos::prelude::*;

/// A text whose write failed and whose box could not take it back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unsent {
    text: String,
    /// Why the write failed.
    why: String,
}

/// Puts back `text`, sent from a box, whose write failed for the reason `why`. `held` is what the
/// box holds now, none for a box that has closed. The reason comes back to be shown at the box when
/// the box holds the text, taken back or never taken out; else the text goes to `apart`, with the
/// reason, and none comes back.
pub fn put_back(held: Option<&mut String>, apart: &mut Vec<Unsent>, text: String, why: String) -> Option<String> {
    match held {
        Some(held) if held.trim().is_empty() => *held = text,
        Some(held) if held.trim() == text.trim() => {}
        _ => {
            apart.push(Unsent { text, why });
            return None;
        }
    }
    Some(why)
}

/// Takes out `text`, which was put back after its write failed and has since been written, or is not to be:
/// from the box, where `held`, what the box holds now, is still that text, and from `apart`. New words in
/// the box stay as they are. Answers whether the box held it.
pub fn take_out(held: Option<&mut String>, apart: &mut Vec<Unsent>, text: &str) -> bool {
    apart.retain(|unsent| unsent.text != text);
    let held = held.filter(|held| held.trim() == text.trim());
    held.map(String::clear).is_some()
}

/// The unsent texts of one box that is no row's (a row's are its thread's, `ThreadState`).
#[derive(Clone, Copy)]
pub struct Apart(RwSignal<Vec<Unsent>>);

impl Apart {
    pub fn new() -> Apart {
        Apart(RwSignal::new(Vec::new()))
    }

    /// [`put_back`] for the box whose text is `held`: what the box is to show as the reason.
    pub fn put_back(self, held: Option<RwSignal<String>>, text: String, why: String) -> Option<String> {
        self.0.try_update(|apart| match held {
            Some(held) => held.try_update(|held| put_back(Some(held), apart, text, why)).flatten(),
            None => put_back(None, apart, text, why),
        })?
    }

    /// [`take_out`] for the box whose text is `held`.
    pub fn take_out(self, held: RwSignal<String>, text: &str) -> bool {
        let taken = held.try_update(|held| self.0.try_update(|apart| take_out(Some(held), apart, text)));
        taken.flatten() == Some(true)
    }

    /// The texts, each with its reason, for beside the box.
    pub fn view(self) -> impl IntoView {
        shown(self.0.into(), move |at| {
            self.0.update(|apart| {
                apart.remove(at);
            })
        })
    }
}

/// The class of a text that stands apart, by which the page finds that there is one: what holds it must
/// not go with the text unread (`companion/overlay/level_view.rs`).
pub const UNSENT: &str = "unsent-text";

/// The texts `apart`, each with why its write failed and a button that dismisses it, by its place.
pub fn shown(apart: Signal<Vec<Unsent>>, dismiss: impl Fn(usize) + Copy + Send + Sync + 'static) -> impl IntoView {
    move || {
        let text = move |(at, unsent): (usize, Unsent)| {
            view! {
                <div class=format!("msg {UNSENT}") role="status">
                    <p class="error">{unsent.why}</p>
                    <p class="content">{unsent.text}</p>
                    <span class="row-actions">
                        <button class="btn subtle tiny" title="Take this unsent text away" on:click=move |_| dismiss(at)>
                            "dismiss"
                        </button>
                    </span>
                </div>
            }
        };
        apart.get().into_iter().enumerate().map(text).collect::<Vec<_>>()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A box as it stands when a write of "ship it" fails, whether it takes the text back, and what
    /// it then holds.
    #[test]
    fn a_text_whose_write_failed_is_in_its_box_or_apart_with_the_reason_and_never_dropped() {
        let owner = Owner::new();
        owner.set();
        let (sent, why) = ("ship it", "the connection to the daemon is lost");
        for (case, held, taken_back, left) in [
            ("the box was emptied as the write began", Some(""), true, Some("ship it")),
            ("a blank was typed since", Some(" \n"), true, Some("ship it")),
            ("the box still holds the text", Some("ship it "), true, Some("ship it ")),
            ("new words were typed since", Some("and paint it"), false, Some("and paint it")),
            ("the box has closed", None, false, None),
        ] {
            let held = held.map(|text| RwSignal::new(text.to_string()));
            let apart = Apart::new();
            let reason = apart.put_back(held, sent.into(), why.into());
            assert_eq!(held.map(|held| held.get()).as_deref(), left, "{case}");
            if taken_back {
                assert_eq!(reason.as_deref(), Some(why), "{case}");
                assert_eq!(apart.0.get(), vec![], "{case}");
            } else {
                assert_eq!(reason, None, "{case}: the reason stands with the text");
                assert_eq!(apart.0.get(), vec![Unsent { text: sent.into(), why: why.into() }], "{case}");
            }
        }
    }

    /// "ship it" was put back, and has been written since: it goes from the box that still holds it, whatever
    /// blanks stand around it, and from beside one that held new words by then, which keeps them, as it keeps
    /// another text whose write failed.
    #[test]
    fn a_text_written_since_goes_from_its_box_and_from_beside_it_and_new_words_stay() {
        let beside = |text: &str| Unsent { text: text.into(), why: "lost".into() };
        for (held, apart, left) in [
            (Some("ship it"), vec![], Some("")),
            (Some("ship it \n"), vec![], Some("")),
            (Some("ship it, and paint it"), vec![], Some("ship it, and paint it")),
            (Some("and paint it"), vec![beside("ship it")], Some("and paint it")),
            (None, vec![beside("ship it")], None),
        ] {
            let was_held = left == Some("");
            let (mut held, mut apart) = (held.map(String::from), [apart, vec![beside("sand it")]].concat());
            assert_eq!(take_out(held.as_mut(), &mut apart, "ship it"), was_held);
            assert_eq!((held.as_deref(), apart), (left, vec![beside("sand it")]));
        }
    }

    #[test]
    fn a_second_failure_leaves_the_text_of_the_first() {
        let mut apart = Vec::new();
        for text in ["one", "two"] {
            put_back(Some(&mut "new words".to_string()), &mut apart, text.into(), "lost".into());
        }
        assert_eq!(apart.iter().map(|unsent| unsent.text.as_str()).collect::<Vec<_>>(), ["one", "two"]);
    }

    /// What would take a text away with what holds it asks the page for the class first, and for the text in
    /// it: both are there while a text stands apart, and not where none does.
    #[test]
    fn a_text_that_stands_apart_is_drawn_with_the_class_it_is_found_by() {
        let owner = Owner::new();
        owner.set();
        let unsent = Unsent { text: "ship it".into(), why: "the daemon is away".into() };
        for (apart, is_found) in [(vec![unsent], true), (vec![], false)] {
            let drawn = view! { <div>{shown(Signal::stored(apart), |_| ())}</div> }.to_html();
            assert_eq!(drawn.contains(&format!("class=\"msg {UNSENT}\"")), is_found, "{drawn}");
            assert_eq!(drawn.contains("<p class=\"content\">ship it</p>"), is_found, "{drawn}");
        }
    }
}
