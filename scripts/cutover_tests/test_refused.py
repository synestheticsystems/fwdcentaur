"""When cutover.py leaves the daemon at work, or switches nothing: a name that is taken, a path that lies in a
folder that moves, a program or a daemon that is not the one it needs, a lock that another process has."""

import shutil
import subprocess
import sys

from cutover_testing.by_hand_file import below, table
from cutover_testing.case import CutoverTest
from cutover_testing.machine import wait_until
from cutover_testing.states import DIRECTIONS, FORWARD_EXCHANGED, FORWARD_RENAMED, NEW_PAIR
from cutover_testing.steps_by_hand import StepsByHand


class RunsRefused(CutoverTest):
    def assert_refused_with_the_daemon_at_work(self, machine, ended, status, reason):
        self.assertEqual(ended.status, status, ended.said)
        self.assertIn(reason, ended.said)
        self.assertNotIn("stopping the daemon", ended.said)
        self.assertEqual(machine.daemon(), self.daemon)

    def test_forward_refuses_a_program_that_does_not_run_before_the_daemon_is_stopped(self):
        machine = self.switchable("ankurah-0.10", "forward")
        self.daemon = machine.daemon()
        for program in (machine.staged, machine.converter, machine.judge):
            whole = program.read_bytes()
            for broken in ("missing", "ends with an error"):
                with self.subTest(program=program.name, broken=broken):
                    program.write_text("#!/bin/sh\nexit 3\n")
                    if broken == "missing":
                        program.unlink()
                    ended = machine.cutover("forward")
                    self.assert_refused_with_the_daemon_at_work(machine, ended, 1, f"{program} does not run")
                    self.assert_said_as_the_steps_by_hand_have_it("does not run", ended.said)
                    program.write_bytes(whole)
                    program.chmod(0o755)

    def test_forward_refuses_a_name_that_is_taken_before_the_daemon_is_stopped(self):
        machine = self.switchable("ankurah-0.10", "forward")
        self.daemon = machine.daemon()
        for taken in (machine.report, *map(machine.path, ("data.old", "data.new", "fwd.old", "fwd.incoming"))):
            with self.subTest(taken=taken.name):
                taken.mkdir()
                self.assert_refused_with_the_daemon_at_work(machine, machine.cutover("forward"), 1, f"{taken} exists already")
                taken.rmdir()
        (machine.home / "way-in").symlink_to(machine.data)
        self.assert_said_as_the_steps_by_hand_have_it("name a folder for the report that does not", machine.cutover("forward", report=machine.backups).said)
        for report, reason in (
            (machine.home / "nowhere/report", f"{machine.home / 'nowhere'} is no folder"),
            (machine.data / "report", "lies in a folder that this run reads or moves"),
            (machine.home / "way-in/report", "lies in a folder that this run reads or moves"),
            (machine.path("data.new"), "lies in a folder that this run reads or moves"),
        ):
            with self.subTest(report=report):
                self.assert_refused_with_the_daemon_at_work(machine, machine.cutover("forward", report=report), 1, reason)
                self.assertFalse(report.exists())

    def test_a_name_that_a_link_has_is_taken_though_the_link_leads_nowhere(self):
        for direction, names in (("forward", ("data.old", "data.new", "fwd.old", "fwd.incoming")), ("back", ("data.new", "fwd.new"))):
            machine = self.switchable("ankurah-0.10", direction)
            self.daemon = machine.daemon()
            for taken in map(machine.path, names):
                with self.subTest(direction=direction, taken=taken.name):
                    taken.symlink_to(machine.home / "nowhere")
                    self.assert_refused_with_the_daemon_at_work(machine, machine.cutover(direction), 1, f"{taken} exists already")
                    taken.unlink()

    def test_forward_neither_writes_over_nor_removes_what_has_the_name_of_its_copy_of_the_staged_fwd(self):
        for met in ("a file", "a link to a file", "the staged fwd"):
            with self.subTest(met=met):
                machine = self.switchable("ankurah-0.10", "forward")
                self.daemon = machine.daemon()
                incoming = machine.path("fwd.incoming")
                if met == "a link to a file":
                    incoming.symlink_to(machine.home / "another")
                    incoming.write_text("a file of another's")
                elif met == "a file":
                    incoming.write_text("a file of another's")
                else:
                    machine.staged = machine.staged.rename(incoming)
                its_link, its_content = incoming.is_symlink(), incoming.read_bytes()
                self.assert_refused_with_the_daemon_at_work(machine, machine.cutover("forward"), 1, f"{incoming} exists already")
                self.assertEqual((incoming.is_symlink(), incoming.read_bytes()), (its_link, its_content))
                self.assertIn(f"  {incoming}\n", StepsByHand(self, machine).run("3. Look into each folder"))
                (done,) = [row[-1] for row in table("When a run refuses to begin") if "`$fwd.incoming`" in row[0]]
                self.assertIn("Give it another name", done)

    def test_a_runtime_folder_or_an_installed_fwd_that_would_move_with_a_folder_is_refused(self):
        ways = ("by its name", "by a link that leads into it", "by a link that lies in it", "by its name in another case")
        for direction, folder, leads_there in (
            *((direction, "data", way) for direction in DIRECTIONS for way in ways), ("back", "data.old", "by its name"),
        ):
            for moves, option in (("runtime", "--runtime-dir"), ("fwd", "--installed")):
                with self.subTest(direction=direction, moves=moves, folder=folder, leads_there=leads_there):
                    machine = self.machine("ankurah-0.10", DIRECTIONS[direction][0])
                    inside = machine.path(folder) / "inside"
                    inside.mkdir()
                    if leads_there == "by a link that leads into it":
                        (machine.home / "way-in").symlink_to(inside)
                        inside = machine.home / "way-in"
                    elif leads_there == "by a link that lies in it":
                        inside = inside.rename(machine.home / "elsewhere")
                        machine.path(folder).joinpath("way-out").symlink_to(inside)
                        inside = machine.path(folder) / "way-out"
                    elif leads_there == "by its name in another case":
                        inside = machine.path(folder).with_name(machine.path(folder).name.upper()) / "inside"
                        if not inside.exists():
                            continue  # the disk tells cases apart, so that this is no name of the folder
                    if moves == "runtime":
                        machine.runtime = inside
                    else:
                        machine.fwd = machine.fwd.rename(inside / "fwd")
                    machine.start_daemon()
                    self.daemon = machine.daemon()
                    ended = machine.cutover(direction)
                    self.assert_refused_with_the_daemon_at_work(machine, ended, 1, f"{getattr(machine, moves)} lies in a folder that this run moves")
                    self.assert_said_as_the_steps_by_hand_have_it("lies in a folder that this run moves", ended.said)
                    self.assertIn(f"outside the data folder and the two folders that rest beside it, and name that place with {option}", ended.said)
                    self.assertIn(f"`{option}`", below("When a run refuses to begin"))
                    self.assertTrue(machine.lock_is_held("daemon.lock"))

    def test_a_run_over_what_an_earlier_one_left_has_a_person_look_before_anything_is_moved(self):
        for direction, standing, reason in (
            ("forward", FORWARD_EXCHANGED, "exists already"), ("forward", FORWARD_RENAMED, "exists already"), ("forward", NEW_PAIR, "exists already"),
            *(("back", standing, "is missing, so there is nothing to go back to") for standing in (FORWARD_EXCHANGED, FORWARD_RENAMED)),
            ("back", {**NEW_PAIR, "fwd.new": "new"}, "exists already"),
        ):
            with self.subTest(direction=direction, standing=standing):
                machine = self.machine("ankurah-0.10", standing)
                self.daemon = None
                ended = machine.cutover(direction)
                self.assert_refused_with_the_daemon_at_work(machine, ended, 1, reason)
                self.assert_said_as_the_steps_by_hand_have_it(reason, ended.said)
                self.assertNotIn("move it aside first", ended.said)
                self.assertIn("move nothing before you have looked", ended.said)
                self.assert_names_its_steps(machine, ended.said)
                self.assertEqual(machine.standing(), standing)

    def test_a_run_with_no_daemon_or_with_that_of_another_folder_is_refused(self):
        for direction in DIRECTIONS:
            with self.subTest(direction=direction, answers="no daemon"):
                machine = self.machine("ankurah-0.10", DIRECTIONS[direction][0])
                self.daemon = None
                ended = machine.cutover(direction)
                self.assert_refused_with_the_daemon_at_work(machine, ended, 1, f"no daemon answers through {machine.runtime} (no daemon is answering: nothing listens where the last one did)")
                self.assert_said_as_the_steps_by_hand_have_it("no daemon answers through", ended.said)
            with self.subTest(direction=direction, answers="the daemon of another folder"):
                machine = self.machine("ankurah-0.10", DIRECTIONS[direction][0])
                another = machine.data.with_name(f"{machine.data.name}.another")
                shutil.copytree(machine.data, another)
                machine.start_daemon(FWD_DATA_DIR=str(another))
                self.daemon = machine.daemon()
                ended = machine.cutover(direction)
                self.assert_refused_with_the_daemon_at_work(machine, ended, 1, f"does not name --data-dir {machine.data}: ")
                self.assert_has_a_row_by_hand(direction, "does not name --data-dir", ended.said)
                self.assertEqual(machine.standing(), DIRECTIONS[direction][0])

    def test_a_run_that_meets_no_installed_fwd_or_an_answer_it_cannot_read_says_so_and_changes_nothing(self):
        for direction, build in (("forward", "old"), ("back", "new")):
            with self.subTest(direction=direction, met="no installed fwd"):
                machine = self.switchable("ankurah-0.10", direction)
                self.daemon = machine.daemon()
                machine.fwd.unlink()
                ended = machine.cutover(direction)
                self.assert_refused_with_the_daemon_at_work(machine, ended, 1, f"'{machine.fwd}'; nothing was changed")
                self.assertNotIn("Traceback", ended.said)
            for fault, reason in (("unreadable", "KeyError: 'tasks'"), ("no-json", "JSONDecodeError: ")):
                with self.subTest(direction=direction, met=fault):
                    machine = self.switchable("ankurah-0.10", direction)
                    self.daemon = machine.daemon()
                    machine.faults = [f"{getattr(machine, build)}:{fault}"]
                    ended = machine.cutover(direction)
                    self.assert_refused_with_the_daemon_at_work(machine, ended, 1, reason)
                    self.assert_said_as_the_steps_by_hand_have_it("nothing was changed, and the daemon was not stopped", ended.said)
                    self.assertNotIn("Traceback", ended.said)

    def test_the_judge_and_the_report_are_asked_for_by_the_hop_that_takes_them_and_by_no_other(self):
        for hop, reason in (("ankurah-0.10", "needs --judge and --report"), ("one-store", "takes neither --judge nor --report")):
            with self.subTest(hop=hop):
                machine = self.switchable(hop, "forward")
                self.daemon = machine.daemon()
                machine.judged = not machine.judged
                self.assert_refused_with_the_daemon_at_work(machine, machine.cutover("forward"), 2, reason)

    def test_a_run_stops_no_daemon_that_took_the_place_of_the_one_it_looked_at(self):
        for direction, (before, _, _, incoming) in DIRECTIONS.items():
            with self.subTest(direction=direction):
                machine, outgoing = self.switchable("ankurah-0.10", direction), "old" if incoming == "new" else "new"
                looked_at = machine.daemon()
                machine.faults = [f"{getattr(machine, outgoing)}:ends-the-daemon-at-decisions"]
                ended = machine.cutover(direction)
                self.assertEqual(ended.status, 1, ended.said)
                self.assert_has_a_row_by_hand(direction, "took the place of the one that was looked at", ended.said)
                self.assertIn("nothing is switched over", ended.said)
                self.assertNotIn("stopping the daemon", ended.said)
                self.assert_rests(machine, before, serving=outgoing)
                self.assertNotEqual(machine.daemon()["pid"], looked_at["pid"])

    def test_a_run_goes_on_where_the_daemon_that_it_looked_at_ended_and_no_other_started(self):
        for direction, (_, changes, _, incoming) in DIRECTIONS.items():
            with self.subTest(direction=direction):
                machine, outgoing = self.switchable("ankurah-0.10", direction), "old" if incoming == "new" else "new"
                machine.faults = [f"{getattr(machine, outgoing)}:ends-the-daemon-after-decisions"]
                ended = machine.cutover(direction)
                self.assertEqual(ended.status, 0, ended.said)
                self.assert_rests(machine, changes[-1][2], serving=incoming)


