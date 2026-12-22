//! The intentions the person removed from this session from the companion view, kept by the page
//! from the moment the removal is sent until the person dismisses it or the page loads again, and
//! nowhere else. Taken off every principal of the session's own thread that held it, an intention
//! leaves the session's document, and its row with it; the page keeps, where the row stood, what
//! became of the removal: once the daemon has it, the title struck through, that it is off this
//! session, and the reason the person gave, so that they see what they did. A removal the
//! connection's drop left unconfirmed may have gone to the page's own store alone, which the page's
//! next read takes for the daemon's, so the row goes then too: what the person wrote and why the
//! daemon has not confirmed it stay in the row's place, as `replies.rs` keeps a reply. A removal the
//! daemon has is done with once a read of the view begun since lists its row, as when the intention
//! is assigned to the session again, so that it never hides the live row, whether or not a read
//! between showed the row gone; a document read before may list the row still, and the removal
//! stands in its place meanwhile.

use crate::companion::record::kind_mark;
use crate::companion::section::SectionAt;
use ankurah::EntityId;
use fwd_core::session_view::RowKind;
use leptos::prelude::*;
use std::collections::BTreeMap;

/// What the page says once the daemon has a removal. The intention is not withdrawn, so whoever
/// else holds it still does; the page does not know whether anyone does.
const REMOVED: &str = "Removed from this session; it stays wherever else it is held.";

/// The removals sent from this page, by the intention each removes.
#[derive(Debug, Default)]
pub struct Removals(BTreeMap<EntityId, Removal>);

/// A removal sent from this page.
#[derive(Debug)]
pub struct Removal {
    /// Where the intention's row stood when it was sent, which the removal takes once the row is
    /// gone.
    place: Place,
    /// The intention's title as its row showed it, which the removal shows once the row is gone.
    title: String,
    /// The reason the person gave, as the note on the removal, when they gave one.
    reason: Option<String>,
    pub standing: Standing,
}

/// Where a row stands: in which section, and at which place in the rows that section draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place {
    at: SectionAt,
    index: usize,
}

/// Where a removal stands.
#[derive(Debug)]
pub enum Standing {
    Sending,
    /// The daemon has it: the intention is off the session. So many reads of the view had started
    /// when it did, so that a later read shows the session as the removal left it or as it is since.
    Made {
        reads_started: u64,
    },
    /// It ended with this error, which says why the daemon has not confirmed it.
    Failed(anyhow::Error),
}

impl Removals {
    /// The intention `intention`, titled `title`, whose row stands at `place`, is being removed,
    /// with `reason` as its note: whether it is, which it is unless its removal is being sent
    /// already. This removal takes the place of one that failed.
    pub fn start(&mut self, intention: EntityId, place: Place, title: String, reason: Option<String>) -> bool {
        if self.0.get(&intention).is_some_and(|r| matches!(r.standing, Standing::Sending)) {
            return false;
        }
        self.0.insert(intention, Removal { place, title, reason, standing: Standing::Sending });
        true
    }

    /// The removal of `intention` ended with `outcome`, `reads_started` reads of the view having
    /// started by then.
    pub fn end(&mut self, intention: EntityId, outcome: anyhow::Result<()>, reads_started: u64) {
        if let Some(removal) = self.0.get_mut(&intention) {
            removal.standing = match outcome {
                Ok(()) => Standing::Made { reads_started },
                Err(why) => Standing::Failed(why),
            };
        }
    }

    /// The person is done with the removal of `intention`.
    pub fn dismiss(&mut self, intention: EntityId) {
        self.0.remove(&intention);
    }

    /// The removal of `intention`, while one is kept.
    pub fn get(&self, intention: EntityId) -> Option<&Removal> {
        self.0.get(&intention)
    }

    /// Whether the daemon has the removal of `intention`, while one is kept.
    pub fn made(&self, intention: EntityId) -> bool {
        self.get(intention).is_some_and(|r| matches!(r.standing, Standing::Made { .. }))
    }

    /// Whether the removal of `intention` is drawn in place of its row, given whether the document
    /// the read numbered `read` gave `lists` the row: once the daemon has it, until a read begun
    /// since lists the row; and once the row is gone, whatever became of it. Until then the row
    /// shows the removal under way or why it failed.
    pub fn stands_for(&self, intention: EntityId, lists: bool, read: u64) -> bool {
        self.get(intention)
            .is_some_and(|r| !lists || matches!(r.standing, Standing::Made { reads_started } if read <= reads_started))
    }

