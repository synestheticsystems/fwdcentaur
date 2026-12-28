"""What every test of cutover.py begins with and holds a run to, on a scratch machine."""

import re
import sys
import unittest
from pathlib import Path

from cutover_run.hops import HOPS
from cutover_testing.machine import ScratchMachine
from cutover_testing.states import BEFORE_FORWARD, CONVERTED, DIRECTIONS, NEW_PAIR
from cutover_testing.steps_by_hand import BY_HAND, below, rows_of_the_runs_undone

IN_THE_UNDO = 2  # an undo comes a second time to each change that the run has made


def at(change, side, by, call=1):
    return {"change": change, "side": side, "call": call, "by": by}


def undone(direction, change="start", side="after"):
    """What the undo leaves of a run that was stopped there: all as it was, and the converted folder
    beside it where the conversion had ended."""
    if direction == "back":
        return NEW_PAIR
    unconverted = change == "backup" or (change, side) == ("conversion", "before")
    return BEFORE_FORWARD if unconverted else CONVERTED


@unittest.skipUnless(sys.platform == "darwin", "cutover.py exchanges two folders with renamex_np, which macOS alone has")
class CutoverTest(unittest.TestCase):
    def machine(self, hop, standing=BEFORE_FORWARD):
        """A scratch machine on which the folders and binaries stand as `standing` says. A test has one
        at a time: the one before goes with its daemon."""
        self.doCleanups()
        its = HOPS[hop]
        machine = ScratchMachine(self, hop, its.old, its.new, its.judged)
        if standing != BEFORE_FORWARD:
            machine.arrange(standing)
            machine.report = machine.report.with_name("next-report")
        self.assertEqual(machine.standing(), standing)
        return machine

    def switchable(self, hop, direction):
        machine = self.machine(hop, DIRECTIONS[direction][0])
        machine.start_daemon()
        return machine

    def assert_rests(self, machine, standing, serving=None):
        """Nothing of a run is at work any more: the folders and binaries stand as said, the daemon
        of the build `serving` answers, or none does, and no lock is held but that daemon's."""
        self.assertEqual(machine.standing(), standing)
        self.assertEqual(machine.serving_build(), serving)
        self.assertFalse(machine.lock_is_held("daemon.bootstrap.lock"))
        self.assertEqual(machine.lock_is_held("daemon.lock"), serving is not None)

    def assert_undone(self, machine, ended, standing):
        self.assertEqual(ended.status, 1, ended.said)
        self.assert_said_as_the_steps_by_hand_have_it("nothing is switched over", ended.said)
        self.assert_rests(machine, standing)

    def assert_names_the_log_of_the_daemon_that_failed(self, machine, said):
        """The one `daemon.log` that is named is the one that has the daemon's last words."""
        home = re.escape(str(machine.home))
        named = re.findall(rf"{home}(?:(?!{home}).)*?/daemon\.log", said)
        self.assertEqual(len(named), 1, said)
        self.assertIn("this daemon is made to refuse its folder", Path(named[0]).read_text())

    def assert_said_as_the_steps_by_hand_have_it(self, words, said, heading=None):
        """What a person looks up in the file, or below that heading of it, is what the run said."""
        self.assertIn(words, said)
        text = BY_HAND.read_text() if heading is None else below(heading)
        self.assertTrue(f"`{words}`" in text, f"the steps by hand do not quote {words!r}")

    def assert_has_a_row_by_hand(self, direction, words, said):
        """What a run in this direction said before it undid itself is what a person looks up in the table of
        such runs, in a row that is for that direction."""
        self.assertIn(words, said)
        runs = [run for says, run, _ in rows_of_the_runs_undone() if f"`{words}`" in says]
        self.assertEqual(len(runs), 1, f"{words!r} in the table of the runs that undid themselves")
        self.assertIn(runs[0], ("either", f"`{direction}`"), words)

    def assert_names_its_steps(self, machine, said):
        """What a run says sends a person to the steps of its own hop, by that hop's own names."""
        place = str(BY_HAND) if machine.hop == "ankurah-0.10" else "bf9443ec, crates/fwd-store-convert/README.md"
        self.assertIn(place, said)
        self.assertIn(f"rest under the name {machine.old}, the new ones under {machine.new}", said)
        for other in HOPS.values():
            if other.old != machine.old:
                self.assertNotIn(other.old, said)
