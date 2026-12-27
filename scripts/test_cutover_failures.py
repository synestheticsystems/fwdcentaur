"""What cutover.py leaves when a program that it calls fails, or the new daemon is not as the old one was."""

import signal

import cutover
from cutover_testing.case import CutoverTest, undone
from cutover_testing.machine import Ended, PROJECT, SCRIPT, wait_until
from cutover_testing.states import BEFORE_FORWARD, CONVERTED, DIRECTIONS


def the_way_back(machine):
    """The whole command, as a person can paste it."""
    folders = f"--data-dir '{machine.data}' --runtime-dir {machine.runtime} --installed {machine.fwd}"
    return f"python3 {SCRIPT} back --hop ankurah-0.10 {folders}"


class RunsThatFail(CutoverTest):
    def test_a_program_that_fails_leaves_nothing_switched(self):
        for hop in cutover.HOPS:
            for faults, converter_does, reason, standing in (
                ([("old", "backup-fails")], "", "this backup is made to fail", BEFORE_FORWARD),
                ([], "fails", "the conversion failed: this conversion is made to fail,\nfor a reason that has a line of its own", BEFORE_FORWARD),
                ([], "edits-the-index", "these files changed during the conversion, so nothing is switched; run it again: projects.toml", CONVERTED),
                ([("new", "refuses")], "", "the daemon it started exited with status 1", CONVERTED),
                ([("new", "silent")], "", "the daemon it started did not answer within 1 s", CONVERTED),
            ):
                with self.subTest(hop=hop, reason=reason):
                    machine = self.switchable(hop, "forward")
                    machine.faults, machine.converter_does = [f"{getattr(machine, build)}:{fault}" for build, fault in faults], converter_does
                    machine.limits = {"START_WAIT": 1} if ("new", "silent") in faults else {}
                    ended = machine.cutover("forward")
                    self.assertIn(reason, ended.said)
                    if converter_does == "edits-the-index":
                        self.assert_said_as_the_steps_by_hand_have_it("these files changed during the conversion", ended.said)
                    self.assert_undone(machine, ended, standing)

    def test_the_log_of_a_daemon_that_does_not_start_is_named_where_the_undo_leaves_it(self):
        for direction, (_, _, _, incoming) in DIRECTIONS.items():
            with self.subTest(direction=direction):
                machine = self.switchable("ankurah-0.10", direction)
                machine.faults = [f"{getattr(machine, incoming)}:refuses"]
                ended = machine.cutover(direction)
                self.assert_undone(machine, ended, undone(direction))
                self.assert_names_the_log_of_the_daemon_that_failed(machine, ended.said)

    def test_a_new_daemon_that_does_not_host_what_the_old_one_did_is_reported_and_stays(self):
        for direction, (_, changes, _, build) in DIRECTIONS.items():
            # What `back` finds missing was written after the cutover, as far as the script can tell.
            of_a_forward = (("hosts-none", f"missing ['{PROJECT}']"), ("shrunk", f"counts shrank in {PROJECT}"))
            for fault, reason in (
                ("project-error", "could not open 1 project(s): this project is made not to open"),
                ("unreadable", "KeyError: 'tasks'"),
                *(of_a_forward if direction == "forward" else ()),
            ):
                with self.subTest(direction=direction, fault=fault):
                    machine = self.switchable("ankurah-0.10", direction)
                    machine.faults = [f"{machine.new if build == 'new' else machine.old}:{fault}"]
                    ended = machine.cutover(direction)
                    self.assertEqual(ended.status, 1, ended.said)
                    self.assertIn("FAILED AFTER THE SWITCH", ended.said)
                    self.assertIn(reason, ended.said)
                    if fault == "shrunk":
                        self.assertIn(f"{machine.report / 'counts.tsv'} has both numbers", ended.said)
                    in_place, what_next = {
                        "forward": ("the new pair", f"going back is your decision: {the_way_back(machine)}"),
                        "back": ("the previous pair", f"to go forward again, {cutover.HOPS['ankurah-0.10'].by_hand}"),
                    }[direction]
                    self.assertIn(f"{in_place} is in place and serving", ended.said)
                    self.assertIn(what_next, ended.said)
                    self.assert_rests(machine, changes[-1][2], serving=build)

    def test_a_write_made_before_the_script_saw_the_daemon_answer_is_kept_by_the_undo(self):
        for hop in cutover.HOPS:
            for direction, incoming, written in (("forward", "data.new", "new"), ("back", "data.old", "old")):
                with self.subTest(hop=hop, direction=direction):
                    machine = self.switchable(hop, direction)
                    machine.faults = [f"{machine.new if written == 'new' else machine.old}:unseen"]
                    script = machine.start_cutover(direction)
                    wait_until(lambda: machine.serving_build() == written, "the daemon to answer")
                    machine.run_fwd("note", "written by a client")
                    script.send_signal(signal.SIGTERM)
                    said, _ = script.communicate(timeout=60)
                    self.assert_undone(machine, Ended(script.returncode, said), undone(direction))
                    layout = machine.new if direction == "forward" else machine.old
                    self.assertEqual(machine.store_in(machine.path(incoming), layout)["notes"], ["written by a client"])
                    self.assertIn(f"a daemon was started on {machine.path(incoming)}", said)
                    self.assertIn("never remove it", said)
