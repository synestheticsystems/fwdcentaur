//! What is opened in place in a view, each with a thread of its own beneath it: a highlight beneath a message that
//! names it, or a step beneath its task. The page that draws the view may say something over it that holds of its
//! threads, as the panel over a session's page does (`companion/overlay/level_view.rs`), and so asks which those
//! are.

use super::{Hooks, ReplyKeeper};
use ankurah::EntityId;
use leptos::prelude::*;

/// The things opened in place in a view, which the page gives the view as context.
#[derive(Clone, Copy)]
pub struct OpenedInPlace(RwSignal<Vec<EntityId>>);

impl OpenedInPlace {
    /// Gives the views that are drawn from here on what they tell of a thing they open.
    pub fn provide() -> OpenedInPlace {
        let opened = OpenedInPlace(RwSignal::new(Vec::new()));
        provide_context(opened);
        opened
    }

    /// The view that is being drawn has `thing` opened in place, until what draws it there is taken down. No one is
    /// told on a page that does not ask.
    fn tell(thing: EntityId) {
        let Some(OpenedInPlace(opened)) = use_context() else { return };
        opened.update(|opened| opened.push(thing));
        on_cleanup(move || {
            // The view may be gone with it.
            opened.try_update(|opened| {
                // Once: the same highlight can be open beneath two messages.
                if let Some(at) = opened.iter().position(|open| *open == thing) {
                    opened.remove(at);
                }
            });
        });
    }

    /// Whether `is_it` holds of something opened in place; read inside a closure, which then runs again when
    /// what is opened changes.
    pub fn any(self, is_it: impl Fn(EntityId) -> bool) -> bool {
        self.0.with(|opened| opened.iter().any(|thing| is_it(*thing)))
    }
}

impl Hooks {
    /// What the card that draws `thing` opened in place beneath `above` is given: its row leaves out the lozenge of
    /// `above`, which shows just above it. The page that draws the view is told that the thing is open, for as long
    /// as what this is called in stands.
    pub fn opened_in_place(thing: EntityId, above: EntityId) -> Hooks {
        OpenedInPlace::tell(thing);
        Hooks { beneath: Some(above), reply_keeper: ReplyKeeper::given(), ..Hooks::default() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two messages of a thread name one highlight, which is opened beneath each and then folded beneath one, and
    /// beneath the other: the view has it open until the second is folded. A page that does not ask is told
    /// nothing.
    #[test]
    fn a_thing_is_opened_in_place_until_it_is_folded_wherever_it_was_opened() {
        let highlight = EntityId::from_bytes([1; 32]);
        Owner::new().with(|| OpenedInPlace::tell(highlight));
        let view = Owner::new();
        let opened = view.with(OpenedInPlace::provide);
        let is_open = || opened.any(|thing| thing == highlight);
        assert!(!is_open());
        let [beneath_one, beneath_another] = [(); 2].map(|()| {
            let drawn = view.with(Owner::new);
            drawn.with(|| OpenedInPlace::tell(highlight));
            drawn
        });
        assert!(is_open());
        beneath_one.cleanup();
        assert!(is_open(), "it is open beneath the other");
        beneath_another.cleanup();
        assert!(!is_open());
    }

    /// A highlight beneath a message, and a step beneath its task, are each given what their card takes as they are
    /// opened in place, and folded again: the page is told that each is open, until it is folded, and its card has the
    /// way to the page that keeps the replies sent from it.
    #[test]
    fn the_page_is_told_of_a_highlight_and_of_a_step_for_as_long_as_each_is_open() {
        let [message, highlight, task, step] = [1, 2, 3, 4].map(|n| EntityId::from_bytes([n; 32]));
        let view = Owner::new();
        let opened = view.with(OpenedInPlace::provide);
        view.with(|| provide_context(ReplyKeeper::new(|_, _| (), |_| false, |_, _| false, |_| ().into_any())));
        for (thing, above) in [(highlight, message), (step, task)] {
            let drawn = view.with(Owner::new);
            let hooks = drawn.with(|| Hooks::opened_in_place(thing, above));
            assert!(hooks.beneath == Some(above) && hooks.reply_keeper.is_some());
            assert!(opened.any(|open| open == thing) && !opened.any(|open| open != thing));
            drawn.cleanup();
            assert!(!opened.any(|_| true), "it is folded");
        }
    }
}
