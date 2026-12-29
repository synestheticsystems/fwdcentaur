"""Stands in for a hop's tool, which makes the incoming data folder from the old one.

It writes what it was called with, and whether cutover.py held both daemon locks then, into the
folder STAND_IN_RECORD names. The tool of a judged hop also has the folder judged, and leaves its
report and a signpost at the old store's name. STAND_IN_CONVERTER names what else it does: `fails`;
`warns`, a line on its error stream though it ends well; `edits-the-index`, a write beside the
stores while it works, for which the tool of a judged hop refuses the folder, and
`edits-the-index-at-its-end`, one after its last look; `works`, which goes on until it is told to
end or until STAND_IN_RECORD holds `finish`; and `never-ends`, which ignores that it is told to end.
Either says so on its error stream first, and while a judged one works it has what only it can clear away: a copy of the old folder with a daemon
of the old build on it, what it is making, and the judge."""

import fcntl
import json
import os
import shutil
import signal
import subprocess
import sys
import time
from pathlib import Path

OLD_STORE, NEW_BUILD, NEW_STORE = "unnamed", "unnamed", "unnamed"  # the scratch machine writes in what this copy is
DATABASE = b"SQLite format 3\0"
SIGNPOST = "fwd store: store-0.10.sqlite\nThis folder holds a store that a build from before Ankurah 0.10 cannot read.\n"


def main():
    if sys.argv[1:] == ["--version"]:
        return
    given = dict(zip(sys.argv[1::2], map(Path, sys.argv[2::2])))
    record, does = Path(os.environ["STAND_IN_RECORD"]), os.environ.get("STAND_IN_CONVERTER")
    judged = "--judge" in given
    locks_held = all(is_held(Path(os.environ["STAND_IN_RUNTIME"], name)) for name in ("daemon.bootstrap.lock", "daemon.lock"))
    (record / "called.json").write_text(json.dumps({"arguments": sys.argv[1:], "locks held": locks_held}))
    if does == "fails":
        sys.exit("this conversion is made to fail,\nfor a reason that has a line of its own")
    if does == "warns":
        print("a copy of the store is left behind", file=sys.stderr)
    index = given["--from"] / "projects.toml"
    index_before = index.read_bytes()
    if does == "edits-the-index":
        edit(index)
    if judged:
        given["--report"].mkdir(mode=0o700)
    staging = given["--to"].with_name(f"{given['--to'].name}.partial-{os.getpid()}")
    staging.mkdir(mode=0o700)
    if does in ("works", "never-ends"):
        work(given, staging, record, judged, ends_when_told=does == "works")
    make(given["--from"], staging, signpost=judged)
    if judged:
        subprocess.run(judging(given, staging), check=True)
        verdict = json.loads((given["--report"] / "judge/verdict.json").read_text())
        if not verdict["passed"]:
            sys.exit("the judge refused the folder")
        shutil.copyfile(staging / NEW_STORE, given["--report"] / NEW_STORE)
        if index.read_bytes() != index_before:
            shutil.rmtree(staging)
            sys.exit(f"error: {given['--from']} is not converted: {index} is not as it was when the run began: something writes into the folder")
    print(f"converted {given['--from']}", flush=True)
    staging.rename(given["--to"])
    if does == "edits-the-index-at-its-end":
        edit(index)


def edit(index):
    with open(index, "a") as file:
        file.write("# edited\n")


def is_held(path):
    with open(path, "a") as file:
        try:
            fcntl.flock(file, fcntl.LOCK_EX | fcntl.LOCK_NB)
            return False
        except BlockingIOError:
            return True


def judging(given, staging):
    definitions = given["--report"] / "definitions.tsv"
    definitions.write_text("old_id\tkind\tlabel\tname\tnew_id\troad\n")
    return [given["--judge"], "--old", given["--from"], "--new", staging, "--definitions", definitions, "--report", given["--report"] / "judge"]


def make(old, new, signpost):
    shutil.copytree(old, new, dirs_exist_ok=True)
    store = json.loads((old / OLD_STORE).read_bytes()[len(DATABASE):])
    if signpost:
        (new / OLD_STORE).write_text(SIGNPOST)
    else:
        (new / OLD_STORE).unlink()
    (new / NEW_STORE).write_bytes(DATABASE + json.dumps(store | {"build": NEW_BUILD}).encode())


def work(given, staging, record, judged, ends_when_told):
    print("this conversion takes its time", file=sys.stderr)
    children, check = [], given["--to"].with_name(f"{given['--to'].name}.check-{os.getpid()}")
    if judged:
        shutil.copytree(given["--from"], check / "data")
        (check / "run").mkdir()
        daemon_env = {"FWD_DATA_DIR": str(check / "data"), "FWD_RUNTIME_DIR": str(check / "run")}
        subprocess.run([given["--old-fwd"], "daemon", "start"], env=daemon_env, check=True)
        children.append(json.loads((check / "run/daemon.ws").read_text())["pid"])
        # In a session of its own, as the converter starts each program: what kills the tool does not reach it.
        judge = subprocess.Popen(judging(given, staging), env=os.environ | {"STAND_IN_JUDGE": "works"}, start_new_session=True)
        children.append(judge.pid)

        def clean_up_and_end(*_):
            time.sleep(1)  # what kills it instead of waiting finds all of this still there
            judge.terminate()
            judge.wait()
            subprocess.run([given["--old-fwd"], "daemon", "stop"], env=daemon_env, check=True)
            shutil.rmtree(check)
            shutil.rmtree(staging)
            sys.exit("the run was asked to end before it was done")

        signal.signal(signal.SIGTERM, clean_up_and_end if ends_when_told else signal.SIG_IGN)
    (record / "at-work.tmp").write_text(json.dumps({"pid": os.getpid(), "children": children}))
    (record / "at-work.tmp").rename(record / "at-work.json")
    while not (record / "finish").exists():
        if not record.exists():  # a scratch machine that is gone needs no conversion
            sys.exit(1)
        time.sleep(0.05)
    if judged:
        judge.terminate()
        judge.wait()
        subprocess.run([given["--old-fwd"], "daemon", "stop"], env=daemon_env, check=True)
        shutil.rmtree(check)


main()
