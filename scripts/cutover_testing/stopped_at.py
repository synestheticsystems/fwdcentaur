"""Runs cutover.py and stops it at a named change of state, as `stopped_at.py <cutover.py> <plan>
<cutover.py's arguments>`. The plan is JSON: `stops`, a list of {change, side, call, by}, where `call`
counts how often this run has come to that change (an undo comes to it a second time), and `by` is
`failure`, `surprise` (an error of a sort that no change of state is known to fail with) or a signal's
name; and `limits`, the seconds that cutover.py's constants of those names have in this run. Every
change is the real one, made between the two sides."""

import importlib.util
import json
import os
import shutil
import signal
import sys

path, plan = sys.argv[1], json.loads(sys.argv[2])
spec = importlib.util.spec_from_file_location("cutover", path)
cutover = sys.modules["cutover"] = importlib.util.module_from_spec(spec)
spec.loader.exec_module(cutover)
CHANGES = {
    "backup": (cutover, "back_up"),
    "conversion": (cutover, "convert"),
    "exchange": (cutover, "swap"),
    "rename": (os, "rename"),
    "copy": (shutil, "copy2"),
    "link": (os, "link"),
    "install": (os, "replace"),
    "start": (cutover.Machine, "start_daemon"),
    "answer": (cutover.Machine, "await_answer"),
    "release": (cutover.Lock, "release"),
    "holding back of signals": (cutover, "hold_signals_back"),
}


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
    getattr(cutover, limit)  # one that cutover.py has
    setattr(cutover, limit, seconds)
sys.argv = [path, *sys.argv[3:]]
cutover.main()
