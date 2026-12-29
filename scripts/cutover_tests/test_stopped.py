"""What cutover.py leaves when a run fails, or is stopped by a signal or a kill, at each change of state,
for every hop, in both directions and in the undo; and that the steps by hand finish what a kill leaves."""

import signal

from cutover_run.hops import HOPS
from cutover_testing.by_hand_file import headings, places_linked, table
from cutover_testing.case import CutoverTest, IN_THE_UNDO, at, undone
from cutover_testing.machine import wait_until
from cutover_testing.states import BEFORE_FORWARD, CONVERTED, DIRECTIONS, NEW_PAIR, OLD_PAIR
from cutover_testing.steps_by_hand import StepsByHand

LAST_RELEASE = 2  # of the bootstrap lock, once all is checked; the lifetime lock's is before the new daemon starts


class RunsStopped(CutoverTest):
    """Each run is stopped at one change of state. A kill after a change leaves what a kill before
    the next one does, so the kills are before each change and after the last; a signal does not, since
    the script holds it back while it makes a change and notes it."""

    def test_a_kill_during_the_backup_leaves_a_partial_one_that_is_cleared_by_hand(self):
        machine = self.switchable("ankurah-0.10", "forward")
        machine.faults = [f"{machine.old}:backup-killed-with-its-caller"]
        ended = machine.cutover("forward")
        self.assertEqual(ended.status, -signal.SIGKILL, ended.said)
        self.assertEqual(len(list(machine.backups.glob("*.partial"))), 1)
        self.assert_rests(machine, BEFORE_FORWARD)
        StepsByHand(self, machine).finish("forward", "backup")

    def test_a_failure_before_any_change_is_undone(self):
        for hop, direction, change, _, _ in self.changes():
            with self.subTest(hop=hop, direction=direction, change=change):
                machine = self.switchable(hop, direction)
                ended = machine.cutover(direction, at(change, "before", "failure"))
                self.assertIn(f"FAILED: made to fail before the {change}", ended.said)
                self.assert_undone(machine, ended, undone(direction, change, "before"))

    def test_a_signal_on_either_side_of_any_change_is_undone_until_the_daemon_has_answered(self):
        for hop, direction, change, _, after in self.changes():
            for side in ("before", "after"):
                with self.subTest(hop=hop, direction=direction, change=change, side=side):
                    machine = self.switchable(hop, direction)
                    ended = machine.cutover(direction, at(change, side, "SIGTERM"))
                    if (change, side) == ("answer", "after"):
                        self.assertEqual(ended.status, 1, ended.said)
                        self.assertIn("FAILED AFTER THE SWITCH: received SIGTERM", ended.said)
                        self.assert_rests(machine, after, serving=DIRECTIONS[direction][3])
                    else:
                        self.assertIn("FAILED: received SIGTERM", ended.said)
                        self.assert_undone(machine, ended, undone(direction, change, side))

    def test_a_signal_that_comes_right_after_a_failure_does_not_keep_the_undo_from_running(self):
        for direction in DIRECTIONS:
            with self.subTest(direction=direction):
                machine = self.switchable("ankurah-0.10", direction)
                ended = machine.cutover(direction, at("start", "before", "failure"), at("holding back of signals", "before", "SIGTERM"))
                self.assertIn("FAILED: made to fail before the start", ended.said)
                self.assert_undone(machine, ended, undone(direction))

    def test_a_signal_after_the_last_check_leaves_a_run_that_ended_well(self):
        for direction, (_, changes, _, incoming) in DIRECTIONS.items():
            for side in ("before", "after"):
                with self.subTest(direction=direction, side=side):
                    machine = self.switchable("ankurah-0.10", direction)
                    ended = machine.cutover(direction, at("release", side, "SIGTERM", call=LAST_RELEASE))
                    self.assertEqual(ended.status, 0, ended.said)
                    self.assertNotIn("nothing was changed", ended.said)
                    self.assert_rests(machine, changes[-1][2], serving=incoming)

    def test_a_lock_whose_last_release_fails_leaves_a_run_that_ended_well(self):
        for direction, (_, changes, _, incoming) in DIRECTIONS.items():
            with self.subTest(direction=direction):
                machine = self.switchable("ankurah-0.10", direction)
                ended = machine.cutover(direction, at("letting go", "after", "failure", call=LAST_RELEASE))
                self.assertEqual(ended.status, 0, ended.said)
                self.assertNotIn("nothing was changed", ended.said)
                self.assertIn("the bootstrap lock was not released as it should be: made to fail after the letting go", ended.said)
                self.assert_rests(machine, changes[-1][2], serving=incoming)

    def test_a_signal_as_the_lifetime_lock_is_released_is_undone(self):
        for direction in DIRECTIONS:
            for side in ("before", "after"):
                with self.subTest(direction=direction, side=side):
                    machine = self.switchable("ankurah-0.10", direction)
                    ended = machine.cutover(direction, at("letting go", side, "SIGTERM"))
                    self.assertIn("FAILED: received SIGTERM", ended.said)
                    self.assertEqual(ended.said.count("holding the lifetime lock"), 2, "by the switch and by its undo")
                    self.assert_undone(machine, ended, undone(direction))

    def test_a_kill_between_any_two_changes_leaves_what_the_steps_by_hand_finish(self):
        for hop, direction, change, before, after in self.changes():
            for side, standing in self.kills(change, before, after, last="answer"):
                with self.subTest(hop=hop, direction=direction, change=change, side=side):
                    machine = self.switchable(hop, direction)
                    ended = machine.cutover(direction, at(change, side, "SIGKILL"))
                    self.assertEqual(ended.status, -signal.SIGKILL, ended.said)
                    started = change == "answer"
                    if started:
                        wait_until(machine.daemon, "the daemon that the killed run started")
                    self.assert_rests(machine, standing, serving=DIRECTIONS[direction][3] if started else None)
                    if hop == "ankurah-0.10":
                        StepsByHand(self, machine).finish(direction, change)

    def test_two_signals_that_come_together_are_undone_as_one(self):
        machine = self.switchable("ankurah-0.10", "forward")
        ended = machine.cutover("forward", at("exchange", "before", "SIGTERM"), at("exchange", "before", "SIGHUP"))
        self.assert_undone(machine, ended, CONVERTED)

    def test_an_undo_that_fails_leaves_what_the_steps_by_hand_finish_and_says_where_they_are(self):
        for hop, direction, change, before, _ in self.changes_of_the_undo():
            with self.subTest(hop=hop, direction=direction, change=change):
                machine = self.switchable(hop, direction)
                self.make_the_next_daemon_refuse(machine, direction)
                ended = machine.cutover(direction, at(change, "before", "failure", call=IN_THE_UNDO))
                self.assertEqual(ended.status, 2, ended.said)
                self.assertIn(f"THE UNDO FAILED: made to fail before the {change}", ended.said)
                self.assert_names_its_steps(machine, ended.said)
                self.assert_names_the_log_of_the_daemon_that_failed(machine, ended.said)
                self.assert_rests(machine, before)
                if hop == "ankurah-0.10":
                    StepsByHand(self, machine).finish(direction, change, in_the_undo=True)

    def test_an_undo_that_fails_by_an_error_of_another_sort_says_what_stands_too(self):
        for direction, (_, _, changes, _) in DIRECTIONS.items():
            change, before, _ = changes[0]
            with self.subTest(direction=direction):
                machine = self.switchable("ankurah-0.10", direction)
                self.make_the_next_daemon_refuse(machine, direction)
                ended = machine.cutover(direction, at(change, "before", "surprise", call=IN_THE_UNDO))
                self.assertEqual(ended.status, 2, ended.said)
                self.assertIn(f"THE UNDO FAILED: LookupError: made to fail before the {change}", ended.said)
                self.assert_said_as_the_steps_by_hand_have_it("THE UNDO FAILED", ended.said)
                self.assert_names_its_steps(machine, ended.said)
                self.assert_rests(machine, before)

    def test_a_kill_between_any_two_changes_of_the_undo_leaves_what_the_steps_by_hand_finish(self):
        for hop, direction, change, before, after in self.changes_of_the_undo():
            for side, standing in self.kills(change, before, after, last="exchange"):
                with self.subTest(hop=hop, direction=direction, change=change, side=side):
                    machine = self.switchable(hop, direction)
                    self.make_the_next_daemon_refuse(machine, direction)
                    ended = machine.cutover(direction, at(change, side, "SIGKILL", call=IN_THE_UNDO))
                    self.assertEqual(ended.status, -signal.SIGKILL, ended.said)
                    self.assert_rests(machine, standing)
                    if hop == "ankurah-0.10":
                        StepsByHand(self, machine).finish(direction, "end" if side == "after" else change, in_the_undo=True)

    def test_forward_runs_again_after_a_back_whose_undo_was_killed_with_two_names_on_the_old_binary(self):
        machine = self.switchable("ankurah-0.10", "back")
        self.make_the_next_daemon_refuse(machine, "back")
        ended = machine.cutover("back", at("install", "before", "SIGKILL", call=IN_THE_UNDO))
        self.assertEqual(ended.status, -signal.SIGKILL, ended.said)
        self.assert_rests(machine, {**OLD_PAIR, "fwd.old": "old"})
        machine.faults = []
        steps = StepsByHand(self, machine)
        _, what_that_is, done = table("When a run refuses to begin")[0]
        self.assertIn("a link to the old `$fwd` is at `$fwd.c8df01cc` too", what_that_is)
        self.assertEqual([headings()[place] for place in places_linked(done)], ["Going forward again after `back`"])
        steps.run("Move a converted folder aside")
        steps.run("Going forward again after `back`")
        machine.start_daemon()
        ended = machine.cutover("forward", report=machine.home / "another-report")
        self.assertEqual(ended.status, 0, ended.said)
        self.assert_rests(machine, NEW_PAIR | {"data.aside": "converted"}, serving="new")

    def test_a_signal_during_the_undo_does_not_cut_it_short(self):
        for hop, direction, change, _, _ in self.changes_of_the_undo():
            with self.subTest(hop=hop, direction=direction, change=change):
                machine = self.switchable(hop, direction)
                self.make_the_next_daemon_refuse(machine, direction)
                ended = machine.cutover(direction, at(change, "before", "SIGTERM", call=IN_THE_UNDO))
                self.assert_undone(machine, ended, undone(direction))

    def kills(self, change, before, after, last):
        return [("before", before), ("after", after)] if change == last else [("before", before)]

    def changes(self):
        for hop in HOPS:
            for direction, (_, changes, _, _) in DIRECTIONS.items():
                for change, before, after in changes:
                    yield hop, direction, change, before, after

    def changes_of_the_undo(self):
        for hop in HOPS:
            for direction, (_, _, changes, _) in DIRECTIONS.items():
                for change, before, after in changes:
                    yield hop, direction, change, before, after

    def make_the_next_daemon_refuse(self, machine, direction):
        machine.faults = [f"{machine.new if direction == 'forward' else machine.old}:refuses"]
