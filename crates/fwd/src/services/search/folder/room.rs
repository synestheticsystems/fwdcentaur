//! Whether the disk that search's folder stands on has room for what search would write.
//!
//! The store stands on that disk too, and a write of a task must not fail because search filled it. So below a floor
//! search writes nothing that grows with the store.

use crate::services::search::failures::cut_short::CutShort;
use std::cell::Cell;
use std::io;
use std::path::{Path, PathBuf};
use tracing::warn;

/// Gives how many bytes are free on the disk that a folder stands on.
pub(in crate::services::search) type FreeSpace = Box<dyn Fn(&Path) -> io::Result<u64> + Send>;

/// The disk of one folder, and how much of it is to stay free.
pub(in crate::services::search) struct Room {
    folder: PathBuf,
    floor: u64,
    free: FreeSpace,
    /// The free space is being asked for. This stays so where the asking panics.
    asks: Cell<bool>,
    /// The log has it that the free space cannot be asked for.
    is_said: Cell<bool>,
}

impl Room {
    /// The disk on which `folder` stands, of which `floor` bytes are to stay free, as `free` tells them.
    pub(in crate::services::search) fn beside(folder: PathBuf, floor: u64, free: FreeSpace) -> Room {
        Room { folder, floor, free, asks: Cell::new(false), is_said: Cell::new(false) }
    }

    /// Looks at the disk, before something is written. Where nobody can say how much is free the work goes on: a write
    /// that has no room fails soon enough, and search would otherwise never run on such a disk.
    pub(in crate::services::search) fn is_left(&self) -> Result<(), CutShort> {
        self.asks.set(true);
        let free = (self.free)(&self.folder);
        self.asks.set(false);
        match free {
            Ok(free) if free < self.floor => Err(CutShort::NoRoom { folder: self.folder.clone(), floor: self.floor }),
            Ok(_) => Ok(()),
            Err(why) => {
                if !self.is_said.replace(true) {
                    let folder = self.folder.display();
                    warn!("search does not know how much room is left on the disk of {folder}, and goes on: {why}");
                }
                Ok(())
            }
        }
    }

    /// Whether the work ended in a panic as the free space was asked for.
    pub(in crate::services::search) fn has_panicked(&self) -> bool {
        self.asks.take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn room(free: impl Fn(&Path) -> io::Result<u64> + Send + 'static) -> Room {
        Room::beside(PathBuf::from("/a/search"), 100, Box::new(free))
    }

    #[test]
    fn there_is_room_from_the_floor_on_and_where_nobody_can_say() {
        assert!(matches!(room(|_| Ok(99)).is_left(), Err(CutShort::NoRoom { floor: 100, .. })));
        assert!(room(|_| Ok(100)).is_left().is_ok());
        assert!(room(|_| Err(io::ErrorKind::Unsupported.into())).is_left().is_ok());
    }

    #[test]
    fn a_look_that_panicked_is_known_once() {
        let room = room(|_| panic!("a test has the asking panic"));
        assert!(!room.has_panicked());
        assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| room.is_left())).is_err());
        assert!(room.has_panicked());
        assert!(!room.has_panicked());
    }
}