class LocksThatAnotherHolds(CutoverTest):
    """A command that starts a daemon holds the one lock, and a daemon that serves the other. Whoever has
    either is not driven over."""

    def another_waits_for(self, machine, name):
        """A process that takes the lock `name` as soon as it is free, and keeps it."""
        takes = "import fcntl, sys, time; file = open(sys.argv[1], 'a'); print('waits', flush=True); fcntl.flock(file, fcntl.LOCK_EX); time.sleep(600)"
        another = subprocess.Popen([sys.executable, "-c", takes, machine.runtime / name], stdout=subprocess.PIPE, text=True)
        self.addCleanup(another.stdout.close)
        self.addCleanup(another.wait)
        self.addCleanup(another.kill)
        self.assertEqual(another.stdout.readline(), "waits\n")
        return another

    def test_a_run_ends_with_the_daemon_at_work_while_a_command_holds_the_bootstrap_lock(self):
        for direction, (before, _, _, incoming) in DIRECTIONS.items():
            with self.subTest(direction=direction):
                machine = self.switchable("ankurah-0.10", direction)
                daemon, another = machine.daemon(), self.another_waits_for(machine, "daemon.bootstrap.lock")
                wait_until(lambda: machine.lock_is_held("daemon.bootstrap.lock"), "the other process to have the lock")
                machine.limits = {"LOCK_WAIT": 1}
                ended = machine.cutover(direction)
                self.assertEqual(ended.status, 1, ended.said)
                self.assertRegex(ended.said, "the bootstrap lock at .* is held by another process")
                self.assert_has_a_row_by_hand(direction, "the bootstrap lock at", ended.said)
                self.assertIn("nothing is switched over", ended.said)
                self.assertNotIn("stopping the daemon", ended.said)
                another.kill()
                another.wait()
                self.assert_rests(machine, before, serving="old" if incoming == "new" else "new")
                self.assertEqual(machine.daemon(), daemon)

    def test_a_run_switches_nothing_where_another_gets_the_lifetime_lock_as_the_daemon_ends(self):
        for direction, (before, _, _, _) in DIRECTIONS.items():
            with self.subTest(direction=direction):
                machine = self.switchable("ankurah-0.10", direction)
                another = self.another_waits_for(machine, "daemon.lock")
                ended = machine.cutover(direction)
                self.assertRegex(ended.said, "the lifetime lock at .* is held by another process")
                self.assert_has_a_row_by_hand(direction, "the lifetime lock at", ended.said)
                self.assertNotIn("backing up", ended.said)
                another.kill()
                another.wait()
                self.assert_undone(machine, ended, before)
