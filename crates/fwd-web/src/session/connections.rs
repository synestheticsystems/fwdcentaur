//! The connections the page's socket makes, counted, so that a graph's writes can be held to the one
//! that is up (`ProjectGraph::with_write_gate`): the socket client says whether it is connected, and
//! not which connection it is, and one that dropped and came back looks like one that never dropped.

use ankurah::signals::{Peek, Subscribe, SubscriptionGuard};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

/// Counts the connections of one socket client for as long as it is kept.
pub(super) struct Connections {
    count: Arc<Count>,
    _watch: SubscriptionGuard,
}

#[derive(Default)]
struct Count {
    made: AtomicU64,
    up: AtomicBool,
}

impl Connections {
    /// Counts from now on, `connected` saying whether a connection is up. It listens and does not
    /// look when it is asked, since a look could miss a drop and a return between two looks: the
    /// client says that a connection has dropped before it tries again, and a listener runs inside
    /// that change.
    pub(super) fn of(connected: &(impl Subscribe<bool> + Peek<bool>)) -> Connections {
        let count = Arc::new(Count::default());
        count.see(connected.peek());
        let _watch = connected.subscribe({
            let count = count.clone();
            move |up: bool| count.see(up)
        });
        Connections { count, _watch }
    }

    /// The number of the connection that is up, which no other of them has; none while none is up.
    pub(super) fn up(&self) -> Option<u64> {
        self.count.up.load(Ordering::Relaxed).then(|| self.count.made.load(Ordering::Relaxed))
    }
}

impl Count {
    fn see(&self, up: bool) {
        let was_up = self.up.swap(up, Ordering::Relaxed);
        if up && !was_up {
            self.made.fetch_add(1, Ordering::Relaxed);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Connections;
    use ankurah::signals::Mut;

    /// A page's connection comes up, is told of twice, drops, is tried for again in vain, and comes
    /// back: each connection has its own number, and none is up between them.
    #[test]
    fn each_connection_has_a_number_of_its_own_and_none_is_up_between_them() {
        let connected = Mut::new(false);
        let connections = Connections::of(&connected.read());
        assert_eq!(connections.up(), None);
        let seen = [true, true, false, false, true].map(|up| {
            connected.set(up);
            connections.up()
        });
        let (first, second) = (seen[0], seen[4]);
        assert!(first.is_some() && second.is_some() && first != second, "{seen:?}");
        assert_eq!(seen, [first, first, None, None, second]);
    }

    /// A connection that drops and is back before anyone asks is another one, and one that was up
    /// before the count began has a number too.
    #[test]
    fn a_drop_and_a_return_between_two_looks_are_not_missed() {
        let connected = Mut::new(true);
        let connections = Connections::of(&connected.read());
        let before = connections.up();
        assert!(before.is_some());
        connected.set(false);
        connected.set(true);
        assert_ne!(connections.up(), before);
        assert!(connections.up().is_some());
    }
}
