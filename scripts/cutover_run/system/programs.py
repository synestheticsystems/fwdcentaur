"""Programs that a run calls, each with a limit, and the processes of the machine."""

import os
import re
import subprocess
import time

from cutover_run.system import signals
from cutover_run.words import Failure, say

READ_LIMIT = 300  # seconds a call that only reads has to answer, which `fwd graph --all` can need on a large project
READ_TRIES = 3
ROOT = "/"  # where every call of fwd runs, which looks up the project of its folder and fails where it cannot


class NoAnswer(Failure):
    """A program did not end well in the time it had. What it printed is no answer then: a command of
    fwd can hang as it ends, after it printed, with its work half done."""


def runs(binary):
    try:
        return answer_to(lambda: run([str(binary), "--version"], READ_LIMIT)).returncode == 0
    except (NoAnswer, OSError):
        return False


def answer_to(read):
    """What `read` gives, a call that changes nothing and so is made again where it gave no answer,
    READ_TRIES times in all."""
    for made in range(1, READ_TRIES + 1):
        try:
            return read()
        except NoAnswer as error:
            say(f"{error} (try {made} of {READ_TRIES})")
            failure = error
    raise failure


def run(args, limit, **kwargs):
    """Runs a program to its end, which it has `limit` seconds to come to."""
    try:
        return subprocess.run(args, cwd=ROOT, capture_output=True, text=True, timeout=limit, preexec_fn=signals.unblock_stopping_signals, **kwargs)
    except subprocess.TimeoutExpired:
        raise NoAnswer(f"`{' '.join(args)}` had not ended after {limit:g} s, and was killed") from None


def processes():
    """The command line of every process on this machine, by its process id. `ps` writes a line break
    inside one as an escape, so each has one line."""
    listing = ["ps", "-axww", "-o", "pid=,command="]

    def listed():
        done = run(listing, READ_LIMIT, errors="replace")
        if done.returncode != 0:
            raise NoAnswer(f"`{' '.join(listing)}` failed: {on_one_line(done.stderr)}")
        return done.stdout

    return {int(pid): command for pid, command in re.findall(r"^ *(\d+) (.*)$", answer_to(listed), re.MULTILINE)}


def came_true(holds, seconds):
    """Waits until `holds` does, for `seconds` at most; whether it did."""
    deadline = time.monotonic() + seconds
    while not holds():
        if time.monotonic() >= deadline:
            return False
        time.sleep(0.1)
    return True


def exists(pid):
    """Whether a process of this person's has the id: one of another's took it over from one that ended."""
    try:
        os.kill(pid, 0)
        return True
    except (ProcessLookupError, PermissionError):
        return False


def on_one_line(text):
    """All that a program printed, as one line. fwd gives the cause of an error on the lines below it, and what was
    being done on the first, which alone does not say what is to be mended."""
    return "; ".join(line.strip() for line in text.splitlines() if line.strip()).replace(":; ", ": ")
