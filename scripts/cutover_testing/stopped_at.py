"""Runs cutover.py and stops it at a named change of state, as `stopped_at.py <cutover.py> <plan>
<cutover.py's arguments>`. The plan is JSON: `stops`, a list of {change, side, call, by}, where `call`
counts how often this run has come to that change (an undo comes to it a second time), and `by` is
`failure`, `surprise` (an error of a sort that no change of state is known to fail with) or a signal's
name, SIGSTOP to have it stand still; and `limits`, the seconds that the limits of those names (LIMITS)
have in this run, which begin once each program has started before. Every change is the real one, made
between the two sides."""

import importlib.util
import json
import os
import signal
import subprocess
import sys

path, plan = sys.argv[1], json.loads(sys.argv[2])
spec = importlib.util.spec_from_file_location("cutover", path)
cutover = importlib.util.module_from_spec(spec)
spec.loader.exec_module(cutover)  # which also has Python find the modules beside it
from cutover_run import machine
from cutover_run.steps import directions, tool
from cutover_run.system import folders, locks, programs, signals

CHANGES = {
    "stop": (machine.Machine, "stop_daemon"),
    "backup": (directions, "back_up"),
    "conversion": (tool, "convert"),
    "sync": (folders, "sync"),
    "exchange": (folders, "swap"),
    "rename": (os, "rename"),
    "copy": (folders, "copy_to_a_free_name"),
    "link": (os, "link"),
    "install": (os, "replace"),
    "start": (machine.Machine, "start_daemon"),
    "answer": (machine.Machine, "await_answer"),
    "release": (locks.Lock, "release"),
    "letting go": (locks, "let_go"),
    "holding back of signals": (signals, "hold_signals_back"),
}
# The limits that a test can have shorter, by the module that reads each.
LIMITS = {"READ_LIMIT": programs, "BACKUP_LIMIT": directions, "ASK_AGAIN": machine, "LOCK_WAIT": locks}


def stopping(change, make):
    calls = 0

    def stop(side):
        for planned in plan["stops"]:
            if (planned["change"], planned["side"], planned["call"]) == (change, side, calls):
                if planned["by"] == "failure":
                    raise OSError(f"made to fail {side} the {change}")
                if planned["by"] == "surprise":
                    raise LookupError(f"made to fail {side} the {change}")
                os.kill(os.getpid(), signal.Signals[planned["by"]])

    def made(*args, **kwargs):
        nonlocal calls
        calls += 1
        stop("before")
        result = make(*args, **kwargs)
        stop("after")
        return result

    return made


def after_a_first_start(run):
    """macOS looks a program file over as it first starts, which can take it longer than a limit that a test
    has made short, and a start that is killed for that is looked over anew. So each file is started once for
    nothing before a call of it has a limit."""
    started = set()

    def limited(args, limit, **kwargs):
        if os.path.isabs(args[0]) and os.path.exists(args[0]):
            file = os.stat(args[0])
            if (file.st_dev, file.st_ino) not in started:
                started.add((file.st_dev, file.st_ino))
                subprocess.run([args[0], "--version"], cwd=programs.ROOT, env=os.environ | {"STAND_IN_FAULTS": ""}, capture_output=True)
        return run(args, limit, **kwargs)

    return limited


for change, (owner, name) in CHANGES.items():
    setattr(owner, name, stopping(change, getattr(owner, name)))
if plan["limits"]:
    programs.run = after_a_first_start(programs.run)
for limit, seconds in plan["limits"].items():
    getattr(LIMITS[limit], limit)  # one that the module has
    setattr(LIMITS[limit], limit, seconds)
sys.argv = [path, *sys.argv[3:]]
cutover.main()
