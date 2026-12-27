"""What cutover.py says where the daemon it started hosts other projects, or reads fewer records, than the one
it stopped did, and no fault of the switch is the reason."""

import re

from cutover_testing.case import CutoverTest
from cutover_testing.machine import PROJECT
from cutover_testing.states import NEW_PAIR, OLD_PAIR

ANOTHER_PROJECT = "6fa459ea-ee8a-4ca4-894e-db77e160355e"


class CountsThatDiffer(CutoverTest):
    def assert_ended_well_with_a_line_to_read(self, machine, ended, standing, serving, line):
        self.assertEqual(ended.status, 0, ended.said)
        self.assertNotIn("FAILED", ended.said)
        self.assertRegex(ended.said, rf"\] to read, and no fault by itself: {line}(.|\n)*\] done\n$")
        self.assert_said_as_the_steps_by_hand_have_it("to read, and no fault by itself", ended.said)
        self.assert_rests(machine, standing, serving)

    def test_a_back_after_use_says_where_what_was_written_since_the_cutover_is(self):
        for write, line in (
            (("task", "create", "written after the cutover"), f"fewer records than the daemon before it read, in {PROJECT}"),
            (("init", ANOTHER_PROJECT), f"it does not host {ANOTHER_PROJECT}"),
        ):
            with self.subTest(write=write[0]):
                machine = self.switchable("ankurah-0.10", "forward")
                self.assertEqual(machine.cutover("forward").status, 0)
                machine.run_fwd(*write)
                ended = machine.cutover("back")
                self.assertIn(f"what was written since the cutover is only in {machine.path('data.new')}", ended.said)
                self.assert_said_as_the_steps_by_hand_have_it("what was written since the cutover is only in", ended.said)
                self.assert_ended_well_with_a_line_to_read(machine, ended, OLD_PAIR, "old", line)

    def test_a_relation_that_a_session_ends_after_the_first_count_fails_no_forward(self):
        machine = self.machine("ankurah-0.10")
        machine.faults = [f"{machine.old}:drops-a-relation-as-it-ends"]
        machine.start_daemon()
        ended = machine.cutover("forward")
        judged = "the judge passed every relation before the folders were exchanged"
        line = rf"fewer relations than before the stop in {re.escape(PROJECT)}, 1 against 2\. .*; {judged}\n"
        self.assert_ended_well_with_a_line_to_read(machine, ended, NEW_PAIR, "new", line)

    def test_a_project_that_is_registered_after_the_first_count_fails_no_forward(self):
        machine = self.switchable("ankurah-0.10", "forward")
        machine.faults = [f"{machine.old}:a-project-is-registered-at-backup"]
        ended = machine.cutover("forward")
        line = r"it hosts one project more, [0-9a-f-]{36}, which entered projects\.toml meanwhile"
        self.assert_ended_well_with_a_line_to_read(machine, ended, NEW_PAIR, "new", line)
