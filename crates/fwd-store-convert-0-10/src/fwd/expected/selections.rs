//! The properties by which fwd selects messages. A store's tables have a column for a property from the
//! first record on that holds a value for it. Where none ever did, Ankurah puts a selection that names it
//! aside and loads every record of the store in one statement, which fails past as many as SQLite binds.

use ankurah::{EntityId, PropertyId};
use ankurah_commons::messaging::Message;
use ankurah_commons::records::Created;

use crate::carry::translation::{Present, Translation};
use crate::fwd::commons::property;
use crate::fwd::former::kinds::{Kind, PLACEMENT, PROJECT_OF};
use crate::fwd::former::own::Own;
use crate::fwd::refusal::Refusal;

/// Those of them that the comment of a hold holds a value for.
const VALUED_BY_A_HOLDS_COMMENT: [&str; 5] = ["project", "by", "status", "context", "task"];

/// How many messages of the new store hold a value for each of the ten.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Selections(Vec<HeldBy>);

#[derive(Debug, Clone, PartialEq, Eq)]
struct HeldBy {
    property: &'static str,
    /// None where the store does not define it, so that no message can hold a value for it.
    id: Option<PropertyId>,
    messages: usize,
}

impl Selections {
    pub fn of(own: &Own, translation: &Translation) -> Self {
        let of_fwds_own = |label: &str, name| {
            let new = own.property(label, name).and_then(|old| translation.record_ids.get(&old).copied());
            (name, new)
        };
        let of_the_commons = |name, id: EntityId| (name, Some(id));
        let message = Kind::Message.component();
        let ten = [
            of_fwds_own(PLACEMENT, PROJECT_OF),
            of_the_commons("by", property::<Created>("by")),
            of_fwds_own(message, "status"),
            of_fwds_own(message, "context"),
            of_fwds_own(message, "task"),
            of_fwds_own(message, "anchor"),
            of_fwds_own(message, "scope"),
            of_fwds_own(message, "decision"),
            of_the_commons("reply_to", property::<Message>("reply_to")),
            of_the_commons("thread", property::<Message>("thread")),
        ];
        let none_yet =
            |(property, id): (_, Option<EntityId>)| HeldBy { property, id: id.map(PropertyId::EntityId), messages: 0 };
        Self(ten.map(none_yet).into())
    }

    /// Counts a message that is carried.
    pub fn count(&mut self, message: &Present) {
        for holders in &mut self.0 {
            holders.messages += usize::from(holders.id.is_some_and(|id| message.value(&id).is_some()));
        }
    }

    /// Counts `comments` more, each of which says why a task is on hold.
    pub fn count_comments_of_holds(&mut self, comments: usize) {
        for holders in self.0.iter_mut().filter(|holders| VALUED_BY_A_HOLDS_COMMENT.contains(&holders.property)) {
            holders.messages += comments;
        }
    }

    /// Each of the ten with how many messages hold a value for it.
    pub fn counts(&self) -> impl Iterator<Item = (&'static str, usize)> + '_ {
        self.0.iter().map(|holders| (holders.property, holders.messages))
    }

    /// The refusals of a store of `records` records, of every sort together, where one statement can load no more
    /// than `most`.
    pub fn without_a_holder(&self, records: usize, most: usize) -> impl Iterator<Item = Refusal> + '_ {
        let none = self.0.iter().filter(move |holders| holders.messages == 0 && records > most);
        none.map(move |holders| Refusal::NoHolder { property: holders.property, records })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fwd::expected::bound::LIMITS;

    #[test]
    fn a_property_that_no_message_holds_refuses_a_store_of_more_records_than_sqlite_binds() {
        let holders = |property, messages| HeldBy { property, id: None, messages };
        let selections = Selections(vec![holders("task", 1), holders("scope", 0), holders("thread", 0)]);
        let most = LIMITS.in_a_statement;
        assert_eq!(selections.without_a_holder(32_766, most).count(), 0);
        let refused: Vec<_> = selections.without_a_holder(32_767, most).collect();
        let [Refusal::NoHolder { property: "scope", records: 32_767 }, Refusal::NoHolder { property: "thread", .. }] =
            refused.as_slice()
        else {
            panic!("{refused:?}")
        };
    }
}