    /// The document the read numbered `read` gave `lists` the row of `intention` or not: a removal
    /// the daemon has is done with once it no longer stands for the row listed. Whether it is.
    pub fn saw(&mut self, intention: EntityId, lists: bool, read: u64) -> bool {
        let done = lists && self.made(intention) && !self.stands_for(intention, lists, read);
        if done {
            self.0.remove(&intention);
        }
        done
    }

    /// The rows the section `at` draws, `listed` being those the document lists: each removal from
    /// it whose row the document no longer lists put back at its place.
    pub fn in_place(&self, at: SectionAt, mut listed: Vec<EntityId>) -> Vec<EntityId> {
        let mut gone: Vec<(usize, EntityId)> = (self.0.iter())
            .filter(|(id, r)| r.place.at == at && !listed.contains(id))
            .map(|(id, r)| (r.place.index, *id))
            .collect();
        // Put back in the order they stood, each at a place counted among those before it.
        gone.sort();
        for (index, id) in gone {
            listed.insert(index.min(listed.len()), id);
        }
        listed
    }

    /// Where the row of `intention` stands in the section `at`, `listed` being the rows the
    /// document lists there.
    pub fn place_of(&self, at: SectionAt, listed: Vec<EntityId>, intention: EntityId) -> Place {
        let drawn = self.in_place(at, listed);
        Place { at, index: drawn.iter().position(|id| *id == intention).unwrap_or(drawn.len()) }
    }
}

