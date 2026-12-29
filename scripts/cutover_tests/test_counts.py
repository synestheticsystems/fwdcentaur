"""What cutover.py says where the daemon it started hosts other projects, or reads fewer records, than the one
it stopped did, and no fault of the switch is the reason; and where the one to be stopped does not open a project."""

import re

from cutover_testing.case import CutoverTest
from cutover_testing.machine import ANOTHER_PROJECT, PROJECT
from cutover_testing.states import BEFORE_FORWARD, DIRECTIONS, NEW_PAIR, OLD_PAIR

COUNTS = r"tasks, relations, decisions \(4, 2, 1\)"  # of each project on a scratch machine, which all read its one store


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


class ProjectsThatTheDaemonToBeStoppedDoesNotOpen(CutoverTest):
    def with_a_project_that_does_not_open(self, direction):
        """A machine whose daemon hosts two projects and opens the second alone."""
        standing, _, _, incoming = DIRECTIONS[direction]
        machine = self.machine("ankurah-0.10", standing)
        for index in machine.data.parent.glob("*/projects.toml"):  # of the folder that rests too
            with open(index, "a") as file:
                file.write(f'\n[[project]]\nid = "{ANOTHER_PROJECT}"\nname = "made up too"\n')
        machine.faults = [f"{machine.new if incoming == 'old' else machine.old}:project-error"]
        machine.start_daemon()
        return machine

    def test_a_back_goes_past_it_to_the_build_that_reads_it(self):
        machine = self.with_a_project_that_does_not_open("back")
        ended = machine.cutover("back")
        self.assertEqual(ended.status, 0, ended.said)
        self.assertRegex(ended.said, rf"\] to read: {PROJECT} is not counted, .* this project is made not to open\n")
        for words in ("is not counted", "could not open"):
            self.assert_said_as_the_steps_by_hand_have_it(words, ended.said, "Check what the daemon hosts")
        before_the_stop, _, after = ended.said.partition("stopping the daemon")
        self.assertEqual(re.findall(rf"\]   (.*): {COUNTS}\n", before_the_stop), [ANOTHER_PROJECT])
        self.assertEqual(re.findall(rf"\]   (.*): {COUNTS}\n", after), [PROJECT, ANOTHER_PROJECT])
        self.assert_rests(machine, OLD_PAIR, serving="old")

    def test_a_forward_is_refused_with_the_daemon_at_work(self):
        machine = self.with_a_project_that_does_not_open("forward")
        daemon = machine.daemon()
        ended = machine.cutover("forward")
        self.assertEqual(ended.status, 1, ended.said)
        self.assertIn("this project is made not to open; nothing was changed, and the daemon was not stopped", ended.said)
        self.assert_rests(machine, BEFORE_FORWARD, serving="old")
        self.assertEqual(machine.daemon(), daemon)
