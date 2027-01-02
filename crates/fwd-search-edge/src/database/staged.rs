//! Places at which a test acts: it says, for one folder, what is to happen the next time this module comes by.
//!
//! What a fault of the database does can be told only if one can be had, at a known place and without harm to a
//! disk. A place is named for one folder, as the index in it was opened, so that tests run beside each other.
//! What is staged happens once. All of this stands only in a build with `debug_assertions`, as a test's is, and
//! a build without them has nothing of it.

pub use crate::database::store::Call;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

/// Where the module comes by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// Before it calls the database for this.
    Before(Call),
    /// After what waited was built into the graph, and before that is written to the disk.
    Built,
    /// After a fault of an ask or of a building ended the store, and before the index is closed. No call to the
    /// database stands there, so an error has no effect. A thread that waits, a panic and an end of the process do.
    Closing,
}

/// What happens there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Happens {
    /// The call gives an error. Before a call, the database is then not called.
    Fails,
    /// The call gives the system's error for a disk that is full, in the words in which the database passes it on.
    FindsNoRoom,
    /// The call gives the system's error for a file that this process has no right to, in the same words.
    HasNoRight,
    /// The call panics, as the database might.
    Panics,
    /// The process ends on the spot, and nothing is written or closed any more.
    EndsTheProcess,
}

/// What a staged error and a staged panic say.
pub const SAID: &str = "a fault that a test staged";

/// The system's numbers for a disk that is full, and for a right that is not given, on Linux and on macOS alike.
const NO_SPACE_LEFT: i32 = 28;
const NO_RIGHT: i32 = 13;

fn of_the_system(number: i32) -> String {
    format!("{SAID}: {}", io::Error::from_raw_os_error(number))
}

/// Has this happen the next time the index in `folder` comes to `place`. What is staged there twice happens at the
/// next time and at the one after it.
pub fn at_next(folder: &Path, place: Place, happens: Happens) {
    stage(folder, place, Act::Happens(happens));
}

/// Has the thread that next comes to `place` wait there for as long as the [`Hold`] lives.
pub fn hold_at_next(folder: &Path, place: Place) -> Hold {
    let gate = Arc::new(Gate::default());
    stage(folder, place, Act::Waits(Arc::clone(&gate)));
    Hold(gate)
}

/// Keeps a thread of the module waiting at a place. Dropping it lets the thread go on.
#[derive(Debug)]
pub struct Hold(Arc<Gate>);

impl Hold {
    /// Waits until the thread stands at the place, for no longer than `at_most`, and says whether it does.
    #[must_use]
    pub fn is_reached_within(&self, at_most: Duration) -> bool {
        let waiting = in_spite_of_a_panic(self.0.state.lock());
        let still_away = |state: &mut GateState| !state.reached;
        let (state, _) = in_spite_of_a_panic(self.0.changed.wait_timeout_while(waiting, at_most, still_away));
        state.reached
    }
}

impl Drop for Hold {
    fn drop(&mut self) {
        self.0.change(|state| state.open = true);
    }
}

#[derive(Debug, Default)]
struct Gate {
    state: Mutex<GateState>,
    changed: Condvar,
}

#[derive(Debug, Default)]
struct GateState {
    reached: bool,
    open: bool,
}

impl Gate {
    fn change(&self, change: impl FnOnce(&mut GateState)) {
        let mut state = in_spite_of_a_panic(self.state.lock());
        change(&mut state);
        drop(state);
        self.changed.notify_all();
    }

    fn wait(&self) {
        self.change(|state| state.reached = true);
        let state = in_spite_of_a_panic(self.state.lock());
        drop(in_spite_of_a_panic(self.changed.wait_while(state, |state| !state.open)));
    }
}

#[derive(Debug)]
enum Act {
    Happens(Happens),
    Waits(Arc<Gate>),
}

#[derive(Debug)]
struct Staged {
    folder: PathBuf,
    place: Place,
    act: Act,
}

static STAGED: Mutex<Vec<Staged>> = Mutex::new(Vec::new());

fn staged() -> MutexGuard<'static, Vec<Staged>> {
    in_spite_of_a_panic(STAGED.lock())
}

/// A test that fails panics, and none of these locks guards anything that a panic leaves half done.
fn in_spite_of_a_panic<T>(taken: Result<T, PoisonError<T>>) -> T {
    taken.unwrap_or_else(PoisonError::into_inner)
}

fn stage(folder: &Path, place: Place, act: Act) {
    staged().push(Staged { folder: folder.to_owned(), place, act });
}

/// Does what a test staged for this place, and nothing where none did.
pub(crate) fn come_by(folder: &Path, place: Place) -> Result<(), String> {
    let next = {
        let mut staged = staged();
        let at = staged.iter().position(|staged| staged.place == place && staged.folder == folder);
        at.map(|at| staged.remove(at).act)
    };
    match next {
        None => Ok(()),
        Some(Act::Waits(gate)) => {
            gate.wait();
            Ok(())
        }
        Some(Act::Happens(Happens::Fails)) => Err(SAID.to_owned()),
        Some(Act::Happens(Happens::FindsNoRoom)) => Err(of_the_system(NO_SPACE_LEFT)),
        Some(Act::Happens(Happens::HasNoRight)) => Err(of_the_system(NO_RIGHT)),
        #[allow(clippy::panic, reason = "a test asked for it, and a build without debug_assertions has none of this")]
        Some(Act::Happens(Happens::Panics)) => panic!("{SAID}"),
        Some(Act::Happens(Happens::EndsTheProcess)) => std::process::abort(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HERE: Place = Place::Before(Call::Put);

    #[test]
    fn what_is_staged_happens_once_for_its_folder_and_its_place_alone() {
        let (folder, other) = (Path::new("made-up/one"), Path::new("made-up/other"));
        at_next(folder, HERE, Happens::Fails);
        assert_eq!(come_by(other, HERE), Ok(()));
        assert_eq!(come_by(folder, Place::Before(Call::Flush)), Ok(()));
        assert_eq!(come_by(folder, HERE), Err(SAID.to_owned()));
        assert_eq!(come_by(folder, HERE), Ok(()));
    }

    #[test]
    fn a_thread_that_is_held_goes_on_when_the_hold_is_dropped_and_not_before() {
        let folder = Path::new("made-up/held");
        let hold = hold_at_next(folder, HERE);
        assert!(!hold.is_reached_within(Duration::ZERO));
        std::thread::scope(|threads| {
            let held = threads.spawn(|| come_by(folder, HERE));
            assert!(hold.is_reached_within(Duration::from_secs(60)));
            assert!(!held.is_finished());
            drop(hold);
            assert_eq!(held.join().ok(), Some(Ok(())));
        });
    }
}