/// The removal of `intention`, in place of its row: its title, struck through once the daemon has
/// it, what became of it, the reason the person gave, and Dismiss, which takes it away.
#[component]
pub fn RemovalReceipt(intention: EntityId) -> impl IntoView {
    let removals = expect_context::<RwSignal<Removals>>();
    // Nothing once it is dismissed.
    let shown = Memo::new(move |_| {
        removals.with(|r| {
            let removal = r.get(intention)?;
            let standing = match &removal.standing {
                Standing::Sending => None,
                Standing::Made { .. } => Some(Ok(())),
                Standing::Failed(why) => Some(Err(format!("{why:#}"))),
            };
            Some((removal.title.clone(), removal.reason.clone(), standing))
        })
    });
    move || {
        shown.get().map(|(title, reason, standing)| {
            let sending = standing.is_none();
            let made = matches!(standing, Some(Ok(())));
            let said = match standing {
                None => view! { <p>"Removing it from this session…"</p> }.into_any(),
                Some(Ok(())) => view! { <p>{REMOVED}</p> }.into_any(),
                Some(Err(why)) => {
                    view! { <p>"Removing it from this session: " <span class="error">{why}</span></p> }.into_any()
                }
            };
            view! {
                <li class="record intention-row" class:removed=made>
                    <div class="record-head">
                        // The caret's room, so that the title stands where the others' do.
                        <span aria-hidden="true"></span>
                        {kind_mark(RowKind::Intention)}
                        <span class="record-title"><span class="closed-title">{title}</span></span>
                    </div>
                    <div class="record-body removal-receipt" role="status">
                        {said}
                        {reason.map(|reason| view! { <p class="removal-reason">{reason}</p> })}
                        <div class="record-footer">
                            <button type="button" class="btn subtle" disabled=sending
                                on:click=move |_| removals.update(|r| r.dismiss(intention))>
                                "Dismiss"
                            </button>
                        </div>
                    </div>
                </li>
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::anyhow;
    use fwd_core::session_view::ListKind;

    fn id(n: u8) -> EntityId {
        EntityId::from_bytes([n; 32])
    }

    fn intentions() -> SectionAt {
        SectionAt::root(ListKind::ActiveIntentions)
    }

    const TITLE: &str = "Readers keep their place";

    /// A removal shows in its row's place from the moment the daemon has it, before the view is
    /// read again, and stays where the row stood once the row leaves the document, until the
    /// person dismisses it; a removal being sent is not sent twice.
    #[test]
    fn a_removal_the_daemon_has_stands_where_its_row_stood_until_the_person_dismisses_it() {
        let (first, removed, last) = (id(1), id(2), id(3));
        let mut removals = Removals::default();
        let place = removals.place_of(intentions(), vec![first, removed, last], removed);
        assert!(removals.start(removed, place, TITLE.into(), Some("Only the list page.".into())));
        assert!(!removals.start(removed, place, TITLE.into(), None), "sent twice");
        assert!(!removals.stands_for(removed, true, 1), "the row shows it being sent");
        removals.end(removed, Ok(()), 1);
        assert!(removals.stands_for(removed, true, 1), "made, before the view is read again");
        assert_eq!(removals.in_place(intentions(), vec![first, last]), [first, removed, last], "where its row stood");
        assert_eq!(
            removals.in_place(SectionAt::root(ListKind::ActiveTasks), vec![first]),
            [first],
            "in its own section alone"
        );
        let kept = removals.get(removed).expect("the removal is kept");
        assert_eq!((kept.title.as_str(), kept.reason.as_deref()), (TITLE, Some("Only the list page.")));
        removals.dismiss(removed);
        assert_eq!(removals.in_place(intentions(), vec![first, last]), [first, last], "kept once dismissed");
    }

    /// A removal that failed leaves the row as it is while the document lists it, the row saying
    /// why, and stands in its place with the person's reason and why once the row is gone, as one
    /// the connection's drop left unconfirmed makes it go.
    #[test]
    fn a_removal_that_failed_keeps_the_persons_reason_and_why_once_its_row_is_gone() {
        let (removed, other) = (id(1), id(2));
        let mut removals = Removals::default();
        let place = removals.place_of(intentions(), vec![removed, other], removed);
        removals.start(removed, place, TITLE.into(), Some("Only the list page.".into()));
        removals.end(removed, Err(anyhow!("it may or may not have reached the daemon")), 1);
        assert!(!removals.stands_for(removed, true, 2), "the row shows why while it is listed");
        assert!(removals.stands_for(removed, false, 2));
        assert_eq!(removals.in_place(intentions(), vec![other]), [removed, other]);
        let kept = removals.get(removed).expect("the removal is kept");
        assert_eq!(kept.reason.as_deref(), Some("Only the list page."));
        assert!(
            matches!(&kept.standing, Standing::Failed(why) if why.to_string() == "it may or may not have reached the daemon")
        );
        assert!(removals.start(removed, place, TITLE.into(), None), "sent again");
    }

    /// A removal the daemon has stands for its row until a read begun since lists the row, as when
    /// the intention is assigned to the session again, though no read between showed the row gone:
    /// then it is done with, and the live row shows. A document from a read begun before the daemon
    /// had it, shown after, may list the row still, and does not end it.
    #[test]
    fn a_removal_is_done_with_once_a_read_begun_since_lists_its_row() {
        let (removed, other) = (id(1), id(2));
        let mut removals = Removals::default();
        let place = removals.place_of(intentions(), vec![removed, other], removed);
        removals.start(removed, place, TITLE.into(), None);
        assert!(!removals.saw(removed, true, 3), "being sent, it ends nothing");
        removals.end(removed, Ok(()), 4);
        assert!(removals.stands_for(removed, true, 3), "read before the daemon had it");
        assert!(removals.stands_for(removed, true, 4), "begun before the daemon had it, shown after");
        assert!(!removals.saw(removed, true, 4));
        assert!(!removals.stands_for(removed, true, 5), "the row back shows, not the removal");
        assert!(removals.saw(removed, true, 5), "and the removal is done with");
        assert!(removals.get(removed).is_none());
        assert_eq!(removals.in_place(intentions(), vec![removed, other]), [removed, other]);
    }

    /// A removal the daemon has stands where its row was while reads begun since find the row gone,
    /// and is done with once a later one lists it.
    #[test]
    fn a_removal_stands_where_its_row_was_until_a_later_read_lists_it() {
        let (removed, other) = (id(1), id(2));
        let mut removals = Removals::default();
        let place = removals.place_of(intentions(), vec![removed, other], removed);
        removals.start(removed, place, TITLE.into(), None);
        removals.end(removed, Ok(()), 1);
        assert!(!removals.saw(removed, false, 2));
        assert!(removals.stands_for(removed, false, 2));
        assert_eq!(removals.in_place(intentions(), vec![other]), [removed, other]);
        assert!(removals.saw(removed, true, 3));
        assert!(removals.get(removed).is_none());
    }

    /// Rows removed one after another each go back where they stood, however many left before
    /// them.
    #[test]
    fn rows_removed_one_after_another_each_go_back_where_they_stood() {
        let [a, b, c, d, e] = [1, 2, 3, 4, 5].map(id);
        let mut removals = Removals::default();
        let place = removals.place_of(intentions(), vec![a, b, c, d, e], b);
        removals.start(b, place, TITLE.into(), None);
        removals.end(b, Ok(()), 1);
        let place = removals.place_of(intentions(), vec![a, c, d, e], d);
        removals.start(d, place, TITLE.into(), None);
        removals.end(d, Ok(()), 2);
        assert_eq!(removals.in_place(intentions(), vec![a, c, e]), [a, b, c, d, e]);
        assert_eq!(removals.in_place(intentions(), vec![e]), [e, b, d], "at the end, where fewer rows are left");
    }
}
