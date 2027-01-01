"""What cutover.py leaves when a program that it calls fails, when another writes to the data folder, takes a name or
replaces a fwd during the run, when the disk does not take what was written, or when the new daemon is not as the old
one was."""

import os
import re
import shutil

from cutover_run.hops import HOPS
from cutover_testing.case import CutoverTest, IN_THE_UNDO, at, undone
from cutover_testing.machine import ANOTHER_PROJECT, PROJECT, SCRIPT, sha256
from cutover_testing.states import BEFORE_FORWARD, CONVERTED, DIRECTIONS, FORWARD_COPIED, NEW_PAIR
from cutover_testing.steps_by_hand import StepsByHand


def the_way_back(machine):
    """The whole command, as a person can paste it."""
    folders = f"--data-dir '{machine.data}' --runtime-dir {machine.runtime} --installed {machine.fwd}"
    return f"python3 {SCRIPT} back --hop ankurah-0.10 {folders}"


class RunsThatFail(CutoverTest):
    def test_a_program_that_fails_leaves_nothing_switched(self):
        for hop in HOPS:
            for faults, converter_does, looked_up, goes_on, standing in (
                ([("old", "backup-fails")], "", "failed:", " Error: nothing was backed up into ", BEFORE_FORWARD),
                ([], "fails", "the conversion failed", ": this conversion is made to fail,\nfor a reason that has a line of its own", BEFORE_FORWARD),
                ([], "edits-the-index-at-its-end", "these files changed while the incoming folder was made ready", ", so nothing is switched; run it again: projects.toml", CONVERTED),
                ([("new", "refuses")], "", "the daemon it started exited with status", " 1", CONVERTED),
                ([("new", "silent")], "", "the daemon it started did not answer within", " 1 s", CONVERTED),
            ):
                with self.subTest(hop=hop, reason=looked_up):
                    machine = self.switchable(hop, "forward")
                    machine.faults, machine.converter_does = [f"{getattr(machine, build)}:{fault}" for build, fault in faults], converter_does
                    ended = machine.cutover("forward", start_wait=1 if ("new", "silent") in faults else None)
                    self.assertIn(looked_up + goes_on, ended.said)
                    self.assert_has_a_row_by_hand("forward", looked_up, ended.said)
                    self.assert_undone(machine, ended, standing)

    def test_what_fwd_says_of_a_call_that_failed_is_told_with_its_cause(self):
        machine = self.switchable("ankurah-0.10", "forward")
        machine.faults = [f"{machine.old}:backup-fails"]
        ended = machine.cutover("forward")
        self.assertRegex(ended.said, "FAILED: .* failed: Error: nothing was backed up into .* was removed; Caused by: this backup is made to fail\n")

    def test_a_write_beside_the_stores_during_the_conversion_ends_a_run_that_is_only_made_again(self):
        for converter_does, words, standing in (
            ("edits-the-index", "is not as it was when the run began", BEFORE_FORWARD),
            ("edits-the-index-at-its-end", "these files changed while the incoming folder was made ready", CONVERTED),
        ):
            with self.subTest(converter_does=converter_does):
                machine = self.switchable("ankurah-0.10", "forward")
                machine.converter_does = converter_does
                ended = machine.cutover("forward")
                self.assert_has_a_row_by_hand("forward", words, ended.said)
                self.assert_undone(machine, ended, standing)
                machine.converter_does = ""
                StepsByHand(self, machine).run_again("forward")

    def test_a_write_to_the_index_once_the_incoming_folder_is_made_is_not_left_behind(self):
        for direction in DIRECTIONS:
            for change, words in (
                ("sync", "these files changed while the incoming folder was made ready"),
                ("exchange", "these files changed right before the folders were exchanged"),
            ):
                with self.subTest(direction=direction, right_before=change):
                    machine = self.switchable("ankurah-0.10", direction)
                    index = machine.data / "projects.toml"
                    written = index.read_text() + "# written late\n"
                    ended = machine.cutover_while(direction, change, lambda: index.write_text(written))
                    self.assertIn(": projects.toml\n", ended.said)
                    self.assert_has_a_row_by_hand(direction, words, ended.said)
                    self.assert_undone(machine, ended, undone(direction))
                    self.assertEqual(index.read_text(), written)
                    StepsByHand(self, machine).run_again(direction)

    def test_an_undo_says_that_the_folder_it_moves_away_can_hold_a_write_though_no_daemon_was_started(self):
        for direction, taken, incoming in (("forward", "fwd.incoming", "data.new"), ("back", "fwd.new", "data.old")):
            with self.subTest(direction=direction):
                machine = self.switchable("ankurah-0.10", direction)

                def register_a_project_and_take_a_name():
                    with open(machine.data / "projects.toml", "a") as index:
                        index.write(f'\n[[project]]\nid = "{ANOTHER_PROJECT}"\nname = "made up too"\n')
                    machine.path(taken).touch()

                ended = machine.cutover_while(direction, "rename", register_a_project_and_take_a_name)
                self.assertEqual(ended.status, 1, ended.said)
                self.assertNotIn("the daemon it started", ended.said)
                self.assertIn(ANOTHER_PROJECT, (machine.path(incoming) / "projects.toml").read_text())
                self.assertNotIn(ANOTHER_PROJECT, (machine.data / "projects.toml").read_text())
                self.assertIn(f"{machine.path(incoming)} was in place for a time, so a command can have written to it", ended.said)
                looked = StepsByHand(self, machine).run("Look for a project that a command registered or changed", folder=machine.path(incoming))
                self.assertIn(f'> id = "{ANOTHER_PROJECT}"', looked.splitlines())
                self.assertNotIn("<", looked)

    def test_a_name_that_another_takes_after_the_look_is_left_to_it(self):
        for direction, name in (("forward", "fwd.incoming"), ("forward", "fwd.old"), ("back", "fwd.new")):
            with self.subTest(direction=direction, name=name):
                machine = self.switchable("ankurah-0.10", direction)
                taken = machine.path(name)
                ended = machine.cutover_while(direction, "exchange", lambda: taken.write_text("a file of another's"))
                self.assertIn("File exists: '", ended.said)
                self.assert_undone(machine, ended, undone(direction) | {name: "neither build"})
                self.assertEqual(taken.read_text(), "a file of another's")

    def test_a_failed_undo_names_a_link_that_leads_nowhere_among_the_names_that_are_taken(self):
        machine = self.switchable("ankurah-0.10", "back")
        machine.path("fwd.incoming").symlink_to(machine.home / "nowhere")
        ended = machine.cutover("back", at("start", "before", "failure"), at("install", "before", "failure", call=IN_THE_UNDO))
        self.assertEqual(ended.status, 2, ended.said)
        self.assertRegex(ended.said, rf"present now: [^;]*{re.escape(str(machine.path('fwd.incoming')))};")

    def test_a_fwd_that_another_replaces_during_a_run_is_neither_installed_nor_kept_as_the_one_from_before(self):
        for direction, replaced in (("forward", "fwd"), ("forward", "staged"), ("back", "fwd"), ("back", "fwd.old")):
            with self.subTest(direction=direction, replaced=replaced):
                machine = self.switchable("ankurah-0.10", direction)
                binary = machine.staged if replaced == "staged" else machine.path(replaced)
                another = binary.with_name("another")

                def install_another():
                    shutil.copy2(binary, another)
                    with open(another, "a") as file:
                        file.write("# another build\n")
                    os.replace(another, binary)

                ended = machine.cutover_while(direction, "exchange", install_another)
                self.assertIn(f"{binary} is not the program whose SHA-256 this run printed", ended.said)
                self.assertIn(sha256(binary), ended.said)
                self.assert_has_a_row_by_hand(direction, "is not the program whose SHA-256 this run printed", ended.said)
                self.assert_undone(machine, ended, undone(direction) | ({} if replaced == "staged" else {replaced: "neither build"}))

    def test_a_copy_of_the_staged_fwd_that_cannot_be_made_leaves_nothing_under_its_name(self):
        machine = self.switchable("ankurah-0.10", "forward")
        ended = machine.cutover_while("forward", "exchange", machine.staged.unlink)
        self.assertIn(f"No such file or directory: '{machine.staged}'", ended.said)
        self.assert_undone(machine, ended, CONVERTED)

    def test_what_the_disk_does_not_hold_yet_is_not_put_in_place(self):
        for direction, call, incoming, unsynced, standing in (
            ("forward", 1, "data.new", "projects/unreadable", CONVERTED),
            ("forward", 2, "fwd.incoming", "", FORWARD_COPIED),
            ("back", 1, "data.old", "projects/unreadable", NEW_PAIR),
        ):
            with self.subTest(direction=direction, incoming=incoming):
                machine = self.switchable("ankurah-0.10", direction)
                stood, path = [], machine.path(incoming) / unsynced

                def make_unreadable():
                    stood.append(machine.standing())
                    path.parent.mkdir(exist_ok=True)
                    path.touch()
                    path.chmod(0)

                ended = machine.cutover_while(direction, "sync", make_unreadable, call)
                self.assertEqual(stood, [standing])
                self.assertIn(f"FAILED: [Errno 13] Permission denied: '{path}'", ended.said)
                self.assert_undone(machine, ended, undone(direction))

    def test_a_new_daemon_that_does_not_host_what_the_old_one_did_is_reported_and_stays(self):
        for direction, (_, changes, _, build) in DIRECTIONS.items():
            # What `back` finds missing was written after the cutover, as far as the script can tell.
            of_a_forward = (
                ("hosts-none", f"missing ['{PROJECT}']", "missing"), ("shrunk", f"counts shrank in {PROJECT}", "counts shrank in"),
            )
            for fault, reason, looked_up in (
                ("project-error", "could not open 1 project(s): this project is made not to open", "could not open"),
                ("unreadable", "KeyError: 'tasks'", None),
                *(of_a_forward if direction == "forward" else ()),
            ):
                with self.subTest(direction=direction, fault=fault):
                    machine = self.switchable("ankurah-0.10", direction)
                    machine.faults = [f"{machine.new if build == 'new' else machine.old}:{fault}"]
                    ended = machine.cutover(direction)
                    self.assertEqual(ended.status, 1, ended.said)
                    self.assertIn(reason, ended.said)
                    for words in ("FAILED AFTER THE SWITCH", "is in place and serving", *([looked_up] if looked_up else [])):
                        self.assert_said_as_the_steps_by_hand_have_it(words, ended.said)
                    if fault == "shrunk":
                        self.assertIn(f"{machine.report / 'counts.tsv'} has both numbers", ended.said)
                    in_place, what_next = {
                        "forward": ("the new pair", f"going back is your decision: {the_way_back(machine)}"),
                        "back": ("the previous pair", f"to go forward again, {HOPS['ankurah-0.10'].by_hand}"),
                    }[direction]
                    self.assertIn(f"{in_place} is in place and serving", ended.said)
                    self.assertIn(what_next, ended.said)
                    if direction == "forward":
                        self.assert_said_as_the_steps_by_hand_have_it("going back is your decision:", ended.said, "When it failed after the switch")
                    self.assert_rests(machine, changes[-1][2], serving=build)
