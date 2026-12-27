"""What cutover.py does where a second daemon serves the data folder, or a folder of a like name, through
another runtime folder than the one it was given, whose locks do not hold that daemon off."""

import shutil

from cutover_testing.case import CutoverTest, undone
from cutover_testing.states import CONVERTED, DIRECTIONS, NEW_PAIR

CHECK = "Check what the daemon hosts"  # where the steps by hand say what a person does after a run that ended well


class DaemonsThroughAnotherRuntimeFolder(CutoverTest):
    def assert_names_the_other(self, machine, said):
        """The daemon of the other runtime folder is named by its process, and is still at work."""
        other = machine.daemon(machine.another_runtime)
        self.assertIsNotNone(other, said)
        self.assertRegex(said, rf"{machine.data} is served through another runtime folder .*\(pid {other['pid']}\)")

    def assert_says_that_the_look_failed(self, machine, said):
        self.assertRegex(said, rf"\] to read: whether another daemon serves {machine.data} is not known, .* this look is made to fail\n")

    def test_a_run_is_refused_with_its_daemon_at_work_while_another_serves_the_folder(self):
        for direction, (before, _, _, incoming) in DIRECTIONS.items():
            with self.subTest(direction=direction):
                machine = self.switchable("ankurah-0.10", direction)
                machine.start_daemon(FWD_RUNTIME_DIR=str(machine.another_runtime))
                ended = machine.cutover(direction)
                self.assertEqual(ended.status, 1, ended.said)
                self.assert_names_the_other(machine, ended.said)
                self.assertIn("nothing was changed, and the daemon was not stopped", ended.said)
                self.assert_rests(machine, before, serving="old" if incoming == "new" else "new")

    def test_one_that_starts_after_the_first_look_is_met_before_the_folders_are_exchanged(self):
        for direction, call, standing in (
            ("forward", "stop", DIRECTIONS["forward"][0]), ("back", "stop", NEW_PAIR), ("forward", "backup", CONVERTED),
        ):
            with self.subTest(direction=direction, starts_at=call):
                machine = self.switchable("ankurah-0.10", direction)
                machine.faults = [f"{machine.old if direction == 'forward' else machine.new}:starts-another-at-{call}"]
                ended = machine.cutover(direction)
                self.assert_names_the_other(machine, ended.said)
                self.assert_has_a_row_by_hand(direction, "is served through another runtime folder", ended.said)
                self.assert_undone(machine, ended, standing)

    def test_one_that_starts_on_the_new_folder_is_told_of_and_stops_nothing(self):
        for direction, (_, changes, _, incoming) in DIRECTIONS.items():
            with self.subTest(direction=direction):
                machine = self.switchable("ankurah-0.10", direction)
                machine.faults = [f"{machine.new if incoming == 'new' else machine.old}:starts-another-at-status"]
                ended = machine.cutover(direction)
                self.assertEqual(ended.status, 0, ended.said)
                self.assert_names_the_other(machine, ended.said)
                self.assert_said_as_the_steps_by_hand_have_it("is served through another runtime folder", ended.said, CHECK)
                self.assertLess(ended.said.index("another runtime folder"), ended.said.index("done"))
                self.assert_rests(machine, changes[-1][2], serving=incoming)

    def test_one_that_starts_on_the_new_folder_is_told_of_where_the_folders_are_put_back_under_it(self):
        for direction, (_, _, _, incoming) in DIRECTIONS.items():
            with self.subTest(direction=direction):
                machine = self.switchable("ankurah-0.10", direction)
                build = getattr(machine, incoming)
                machine.faults = [f"{build}:starts-another-at-version", f"{build}:refuses"]
                ended = machine.cutover(direction)
                self.assert_names_the_other(machine, ended.said)
                self.assertRegex(ended.said, r"\] to read: .* another runtime folder .* before anything is run again\n")
                self.assert_has_a_row_by_hand(direction, "is served through another runtime folder", ended.said)
                self.assert_undone(machine, ended, undone(direction))

    def test_a_look_among_the_processes_that_fails_once_is_made_again_wherever_a_run_makes_it(self):
        for direction, (_, changes, _, incoming) in DIRECTIONS.items():
            with self.subTest(direction=direction):
                machine = self.switchable("ankurah-0.10", direction)
                machine.ps_fails_at = (1, 3, 5, 7, 9)  # the first call of each of the five looks
                ended = machine.cutover(direction)
                self.assertEqual(ended.status, 0, ended.said)
                self.assertEqual(ended.said.count("failed: this look is made to fail (try 1 of 3)"), 5, ended.said)
                self.assertNotIn("to read", ended.said)
                self.assert_rests(machine, changes[-1][2], serving=incoming)

    def test_a_look_that_fails_after_the_new_daemon_answered_is_told_of_and_stops_nothing(self):
        for direction, (_, changes, _, incoming) in DIRECTIONS.items():
            with self.subTest(direction=direction):
                machine = self.switchable("ankurah-0.10", direction)
                machine.ps_fails_at = (5, 6, 7)
                ended = machine.cutover(direction)
                self.assertEqual(ended.status, 0, ended.said)
                self.assert_says_that_the_look_failed(machine, ended.said)
                self.assert_said_as_the_steps_by_hand_have_it("is not known, since the look for one gave no answer", ended.said, CHECK)
                self.assertIn("it hosts", ended.said)
                self.assert_rests(machine, changes[-1][2], serving=incoming)

    def test_a_look_that_fails_once_the_folders_are_put_back_is_told_of_and_the_undo_is_done(self):
        for direction, (_, _, _, incoming) in DIRECTIONS.items():
            with self.subTest(direction=direction):
                machine = self.switchable("ankurah-0.10", direction)
                machine.faults, machine.ps_fails_at = [f"{getattr(machine, incoming)}:refuses"], (5, 6, 7)
                ended = machine.cutover(direction)
                self.assert_says_that_the_look_failed(machine, ended.said)
                self.assert_undone(machine, ended, undone(direction))

    def test_a_daemon_on_a_folder_whose_name_begins_with_the_data_folders_is_no_other(self):
        for direction, (_, changes, _, incoming) in DIRECTIONS.items():
            with self.subTest(direction=direction):
                machine = self.switchable("ankurah-0.10", direction)
                copy = machine.data.with_name(f"{machine.data.name}.{machine.new}.check-1") / "data"
                shutil.copytree(machine.data, copy)
                machine.start_daemon(FWD_DATA_DIR=str(copy), FWD_RUNTIME_DIR=str(machine.another_runtime))
                ended = machine.cutover(direction)
                self.assertEqual(ended.status, 0, ended.said)
                self.assertNotIn("another runtime folder", ended.said)
                self.assertIsNotNone(machine.daemon(machine.another_runtime))
                self.assert_rests(machine, changes[-1][2], serving=incoming)
