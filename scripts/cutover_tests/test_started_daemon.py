"""What cutover.py says and leaves where the daemon that it starts ends, or a command reaches it before the script does."""

import signal

from cutover_run.hops import HOPS
from cutover_testing.case import CutoverTest, undone
from cutover_testing.machine import GIVES_UP_AFTER, Ended, wait_until
from cutover_testing.states import DIRECTIONS
from cutover_testing.steps_by_hand import StepsByHand


class RunsWhoseDaemonEnds(CutoverTest):
    def test_the_log_of_a_daemon_that_does_not_start_is_named_where_the_undo_leaves_it(self):
        for direction, (_, _, _, incoming) in DIRECTIONS.items():
            with self.subTest(direction=direction):
                machine = self.switchable("ankurah-0.10", direction)
                machine.faults = [f"{getattr(machine, incoming)}:refuses"]
                ended = machine.cutover(direction)
                self.assert_undone(machine, ended, undone(direction))
                self.assert_has_a_row_by_hand(direction, "the daemon it started exited with status", ended.said)
                self.assert_names_the_log_of_the_daemon_that_failed(machine, ended.said)

    def test_a_daemon_that_a_signal_ends_as_it_opens_is_told_from_one_that_refuses_its_folder(self):
        for direction, (_, _, _, incoming) in DIRECTIONS.items():
            with self.subTest(direction=direction):
                machine = self.switchable("ankurah-0.10", direction)
                machine.faults = [f"{getattr(machine, incoming)}:is-killed-as-it-opens"]
                ended = machine.cutover(direction)
                self.assert_undone(machine, ended, undone(direction))
                self.assert_has_a_row_by_hand(direction, f"exited with status {-signal.SIGKILL}", ended.said)

    def test_a_daemon_that_is_asked_to_stop_before_the_script_sees_it_answer_is_no_fault_of_its_folder(self):
        for direction, (_, _, _, incoming) in DIRECTIONS.items():
            with self.subTest(direction=direction):
                machine = self.switchable("ankurah-0.10", direction)
                machine.faults = [f"{getattr(machine, incoming)}:{fault}" for fault in ("unseen", "stops-once-it-listens")]
                ended = machine.cutover(direction)
                self.assert_undone(machine, ended, undone(direction))
                self.assert_has_a_row_by_hand(direction, "exited with status 0", ended.said)

    def test_the_log_that_a_daemon_leaves_which_ends_before_it_listens_is_told_to_belong_with_its_database(self):
        for direction, resting, name in (("forward", "data.new", "store-0.10.sqlite-wal"), ("back", "data.old", "store.sqlite-wal")):
            with self.subTest(direction=direction):
                machine = self.switchable("ankurah-0.10", direction)
                machine.faults = [f"{machine.new if direction == 'forward' else machine.old}:silent"]
                script = machine.start_cutover(direction)
                wait_until((machine.data / name).exists, "the daemon to open its store")
                script.send_signal(signal.SIGTERM)
                said, _ = script.communicate(timeout=GIVES_UP_AFTER)
                self.assert_undone(machine, Ended(script.returncode, said), undone(direction))
                log = machine.path(resting) / name
                self.assertTrue(log.exists(), said)
                self.assertIn(f"{log} belongs with its database", said)
                self.assert_has_a_row_by_hand(direction, "belongs with its database", said)

    def test_a_daemon_that_ended_after_it_had_answered_is_not_said_to_serve(self):
        for direction, (_, changes, _, incoming) in DIRECTIONS.items():
            with self.subTest(direction=direction):
                machine = self.switchable("ankurah-0.10", direction)
                machine.faults = [f"{getattr(machine, incoming)}:ends-the-daemon-at-graph"]
                ended = machine.cutover(direction)
                self.assertEqual(ended.status, 1, ended.said)
                self.assertNotIn("and serving", ended.said)
                for words in ("FAILED AFTER THE SWITCH", "is in place, but its daemon has ended"):
                    self.assert_said_as_the_steps_by_hand_have_it(words, ended.said)
                self.assert_said_as_the_steps_by_hand_have_it("after it had answered", ended.said, "When it failed after the switch")
                self.assertIn("the daemon it started exited with status 0 after it had answered", ended.said)
                self.assertIn(f"is at the end of {machine.data / 'daemon.log'}", ended.said)
                self.assert_rests(machine, changes[-1][2])
                StepsByHand(self, machine).check(incoming)

    def test_a_write_made_before_the_script_saw_the_daemon_answer_is_kept_by_the_undo(self):
        for hop in HOPS:
            for direction, incoming, written in (("forward", "data.new", "new"), ("back", "data.old", "old")):
                with self.subTest(hop=hop, direction=direction):
                    machine = self.switchable(hop, direction)
                    machine.faults = [f"{machine.new if written == 'new' else machine.old}:unseen"]
                    script = machine.start_cutover(direction)
                    wait_until(lambda: machine.serving_build() == written, "the daemon to answer")
                    machine.run_fwd("note", "written by a client")
                    script.send_signal(signal.SIGTERM)
                    said, _ = script.communicate(timeout=GIVES_UP_AFTER)
                    self.assert_undone(machine, Ended(script.returncode, said), undone(direction))
                    layout = machine.new if direction == "forward" else machine.old
                    self.assertEqual(machine.store_in(machine.path(incoming), layout)["notes"], ["written by a client"])
                    self.assertIn(f"{machine.path(incoming)} was in place for a time", said)
                    self.assertIn("never remove it", said)
                    self.assert_said_as_the_steps_by_hand_have_it("was in place for a time, so a command can have written to it", said, "Look for what a command wrote")
