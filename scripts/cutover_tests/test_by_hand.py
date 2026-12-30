"""The commands of cutover-ankurah-0.10-by-hand.md where no run was killed, and the limits that it names."""

import os
import shutil
import signal
import sqlite3
import subprocess
import threading
from contextlib import closing

from cutover_run.machine import START_WAIT, STOP_WAIT
from cutover_run.steps.directions import BACKUP_LIMIT
from cutover_run.system.locks import LOCK_WAIT
from cutover_run.system.programs import READ_LIMIT, READ_TRIES
from cutover_testing.by_hand_file import BY_HAND, below, headings, places_linked, rows_of_the_runs_undone
from cutover_testing.case import CutoverTest
from cutover_testing.machine import ANOTHER_PROJECT, GIVES_UP_AFTER, PROJECT, is_running, wait_until
from cutover_testing.states import (
    BACK_EXCHANGED, BACK_RENAMED, BEFORE_FORWARD, CONVERTED, DIRECTIONS, FORWARD_COPIED, FORWARD_EXCHANGED, FORWARD_LINKED,
    FORWARD_RENAMED, NEW_PAIR,
)
from cutover_testing.steps_by_hand import StepsByHand

# Stands in for the python3 that the undo by hand calls as `python3 -c <code> <scripts> ...`, and calls it.
WAITS_A_SECOND_FOR_A_LOCK = """code="$2"; shift 2; exec /usr/bin/python3 -c "import sys; sys.path.insert(0, sys.argv[1])
from cutover_run.system import locks; locks.LOCK_WAIT = 1
$code" "$@" """


