//! How old what a session holds is to it, and whether it still stands there, fades or is forgotten. What a
//! session does not use fades as the session goes on working, and not while it is idle, so the age of a thing
//! is counted in the session's active hours (`crate::active_hours`) and never read off the clock
//! (docs/DECISIONS.md, D288, "A row on the Current Session page shows how fresh it is, by a small age and a
//! subtle colour, measured in the session's active hours"). The rule is here alone, with each number it goes
//! by, and reads nothing: whoever asks gives it the hours and the times of the last uses
//! (`crate::last_uses`). Nothing is written for what it says, and nothing is closed, ended or taken off a
//! session by age.

use crate::calendar::hour_of;
use std::collections::BTreeSet;

/// The age, in active hours, of a thing that a session last used at `last_use`, in milliseconds since the
/// epoch: how many of the session's active hours began after the hour `last_use` falls in. The hour of the
/// use counts 0, whether or not the session's agents were at work in it, and so does all the time until the
/// session's next active hour, however long that is.
///
/// `hours` are the session's active hours from that of `last_use` on, or from an earlier one on
/// (`active_hours::of_session`). The first that counts is the one after the hour of the use, so that from any
/// later one on hours that age the thing may be missing.
pub fn age(last_use: i64, hours: &BTreeSet<i64>) -> usize {
    let used_in = hour_of(last_use);
    hours.iter().rev().take_while(|hour| **hour > used_in).count()
}

/// What a session holds and may leave unused, by the lines each goes by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum HeldKind {
    Question,
    /// A task that is worked on now (`rules::ListedAs::Active`).
    ActiveTask,
    /// A task that is next up or on hold (`rules::ListedAs`): it waits by somebody's choice, and not for want
    /// of use, so it stands at every age.
    WaitingTask,
    Intention,
    Memory,
}

/// The ages, in active hours, at which a thing of one kind passes from one [`Fading`] to the next.
struct Lines {
    /// The last age at which it stands, which a mention of it weighs by too ([`Age::of`]). For a task that
    /// waits, which stands past it as well ([`Fading::of`]), it is there for that alone.
    stands_to: usize,
    /// The last age at which it fades, past which it is forgotten; none for a kind that is never forgotten,
    /// since somebody owes it or works by it.
    fades_to: Option<usize>,
}

impl HeldKind {
    fn lines(self) -> Lines {
        match self {
            HeldKind::Memory => Lines { stands_to: 8, fades_to: Some(24) },
            HeldKind::Question | HeldKind::Intention => Lines { stands_to: 8, fades_to: None },
            HeldKind::ActiveTask | HeldKind::WaitingTask => Lines { stands_to: 4, fades_to: None },
        }
    }
}

/// The last age, in active hours, at which a thing is fresh, whatever its kind: about one full day of a
/// session's work. With [`RECENT_TO`] it gives the steps of the tone in which a thing's age is drawn
/// (`session_view::Freshness`), which say the age alone: how far the thing has faded is for the lines of its
/// kind to say ([`Fading`]), whose numbers are their own.
pub(crate) const FRESH_TO: usize = 8;

/// The last age, in active hours, at which a thing is recent, past which it is old.
pub(crate) const RECENT_TO: usize = 24;

/// A way in which a session uses a thing. Being printed, listed, shown or found is none.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum UseKind {
    /// Work on it, its coming to the session among it.
    Work,
    /// A touch of a memory, by which an agent says on purpose that it bore on its work.
    Touch,
    /// The naming of it, in a message or in the words of a touch, among few others ([`is_inventory`]).
    Mention,
}

/// When a session last used a thing, in each of the ways it may, in milliseconds since the epoch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LastUses {
    /// No earlier than its coming to the session, so that there always is one.
    pub work: i64,
    pub touch: Option<i64>,
    pub mention: Option<i64>,
}

impl LastUses {
    /// When the session last worked on the thing or touched it, whichever is later; a mention is left out.
    /// [`Age::of`] needs the session's active hours from there on: a mention before it makes the thing no
    /// younger, and the hours since a later one are among them.
    pub fn latest_work_or_touch(&self) -> i64 {
        self.touch.map_or(self.work, |touch| touch.max(self.work))
    }
}

/// How old a thing is to a session, by all its uses there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Age {
    pub active_hours: usize,
    /// The use that it is counted from: of work and a touch, the one in the later hour of the clock, also where
    /// no active hour came between them and the thing is as old by either, and the work where both are of one
    /// hour; and a mention only where it makes the thing younger than that one does.
    pub given_by: UseKind,
}

impl Age {
    /// The least age that any of `uses` gives a thing of `kind`. Work and a touch are as old as they are
    /// ([`age`]). A mention counts as a use that was already one hour past the kind's first line when it was
    /// made: it keeps a thing from being forgotten for as long as such a use would, and never makes one stand.
    ///
    /// `hours` are the session's active hours from that of [`LastUses::latest_work_or_touch`] on, or from an
    /// earlier one on.
    pub fn of(kind: HeldKind, uses: &LastUses, hours: &BTreeSet<i64>) -> Age {
        let (at, given_by) = match uses.touch {
            Some(touch) if hour_of(touch) > hour_of(uses.work) => (touch, UseKind::Touch),
            _ => (uses.work, UseKind::Work),
        };
        let latest = Age { active_hours: age(at, hours), given_by };
        let mentioned = uses
            .mention
            .map(|at| Age { active_hours: kind.lines().stands_to + 1 + age(at, hours), given_by: UseKind::Mention });
        mentioned.filter(|mentioned| mentioned.active_hours < latest.active_hours).unwrap_or(latest)
    }
}

/// How far a thing has faded in a session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Fading {
    Stands,
    Fades,
    /// A memory alone, which a touch or work on it makes stand again and a mention makes fade.
    Forgotten,
    /// A use of it, or an active hour of the session, could not be read. It is never taken for one that
    /// fades or is forgotten.
    NotKnown,
}

impl Fading {
    /// How far a thing of `kind` has faded at `age`; not known where its age is not.
    pub fn of(kind: HeldKind, age: Option<Age>) -> Fading {
        let Some(Age { active_hours, .. }) = age else { return Fading::NotKnown };
        let Lines { stands_to, fades_to } = kind.lines();
        if kind == HeldKind::WaitingTask || active_hours <= stands_to {
            Fading::Stands
        } else if fades_to.is_none_or(|last| active_hours <= last) {
            Fading::Fades
        } else {
            Fading::Forgotten
        }
    }
}

/// Whether a message, or the words of a touch, that names so many distinct tasks, questions, intentions and
/// memories lists them rather than uses any: it then counts as a mention of none.
pub fn is_inventory(named: usize) -> bool {
    named > 3
}
