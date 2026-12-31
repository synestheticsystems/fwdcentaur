"""What cutover.py does where a second daemon serves the data folder, the folder that is to take its place or has
just left it, or one whose name only begins alike, through another runtime folder than the one it was given, whose
locks do not hold that daemon off."""

import shutil

from cutover_testing.case import IN_THE_UNDO, CutoverTest, at, undone
from cutover_testing.machine import PROJECT, wait_until
from cutover_testing.states import CONVERTED, DIRECTIONS, NEW_PAIR, OLD_PAIR

CHECK = "Check what the daemon hosts"  # where the steps by hand say what a person does after a run that ended well


class DaemonsThroughAnotherRuntimeFolder(CutoverTest):
    def assert_names_the_other(self, machine, said, folder=None):
        """The daemon of the other runtime folder is named by its process and by the folder that it serves, the data
        folder where no other is given, and is still at work."""
        other = machine.daemon(machine.another_runtime)
        self.assertIsNotNone(other, said)
        self.assertRegex(said, rf"{folder or machine.data} is served through another runtime folder .*\(pid {other['pid']}\)")

    def start_on_the_resting_folder(self, machine, layout="old"):
        """A look into a folder that rests, the original where no other layout is given, leaves a daemon of its
        build there. Once an undo has put that build back, it is the installed one."""
        program, folder = machine.path(f"fwd.{layout}"), machine.path(f"data.{layout}")
        machine.start_daemon(program if program.exists() else machine.fwd, FWD_DATA_DIR=str(folder), FWD_RUNTIME_DIR=str(machine.another_runtime))

    def assert_says_that_the_look_failed(self, machine, said):
        self.assertRegex(said, rf"\] to read: whether another daemon serves {machine.data}.* is not known, .* this look is made to fail: for a reason that has a line of its own\n")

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

    def test_a_back_is_refused_while_another_serves_the_folder_that_it_would_put_in_place(self):
        machine = self.switchable("ankurah-0.10", "back")
        self.start_on_the_resting_folder(machine)
        ended = machine.cutover("back")
        self.assertEqual(ended.status, 1, ended.said)
        self.assert_names_the_other(machine, ended.said, machine.path("data.old"))
        self.assertIn("nothing was changed, and the daemon was not stopped", ended.said)
        self.assert_rests(machine, NEW_PAIR, serving="new")

    def test_one_that_starts_on_the_resting_folder_during_a_back_is_met_before_the_folders_are_exchanged(self):
        machine = self.switchable("ankurah-0.10", "back")
        ended = machine.cutover_while("back", "sync", lambda: self.start_on_the_resting_folder(machine))
        self.assert_names_the_other(machine, ended.said, machine.path("data.old"))
        self.assert_undone(machine, ended, NEW_PAIR)

    def test_one_that_starts_on_the_resting_folder_as_a_back_stops_its_daemon_is_met_right_after_the_stop(self):
        machine = self.switchable("ankurah-0.10", "back")
        before_the_look_that_comes_next = at("sync", "before", "failure")
        ended = machine.cutover_while("back", "stop", lambda: self.start_on_the_resting_folder(machine), 1, before_the_look_that_comes_next)
        self.assert_names_the_other(machine, ended.said, machine.path("data.old"))
        self.assert_undone(machine, ended, NEW_PAIR)

    def test_one_that_starts_on_the_resting_folder_after_the_last_look_of_a_back_is_told_of(self):
        machine = self.switchable("ankurah-0.10", "back")
        ended = machine.cutover_while("back", "exchange", lambda: self.start_on_the_resting_folder(machine))
        self.assertEqual(ended.status, 0, ended.said)
        self.assert_names_the_other(machine, ended.said, machine.path("data.old"))
        self.assert_rests(machine, OLD_PAIR, serving="old")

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
                checkouts = machine.data / "projects" / PROJECT / "checkouts.json"
                wait_until(checkouts.exists, "the other daemon to write by the path that it began with")
                self.assertIn(getattr(machine, incoming), checkouts.read_text())
                put_aside = machine.path("data.new" if direction == "forward" else "data.old")
                self.assertIn(f"goes on serving {put_aside} once they are put back, and writes each project's checkouts.json into {machine.data}", ended.said)
                self.assert_has_a_row_by_hand(direction, "where it began after this run had exchanged the folders it goes on serving", ended.said)
                self.assertEqual(ended.said.count("to read"), 1, ended.said)

    def test_one_that_began_right_before_the_folders_were_exchanged_is_not_said_to_serve_the_new_one(self):
        for direction in DIRECTIONS:
            with self.subTest(direction=direction):
                machine = self.switchable("ankurah-0.10", direction)

                def start_another():
                    machine.start_daemon(FWD_RUNTIME_DIR=str(machine.another_runtime))

                ended = machine.cutover_while(direction, "exchange", start_another)
                self.assertIn("these files changed right before the folders were exchanged", ended.said)
                self.assert_names_the_other(machine, ended.said)
                self.assertIn(f"; where it began before, it serves {machine.data}: end it", ended.said)
                self.assertEqual(ended.said.count("to read"), 1, ended.said)
                self.assert_undone(machine, ended, undone(direction))

    def test_one_that_starts_on_the_resting_folder_is_told_of_where_that_folder_is_put_back_under_it(self):
        for direction, layout in (("forward", "old"), ("back", "new")):
            for right_before, call in (("start", 1), ("rename", IN_THE_UNDO)):
                with self.subTest(direction=direction, right_before=right_before):
                    machine = self.switchable("ankurah-0.10", direction)
                    machine.faults = [f"{machine.new if direction == 'forward' else machine.old}:refuses"]
                    ended = machine.cutover_while(direction, right_before, lambda: self.start_on_the_resting_folder(machine, layout), call)
                    self.assert_names_the_other(machine, ended.said, machine.path(f"data.{layout}"))
                    self.assertIn(f"it serves the folder that is put back at {machine.data}, ", ended.said)
                    self.assert_has_a_row_by_hand(direction, "it serves the folder that is put back at", ended.said)
                    # One that was there before the undo is told of before it, since an undo that fails makes no look after it.
                    self.assertEqual("undone: " in ended.said.partition("to read")[0], right_before == "rename", ended.said)
                    self.assertEqual(ended.said.count("to read"), 1, ended.said)
                    self.assert_undone(machine, ended, undone(direction))

    def test_a_look_among_the_processes_that_fails_once_is_made_again_wherever_a_run_makes_it(self):
        for direction, (_, changes, _, incoming) in DIRECTIONS.items():
            with self.subTest(direction=direction):
                machine = self.switchable("ankurah-0.10", direction)
                machine.ps_fails_at = (1, 3, 5, 7, 9)  # the first call of each of the five looks
                ended = machine.cutover(direction)
                self.assertEqual(ended.status, 0, ended.said)
                self.assertEqual(ended.said.count("for a reason that has a line of its own (try 1 of 3)"), 5, ended.said)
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

    def test_a_look_of_the_undo_that_fails_is_told_of_and_the_undo_is_done(self):
        for direction, (_, _, _, incoming) in DIRECTIONS.items():
            for look, calls in (("before the exchange", (5, 6, 7)), ("after it", (6, 7, 8))):
                with self.subTest(direction=direction, look=look):
                    machine = self.switchable("ankurah-0.10", direction)
                    machine.faults, machine.ps_fails_at = [f"{getattr(machine, incoming)}:refuses"], calls
                    ended = machine.cutover(direction)
                    self.assert_says_that_the_look_failed(machine, ended.said)
                    self.assert_has_a_row_by_hand(direction, "is not known, since the look for one gave no answer", ended.said)
                    self.assertEqual("undone: " in ended.said.partition("to read")[0], look == "after it", ended.said)
                    self.assert_undone(machine, ended, undone(direction))

    def test_one_that_starts_after_the_look_of_the_undo_is_told_of_once_the_folders_are_put_back(self):
        for direction, (_, _, _, incoming) in DIRECTIONS.items():
            with self.subTest(direction=direction):
                machine = self.switchable("ankurah-0.10", direction)
                machine.faults = [f"{getattr(machine, incoming)}:refuses"]

                def start_another():
                    machine.faults = []
                    program = machine.staged if direction == "forward" else machine.path("fwd.old")
                    machine.start_daemon(program, FWD_RUNTIME_DIR=str(machine.another_runtime))

                ended = machine.cutover_while(direction, "exchange", start_another, IN_THE_UNDO)
                self.assert_names_the_other(machine, ended.said)
                self.assert_has_a_row_by_hand(direction, "where it began before the folders were put back it serves", ended.said)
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
