//! What becomes of a text sent from a box when its write fails, so that no text a person wrote is
//! ever dropped: a box goes on taking words while a write is under way, and is often emptied or
//! closed as the write begins. The text goes back in its box where that is open and empty. Where
//! the box holds new words by then, or has closed, the new words stay as they are, and the text
//! shows beside the box with the reason its write failed, to be copied and sent again, until the
//! person dismisses it. A page that keeps the text itself, as a session's page keeps a reply that was left
//! unconfirmed, shows it there in place of that ([`Apart::leave_to_page`]).

use leptos::prelude::*;

/// A text whose write failed and whose box could not take it back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unsent {
    text: String,
    /// Why the write failed.
    why: String,
}

/// Why something the person did at a box or in its row failed, as it is said there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reason {
    why: String,
    /// The text whose write failed so, which its box held again as it did; none for anything else that failed.
    of: Option<String>,
    /// Whether the page keeps that text, and shows it with the reason while the box does not hold it.
    is_left_to_page: bool,
}

impl Reason {
    /// Why something failed that was no write of a text in a box.
    pub fn of_no_text(why: String) -> Reason {
        Reason { why, of: None, is_left_to_page: false }
    }

    /// Why the write of `text` failed, which its box holds.
    pub fn of(text: String, why: String) -> Reason {
        Reason { why, of: Some(text), is_left_to_page: false }
    }

    /// The page keeps `text`: where the reason is of that, it is said only over the words.
    pub fn leave_to_page(&mut self, text: &str) {
        self.is_left_to_page |= self.is_of(text);
    }

    /// The reason as it is said at a box that holds `held`. That of a text the person goes on writing stands
    /// meanwhile, unless the page shows it with the text.
    pub fn said_over(&self, held: &str) -> Option<String> {
        (!self.is_left_to_page || self.is_of(held.trim())).then(|| self.why.clone())
    }

    /// Whether the write of `text` is what failed, and not that of another text, which may have failed for the
    /// same reason.
    pub fn is_of(&self, text: &str) -> bool {
        self.of.as_deref() == Some(text)
    }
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
/// the box stay as they are. What the box says of it goes as well, which is its holder's to take away
/// ([`Reason::is_of`]).
pub fn take_out(held: Option<&mut String>, apart: &mut Vec<Unsent>, text: &str) {
    apart.retain(|unsent| unsent.text != text);
    if let Some(held) = held.filter(|held| held.trim() == text.trim()) {
        held.clear();
    }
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

    /// [`take_out`] for the box whose text is `held` and which says `reason`.
    pub fn take_out(self, held: RwSignal<String>, reason: RwSignal<Option<Reason>>, text: &str) {
        held.try_update(|held| self.0.try_update(|apart| take_out(Some(held), apart, text)));
        reason.try_update(|reason| *reason = reason.take().filter(|reason| !reason.is_of(text)));
    }

    /// The page keeps `text`, which was sent from the box that says `reason`, and was put back: it shows the text
    /// with its reason while the box does not hold it, so it stands here no more.
    pub fn leave_to_page(self, reason: RwSignal<Option<Reason>>, text: &str) {
        self.0.try_update(|apart| take_out(None, apart, text));
        reason.try_update(|reason| reason.iter_mut().for_each(|reason| reason.leave_to_page(text)));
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
            let (mut held, mut apart) = (held.map(String::from), [apart, vec![beside("sand it")]].concat());
            take_out(held.as_mut(), &mut apart, "ship it");
            assert_eq!((held.as_deref(), apart), (left, vec![beside("sand it")]));
        }
    }

    /// "ship it" was not written, and neither was "and paint it", which the person wrote over it in the same box:
    /// that is in the box, and both failed for the same reason. Once the first is written, the second stays with
    /// its reason, which goes as the second is written.
    #[test]
    fn a_reason_goes_with_its_own_text_and_not_with_another_that_failed_for_the_same() {
        let owner = Owner::new();
        owner.set();
        let (held, apart) = (RwSignal::new("and paint it".to_string()), Apart::new());
        let of = |text: &str| Some(Reason::of(text.into(), "lost".into()));
        let reason = RwSignal::new(of("and paint it"));
        apart.take_out(held, reason, "ship it");
        assert_eq!((held.get().as_str(), reason.get()), ("and paint it", of("and paint it")));
        apart.take_out(held, reason, "and paint it");
        assert_eq!((held.get().as_str(), reason.get()), ("", None));
    }

    /// "ship it" was not written, and the page keeps it: put back in an empty box, its reason is said there while the
    /// box holds the words, and not over others that the person writes; put beside a box of other words, it does not
    /// stand there, as the page shows it. A text that the page does not keep stands there, and the reason of one
    /// in its box stays as the person writes on.
    #[test]
    fn a_text_that_the_page_keeps_is_said_to_have_failed_only_over_its_own_words() {
        let owner = Owner::new();
        owner.set();
        for (held, page_keeps_it) in [("", true), ("and paint it", true), ("", false), ("and paint it", false)] {
            let (held, apart) = (RwSignal::new(held.to_string()), Apart::new());
            let was_empty = held.get().is_empty();
            let reason = RwSignal::new(
                apart
                    .put_back(Some(held), "ship it".into(), "lost".into())
                    .map(|why| Reason::of("ship it".into(), why)),
            );
            if page_keeps_it {
                apart.leave_to_page(reason, "ship it");
            }
            let said_over = |held| reason.get().and_then(|reason| reason.said_over(held));
            assert_eq!(said_over("ship it ").is_some(), was_empty);
            assert_eq!(said_over("ship it now").is_some(), was_empty && !page_keeps_it);
            assert_eq!(apart.0.get().is_empty(), was_empty || page_keeps_it);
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
