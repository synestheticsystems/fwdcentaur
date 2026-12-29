"""What cutover.py asks of the disk before it gives a folder or a binary the name that is in use."""

import fcntl
import os
import tempfile
import unittest
from pathlib import Path
from unittest import mock

from cutover_run.system import folders


@unittest.skipUnless(hasattr(fcntl, "F_FULLFSYNC"), "macOS alone has a drive write what it holds by this call")
class Syncing(unittest.TestCase):
    def test_every_file_and_folder_is_synced_and_the_drive_writes_what_it_holds_after_the_last(self):
        with tempfile.TemporaryDirectory() as scratch:
            folder = Path(scratch).resolve() / "folder"
            (folder / "projects" / "empty").mkdir(parents=True)
            for name in ("store.sqlite", "projects/anchors"):
                (folder / name).write_text("made up")
            for synced in (folder, folder / "store.sqlite"):
                with self.subTest(synced=synced.name):
                    asked = self.asked_of_the_disk(synced)
                    self.assertEqual(sorted(asked[:-1]), sorted([synced, *synced.rglob("*")]))
                    self.assertEqual(asked[-1], "the drive")

    def asked_of_the_disk(self, path):
        """The paths that are synced, in their order, and `the drive` where that is told to write."""
        asked, fsync, control = [], os.fsync, fcntl.fcntl

        def sync(fd):
            asked.append(Path(os.fsdecode(control(fd, fcntl.F_GETPATH, bytes(1024)).rstrip(b"\0"))))
            fsync(fd)

        def tell(fd, command, *more):
            if command == fcntl.F_FULLFSYNC:
                asked.append("the drive")
            return control(fd, command, *more)

        with mock.patch("os.fsync", sync), mock.patch("fcntl.fcntl", tell):
            folders.sync(path)
        return asked
