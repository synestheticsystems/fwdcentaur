"""The locks by which fwd's daemon and launchers know of each other."""

import fcntl
import os
import time

from cutover_run.words import Failure, say

LOCK_WAIT = 60  # seconds to wait for a launcher to let go of the bootstrap lock


def let_go(fd):
    """Frees the lock that this descriptor has. To close it does that too, where the unlocking fails."""
    try:
        fcntl.flock(fd, fcntl.LOCK_UN)
    finally:
        os.close(fd)


class Lock:
    """An flock lock on one of the files fwd's daemon and launchers lock (crates/fwd-core,
    `Paths::bootstrap_lock` and `Paths::lifetime_lock`). The descriptor is not inherited, so no
    process this script starts holds it. Taking a lock this object holds already does nothing: a
    second descriptor's flock would conflict with the first, even in this process."""

    def __init__(self, path, name):
        self.path, self.name = path, name
        self.fd = None

    def take(self, wait):
        if self.fd is not None:
            return
        fd = os.open(self.path, os.O_RDWR | os.O_CREAT, 0o644)
        deadline = time.monotonic() + wait
        while True:
            try:
                fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
                self.fd = fd
                say(f"holding the {self.name} lock")
                return
            except BlockingIOError:
                if time.monotonic() >= deadline:
                    os.close(fd)
                    raise Failure(f"the {self.name} lock at {self.path} is held by another process")
                time.sleep(0.1)

    def release(self):
        """Where this fails it is said and not raised: no step of a run fails by it, and one that is done or
        undone is not to end as another. A closed descriptor that stayed noted would pass for a lock that is held."""
        if self.fd is None:
            return
        fd, self.fd = self.fd, None
        try:
            let_go(fd)
            say(f"released the {self.name} lock")
        except OSError as error:
            say(f"the {self.name} lock was not released as it should be: {error}; it is free once this script has ended, if not before")
