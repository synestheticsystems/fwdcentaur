//! What the messages of the new store say of themselves beside their words.

use ankurah::ComponentId;
use ankurah_commons::records::{Closed, Edited};

use super::selections::Selections;
use crate::carry::translation::{Present, Translation};
use crate::fwd::commons::component;
use crate::fwd::former::own::Own;

#[derive(Debug, PartialEq, Eq)]
pub struct Messages {
    /// Those that were edited, which are in the Commons' `Edited`.
    pub edited: usize,
    /// Those that were ever resolved, which are in its `Closed`, those that are active again among them.
    pub closed: usize,
    pub selections: Selections,
}

impl Messages {
    pub fn of(own: &Own, translation: &Translation) -> Self {
        Self { edited: 0, closed: 0, selections: Selections::of(own, translation) }
    }

    /// Counts a message that is carried.
    pub fn count(&mut self, message: &Present) {
        let is_in = |component| usize::from(message.components.contains(&ComponentId::EntityId(component)));
        self.edited += is_in(component::<Edited>());
        self.closed += is_in(component::<Closed>());
        self.selections.count(message);
    }
}
