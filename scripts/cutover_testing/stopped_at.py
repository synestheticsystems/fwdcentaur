"""Runs cutover.py and stops it at a named change of state, as `stopped_at.py <cutover.py> <plan>
<cutover.py's arguments>`. The plan is JSON: `stops`, a list of {change, side, call, by}, where `call`
counts how often this run has come to that change (an undo comes to it a second time), and `by` is
`failure`, `surprise` (an error of a sort that no change of state is known to fail with) or a signal's
name, SIGSTOP to have it stand still; and `limits`, the seconds that the limits of those names (LIMITS)
have in this run. Every change is the real one, made between the two sides."""

import importlib.util
import json
import os
import signal
import sys

path, plan = sys.argv[1], json.loads(sys.argv[2])
spec = importlib.util.spec_from_file_location("cutover", path)
cutover = importlib.util.module_from_spec(spec)
spec.loader.exec_module(cutover)  # which also has Python find the modules beside it
from cutover_run import machine
from cutover_run.steps import directions, tool
from cutover_run.system import folders, locks, programs, signals

CHANGES = {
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


for change, (owner, name) in CHANGES.items():
    setattr(owner, name, stopping(change, getattr(owner, name)))
for limit, seconds in plan["limits"].items():
    getattr(LIMITS[limit], limit)  # one that the module has
    setattr(LIMITS[limit], limit, seconds)
sys.argv = [path, *sys.argv[3:]]
cutover.main()
