//! What must be known of fwd to carry its store: what it kept in the former format, where each thing goes,
//! and what a build of it on Ankurah 0.10.2 must find.

mod added;
pub mod checkouts;
pub mod commons;
pub mod expected;
pub mod former;
pub mod plan;
mod refusal;

use self::commons::Minted;
use self::expected::bound::LIMITS;
use self::expected::Expected;
use self::former::holds::Holds;
use self::former::kinds::Kinds;
use self::former::known::known;
use self::former::messages;
use self::former::own::Own;
use self::plan::not_carried::NotCarried;
use crate::carry::added::Added;
use crate::carry::c8df01cc::survey::Survey;
use crate::carry::new_store::row_order::RowOrder;
use crate::carry::new_store::Contents;
use crate::carry::translation::{Translation, TranslationError};

pub use refusal::{Refusal, Refusals};

/// All that a store of fwd's becomes, worked out before anything is written.
#[derive(Debug)]
pub struct Conversion {
    pub not_carried: NotCarried,
    pub kinds: Kinds,
    pub holds: Holds,
    /// How many messages were resolved and made active again since, however they stand now.
    pub made_active_again: usize,
    pub translation: Translation,
    pub added: Added,
    /// The time that all of what is added bears but for the comments of holds.
    pub added_at: u64,
    pub row_order: RowOrder,
    pub expected: Expected,
}

impl Conversion {
    /// Works out what `survey` becomes, or gives everything that refuses it: all that the old store is
    /// refused for, and where there is nothing of that, all that fwd would miss in the new one.
    pub fn of(survey: &Survey, minted: &Minted) -> Result<Self, Refusals> {
        let own = Own::of(&survey.catalog).map_err(Refusals)?;

        let mut refused = Vec::new();
        if let Err(unknown) = survey.require_known(&known(minted)) {
            refused.extend(unknown.0.into_iter().map(Refusal::Unknown));
        }
        refused.extend(plan::moved_and_not_defined(&own));
        let (not_carried, of_these) = NotCarried::of(survey, &own, minted);
        refused.extend(of_these);
        let (kinds, of_these) = Kinds::of(survey, minted, |record| !not_carried.contains(record));
        refused.extend(of_these);
        refused.extend(messages::refused(survey, &own, &kinds));
        let (holds, of_these) = Holds::of(survey, &own, &kinds);
        refused.extend(of_these);
        refused.extend(added::refused(&own, &kinds, &holds));
        let translated = Translation::of(survey, &plan::plan(survey, &own, minted, &not_carried));
        let translation = match translated {
            Ok(translation) if refused.is_empty() => translation,
            Ok(_) => return Err(Refusals(refused)),
            Err(TranslationError::Refused(of_these)) => {
                refused.extend(of_these.0.into_iter().map(Refusal::Carrying));
                return Err(Refusals(refused));
            }
            Err(error @ TranslationError::NotTwiceAlike(_)) => {
                refused.push(Refusal::NotTwiceAlike(error));
                return Err(Refusals(refused));
            }
        };

        let expected = Expected::of(&own, &kinds, &holds, &translation, LIMITS).map_err(Refusals)?;
        let added_at = survey.latest_time().expect("a store with the Commons' definitions has events");
        let added = added::make(&own, &kinds, &holds, &translation, added_at);
        let added = added.map_err(|error| Refusals(vec![Refusal::NotAdded(error)]))?;
        let made_active_again = messages::made_active_again(survey, &own);
        let row_order = RowOrder::of(survey, &translation);
        Ok(Self { not_carried, kinds, holds, made_active_again, translation, added, added_at, row_order, expected })
    }

    /// What the new store is to hold, with how much of it the kinds of the old records and the holds say there
    /// is.
    pub fn contents(&self) -> Contents<'_> {
        Contents {
            components: &self.expected.commons,
            translation: &self.translation,
            added: &self.added,
            row_order: &self.row_order,
            records: self.expected.inventory.records(),
            events: self.expected.inventory.events(),
        }
    }
}

#[cfg(test)]
pub(crate) mod made_store;
#[cfg(test)]
mod tests;