class StepsByHandWithoutAKill(CutoverTest):
    def test_the_limits_are_those_of_the_script(self):
        text = " ".join(BY_HAND.read_text().split())
        for words in (
            f"`--stop-wait` gives it more than {STOP_WAIT} seconds",
            f"`--start-wait` gives it more than {START_WAIT} seconds",
            f"gives one that only reads {READ_LIMIT} seconds and makes it {['once', 'twice', 'three times'][READ_TRIES - 1]}",
            f"the backup {BACKUP_LIMIT} seconds",
            f"for each lock {LOCK_WAIT} seconds at most",
        ):
            self.assertIn(words, text)

    def test_whatever_sends_a_person_on_names_a_heading_of_the_file(self):
        self.assertLessEqual(set(places_linked(BY_HAND.read_text())), set(headings()))

    def test_the_checkouts_that_a_daemon_wrote_into_the_folder_put_back_under_it_are_told_by_the_backup(self):
        for bound_before in ((PROJECT, ANOTHER_PROJECT), (ANOTHER_PROJECT,), ()):
            with self.subTest(bound_before=bound_before):
                machine = self.switchable("ankurah-0.10", "forward")
                files = {project: machine.data / "projects" / project / "checkouts.json" for project in (PROJECT, ANOTHER_PROJECT)}
                for project in bound_before:
                    files[project].parent.mkdir(parents=True)
                    files[project].write_text('[{"root": "/a/checkout", "scope": "a scope by its id in the original"}]')
                machine.faults = [f"{machine.new}:starts-another-at-version", f"{machine.new}:refuses"]
                ended, steps, written = machine.cutover("forward"), StepsByHand(self, machine), files[PROJECT]
                self.assert_undone(machine, ended, CONVERTED)
                (backup,) = machine.backups.iterdir()
                wait_until(lambda: written.exists() and machine.new in written.read_text(), "the other daemon to write by the path that it began with")
                (named,) = steps.run("Look after the checkouts", name=backup.name).splitlines()
                self.assertIn(str(written), named)
                for mistyped in (f"{backup.name}0", ""):  # the second is the folder of all backups
                    said = steps.run("Look after the checkouts", name=mistyped)
                    self.assertIn("nothing was looked at", said)
                    self.assertNotIn("checkouts.json", said)
                as_it_was = backup / written.relative_to(machine.data)
                if as_it_was.exists():
                    shutil.copy(as_it_was, written)
                else:
                    written.unlink()
                self.assertEqual(steps.run("Look after the checkouts", name=backup.name), "")

    def test_the_look_for_what_a_command_wrote_counts_each_event_of_a_record_that_the_store_from_before_lacks(self):
        machine = self.machine("ankurah-0.10")
        steps = StepsByHand(self, machine)
        for store in ("store-0.10.sqlite", "store.sqlite"):
            for added, wrote in (([], 0), (["a model"], 0), (["a model", "a record"], 1)):
                with self.subTest(store=store, added=added):
                    folder, before = (machine.home / f"{len(added)} added to {store}" / name for name in ("looked at", "from before"))
                    for place in (folder, before):
                        place.mkdir(parents=True)
                    with closing(sqlite3.connect(before / store, isolation_level=None)) as made:
                        made.execute("PRAGMA journal_mode = WAL")
                        made.execute("CREATE TABLE _ankurah_event (id TEXT PRIMARY KEY, entity_id TEXT NOT NULL)")
                        made.execute("CREATE TABLE _ankurah_model (id TEXT PRIMARY KEY)")
                        made.execute("INSERT INTO _ankurah_model VALUES ('a model')")
                        made.execute("INSERT INTO _ankurah_event VALUES ('1', 'a model'), ('2', 'a record')")
                    shutil.copy(before / store, folder)
                    with closing(sqlite3.connect(folder / store, isolation_level=None)) as written:
                        for number, entity in enumerate(added, start=3):  # which the write-ahead log alone has as long as this is open
                            written.execute("INSERT INTO _ankurah_event VALUES (?, ?)", (str(number), entity))
                        said = steps.run("Look for what a command wrote", folder=folder, before=before / store)
                    self.assertEqual(said, f"{wrote}\n")
                    self.assertEqual([path.name for path in before.iterdir()], [store])

    def test_the_look_for_what_still_runs_lists_a_backup_that_names_neither_folder_of_the_run(self):
        machine = self.machine("ankurah-0.10")
        elsewhere = machine.home / "elsewhere"
        elsewhere.mkdir()
        backup = subprocess.Popen(
            [machine.fwd, "admin", "backup", "--to", elsewhere, "--keep", "7"], env=machine.env(STAND_IN_FAULTS=f"{machine.old}:hangs-at-backup"),
        )
        self.addCleanup(backup.wait)
        self.addCleanup(backup.kill)
        wait_until((machine.record / "hangs-at-backup").exists, "the backup to begin")
        self.assertEqual(StepsByHand(self, machine).pids_still_running(), [backup.pid])

    def test_the_undo_of_a_forward_puts_the_old_pair_back_from_each_state_of_the_switch(self):
        for standing in (FORWARD_EXCHANGED, FORWARD_RENAMED, FORWARD_COPIED, FORWARD_LINKED, NEW_PAIR):
            with self.subTest(standing=standing):
                machine = self.machine("ankurah-0.10", standing)
                steps = StepsByHand(self, machine)
                steps.run("Undo `forward`")
                self.assert_rests(machine, {"data": "original", "fwd": "old", "data.aside": "converted"})
                steps.check("old")

    def test_the_undo_of_a_forward_stops_a_daemon_that_answers_and_goes_no_further_under_another(self):
        machine = self.machine("ankurah-0.10", NEW_PAIR)
        for runtime in (machine.runtime, machine.another_runtime):
            machine.start_daemon(FWD_RUNTIME_DIR=str(runtime))
        steps = StepsByHand(self, machine)
        self.assertIn("another runtime folder", steps.run("Undo `forward`", does="nothing", fails=True))
        self.assert_rests(machine, NEW_PAIR)
        os.kill(machine.daemon(machine.another_runtime)["pid"], signal.SIGTERM)
        wait_until(lambda: not machine.daemon(machine.another_runtime), "the other daemon to end")
        machine.start_daemon()
        steps.run("Undo `forward`")
        self.assert_rests(machine, {"data": "original", "fwd": "old", "data.aside": "converted"})

    def test_the_undo_of_a_forward_is_the_way_back_where_a_back_cannot_go_though_the_new_daemon_answers(self):
        machine = self.switchable("ankurah-0.10", "back")
        machine.faults = [f"{machine.new}:unreadable"]
        daemon, ended, steps = machine.daemon(), machine.cutover("back"), StepsByHand(self, machine)
        self.assertIn("KeyError: 'tasks'; nothing was changed, and the daemon was not stopped", ended.said)
        self.assertEqual(machine.daemon(), daemon)
        (told,) = [done for says, _, done in rows_of_the_runs_undone() if "`KeyError:`" in says]
        self.assertEqual([headings()[place] for place in places_linked(told)], ["Undo `forward`"])
        steps.run("Undo `forward`")
        self.assert_rests(machine, {"data": "original", "fwd": "old", "data.aside": "converted"})
        steps.check("old")

    def with_a_new_daemon_that_never_listens(self):
        """The new pair with such a daemon at work on it, the steps, and the process that step 2 lists for it."""
        machine = self.machine("ankurah-0.10", NEW_PAIR)
        machine.faults = [f"{machine.new}:silent", f"{machine.new}:start-gives-up"]
        with self.assertRaises(subprocess.CalledProcessError):
            machine.start_daemon()
        steps = StepsByHand(self, machine)
        (hangs,) = steps.pids_of_the_installed_build()
        self.addCleanup(lambda: is_running(hangs) and os.kill(hangs, signal.SIGKILL))
        return machine, steps, hangs

    def test_the_undo_of_a_forward_gets_through_once_a_new_daemon_that_never_listens_is_killed(self):
        machine, steps, hangs = self.with_a_new_daemon_that_never_listens()
        self.assert_said_as_the_steps_by_hand_have_it("no daemon answers through", machine.cutover("back").said, "When a run refuses to begin")
        self.assertIn("undo-forward", places_linked(below("When a run refuses to begin").partition("| The look shows |")[0]))
        shorter = steps.stand_in("python3", WAITS_A_SECOND_FOR_A_LOCK)
        said = steps.run("Undo `forward`", does="nothing", fails=True)
        self.assert_said_as_the_steps_by_hand_have_it("the lifetime lock at", said, "Undo `forward`")
        self.assertEqual(machine.standing(), NEW_PAIR)
        shorter.unlink()
        os.kill(hangs, signal.SIGTERM)
        wait_until(lambda: not is_running(hangs), "the daemon that was killed")
        steps.run("Undo `forward`")
        self.assert_rests(machine, {"data": "original", "fwd": "old", "data.aside": "converted"})

    def test_the_undo_of_a_forward_gets_through_where_such_a_daemon_is_killed_while_the_block_waits_for_it(self):
        machine, steps, hangs = self.with_a_new_daemon_that_never_listens()
        said = []
        block = threading.Thread(target=lambda: said.append(steps.run("Undo `forward`")))
        block.start()
        self.addCleanup(block.join)
        wait_until(lambda: machine.lock_is_held("daemon.bootstrap.lock"), "the block to keep every command from starting a daemon")
        os.kill(hangs, signal.SIGTERM)
        block.join()
        self.assert_said_as_the_steps_by_hand_have_it("holding the bootstrap lock", said[0], "Undo `forward`")
        self.assert_rests(machine, {"data": "original", "fwd": "old", "data.aside": "converted"})

    def test_the_undo_of_a_forward_leaves_the_daemon_of_another_folder_at_work(self):
        machine = self.machine("ankurah-0.10", NEW_PAIR)
        another = machine.data.with_name(f"{machine.data.name}.another")
        shutil.copytree(machine.data, another)
        machine.start_daemon(FWD_DATA_DIR=str(another))
        serving = machine.daemon()
        said = StepsByHand(self, machine).run("Undo `forward`", does="nothing", fails=True)
        self.assert_said_as_the_steps_by_hand_have_it("does not name --data-dir", said, "Undo `forward`")
        self.assertEqual(machine.daemon(), serving)
        self.assert_rests(machine, NEW_PAIR, serving="new")

    def test_the_undo_of_a_forward_goes_no_further_while_a_daemon_serves_the_original_by_either_name_that_it_rests_under(self):
        for standing, name, program in ((NEW_PAIR, "data.old", "fwd.old"), (FORWARD_EXCHANGED, "data.new", "fwd")):
            with self.subTest(rests_at=name):
                machine = self.machine("ankurah-0.10", standing)
                resting = str(machine.path(name))
                machine.start_daemon(machine.path(program), FWD_DATA_DIR=resting, FWD_RUNTIME_DIR=str(machine.another_runtime))
                said = StepsByHand(self, machine).run("Undo `forward`", does="nothing", fails=True)
                self.assertIn(f"{resting} is served through another runtime folder", said)
                self.assertIsNotNone(machine.daemon(machine.another_runtime))
                self.assert_rests(machine, standing)

    def test_the_undo_of_a_forward_gets_through_while_sessions_go_on_starting_the_old_build(self):
        machine = self.machine("ankurah-0.10", FORWARD_RENAMED)
        # The command gives up, and lets go of the one lock, long before the daemon that it started, which has the other.
        env, undone = machine.env(STAND_IN_FAULTS=f"{machine.old}:tries-for-long,{machine.old}:start-gives-up"), threading.Event()

        def call_fwd_again_and_again():
            while not undone.is_set():
                subprocess.run([machine.fwd, "graph", "--all"], env=env, capture_output=True, timeout=GIVES_UP_AFTER)

        session = threading.Thread(target=call_fwd_again_and_again)
        session.start()
        self.addCleanup(session.join)
        self.addCleanup(undone.set)
        wait_until(lambda: machine.lock_is_held("daemon.lock"), "a daemon of the old build to try the converted folder")
        said = StepsByHand(self, machine).run("Undo `forward`")
        self.assertEqual(machine.standing(), {"data": "original", "fwd": "old", "data.aside": "converted"})
        self.assertLess(said.index("holding the bootstrap lock"), said.index("holding the lifetime lock"))

    def test_the_log_of_a_daemon_that_was_killed_is_folded_in_though_a_start_gives_up_before_the_daemon_answers(self):
        machine = self.switchable("ankurah-0.10", "forward")
        killed, log = machine.daemon()["pid"], machine.data / "store.sqlite-wal"
        os.kill(killed, signal.SIGKILL)
        wait_until(lambda: not is_running(killed), "the daemon that was killed")
        self.assertTrue(log.exists())
        machine.faults = [f"{machine.old}:tries-for-long", f"{machine.old}:start-gives-up"]
        said = StepsByHand(self, machine).run("Fold in a write-ahead log", complains=True)
        self.assertEqual(said.splitlines()[-1], "store.sqlite")
        self.assert_rests(machine, BEFORE_FORWARD)

    def test_a_new_store_in_the_original_folder_is_moved_aside_whole_once_nothing_has_it_open(self):
        machine, steps, stray = self.with_a_stray_new_store()
        with open(machine.data / "store-0.10.sqlite-wal"):
            self.assertIn(f" {os.getpid()} ", steps.run("Move a stray new store aside", does="nothing"))
        steps.run("Move a stray new store aside")
        self.assert_moved_aside_whole(machine, stray)

    def test_a_new_store_whose_move_was_cut_off_between_two_files_is_whole_in_one_folder_after_the_next(self):
        machine, steps, stray = self.with_a_stray_new_store()
        moves_one_and_dies = steps.stand_in("mv", 'for last; do :; done; /bin/mv "$1" "$last"; kill -9 $PPID')
        steps.run("Move a stray new store aside", fails=True)
        self.assertEqual(len([name for name in stray if (machine.data / name).exists()]), 2)
        moves_one_and_dies.unlink()
        steps.run("Move a stray new store aside")
        self.assert_moved_aside_whole(machine, stray)

    def test_a_new_store_whose_move_was_cut_off_before_its_folder_had_its_name_gets_it_from_the_next(self):
        machine, steps, stray = self.with_a_stray_new_store()
        gives_no_name = steps.stand_in("mv", '[ "$1" != -v ] && exec /bin/mv "$@"')
        steps.run("Move a stray new store aside", fails=True)
        self.assertEqual({path.name for path in machine.data.with_name("fwd.stray").iterdir()}, set(stray))
        gives_no_name.unlink()
        steps.run("Move a stray new store aside")
        self.assert_moved_aside_whole(machine, stray)
        self.assertIn("no new store is in", steps.run("Move a stray new store aside", does="nothing"))
        self.assert_moved_aside_whole(machine, stray)

    def test_no_file_of_a_new_store_is_moved_over_one_of_another_whose_folder_has_no_time_in_its_name_yet(self):
        database, log = "store-0.10.sqlite", "store-0.10.sqlite-wal"
        for of_the_one, of_the_other in (((database, log), (database,)), ((log,), (database, log))):
            with self.subTest(of_the_one=of_the_one, of_the_other=of_the_other):
                machine = self.machine("ankurah-0.10")
                resting = machine.data.with_name("fwd.stray")
                resting.mkdir()
                for folder, names, text in ((machine.data, of_the_one, "the one"), (resting, of_the_other, "the other")):
                    for name in names:
                        (folder / name).write_text(text)
                StepsByHand(self, machine).run("Move a stray new store aside", does="nothing")
                self.assertEqual({path.name: path.read_text() for path in resting.iterdir()}, dict.fromkeys(of_the_other, "the other"))
                self.assertLess(set(of_the_one), {path.name for path in machine.data.iterdir()})

    def test_a_new_store_stays_where_the_look_for_who_has_it_open_fails(self):
        machine, steps, stray = self.with_a_stray_new_store()
        steps.stand_in("lsof", "echo this look is made to fail >&2; exit 1")
        self.assertIn("this look is made to fail", steps.run("Move a stray new store aside", does="nothing"))
        self.assertLess(set(stray), {path.name for path in machine.data.iterdir()})

    def with_a_stray_new_store(self):
        """A machine, the steps on it, and what each file of a new store beside the original one holds."""
        machine = self.machine("ankurah-0.10")
        stray = {name: f"what is in {name}" for name in ("store-0.10.sqlite", "store-0.10.sqlite-wal", "store-0.10.sqlite-shm")}
        for name, text in stray.items():
            (machine.data / name).write_text(text)
        return machine, StepsByHand(self, machine), stray

    def assert_moved_aside_whole(self, machine, stray):
        self.assertEqual(sorted(path.name for path in machine.data.iterdir()), ["projects.toml", "store.sqlite"])
        (aside,) = machine.data.parent.glob("fwd.stray*")
        self.assertRegex(aside.name, r"^fwd\.stray-\d{4}-")
        self.assertEqual({path.name: path.read_text() for path in aside.iterdir()}, stray)
        self.assertEqual(machine.standing(), {"data": "original", "fwd": "old"})

    def test_a_finish_stops_at_the_first_command_that_fails_and_goes_on_from_there_once_that_is_mended(self):
        for direction, change, standing, taken in (
            ("forward", "rename", FORWARD_EXCHANGED, "data.old"),
            ("forward", "copy", FORWARD_RENAMED, "fwd.old"),
            ("back", "rename", BACK_EXCHANGED, "data.new"),
            ("back", "link", BACK_RENAMED, "fwd.new"),
        ):
            with self.subTest(direction=direction, taken=taken):
                machine = self.machine("ankurah-0.10", standing)
                steps = StepsByHand(self, machine)
                # A link that leads nowhere: the block finds nothing under the name, and cannot give the name either.
                machine.path(taken).symlink_to(machine.home / "nowhere")
                steps.run(f"Finish `{direction}`", complains=True, fails=True)
                self.assertEqual(machine.standing(), standing)
                machine.path(taken).unlink()
                steps.finish(direction, change)

    def test_a_finish_of_a_forward_installs_no_copy_of_the_new_fwd_that_was_cut_short(self):
        machine = self.machine("ankurah-0.10", FORWARD_RENAMED)
        steps = StepsByHand(self, machine)
        cut_short = steps.stand_in("cp", 'head -c 100 "$1" > "$2"; exit 1')
        steps.run("Finish `forward`", fails=True)
        self.assertEqual(machine.standing(), FORWARD_LINKED | {"fwd.incoming": "neither build"})
        cut_short.unlink()
        steps.finish("forward", "copy")

    def test_the_names_that_a_next_run_needs_free_are_cleared_and_the_only_old_binary_is_kept(self):
        machine = self.machine("ankurah-0.10", {**NEW_PAIR, "fwd.new": "new"})
        StepsByHand(self, machine).run("Going forward again after `back`")
        self.assertEqual(machine.standing(), NEW_PAIR)

    def test_no_command_changes_a_folder_that_is_not_the_one_it_is_for(self):
        for heading, standing in (
            ("Finish `forward`", CONVERTED),
            ("Undo `forward`", CONVERTED),
            ("Finish `back`", NEW_PAIR),
            ("Move a converted folder aside", FORWARD_EXCHANGED),
            ("Move a stray new store aside", NEW_PAIR),
        ):
            with self.subTest(heading=heading):
                machine = self.machine("ankurah-0.10", standing)
                self.assertIn("nothing changed", StepsByHand(self, machine).run(heading, does="nothing"))
                self.assertEqual(machine.standing(), standing)
