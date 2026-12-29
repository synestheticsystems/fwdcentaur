"""What a lock of cutover.py leaves where the system fails its release."""

import fcntl
import os
import tempfile
import unittest
from pathlib import Path
from unittest import mock

from cutover_run.system.locks import Lock
from cutover_run.words import Failure


class Releases(unittest.TestCase):
    def test_a_release_that_fails_raises_nothing_and_leaves_the_lock_free_to_be_taken_again(self):
        for failing, fail in (("the unlocking", self.fail_to_unlock), ("both, on a closed descriptor", self.close_from_outside)):
            with self.subTest(failing=failing), tempfile.TemporaryDirectory() as scratch:
                lock, another = (Lock(Path(scratch) / "lock", name) for name in ("first", "second"))
                lock.take(0)
                with fail(lock):
                    lock.release()
                another.take(0)
                another.release()
                lock.take(0)
                with self.assertRaises(Failure):
                    another.take(0)
                lock.release()

    def fail_to_unlock(self, _lock):
        return mock.patch("fcntl.flock", side_effect=OSError("this unlocking is made to fail"))

    def close_from_outside(self, lock):
        os.close(lock.fd)
        return mock.MagicMock()
