"""The hop's tool, which makes the incoming folder."""

import os
import signal
import subprocess
import tempfile
import time

from cutover_run.system import signals
from cutover_run.words import Failure, say


def convert(machine, hop, converter, converted, judge, report):
    say(f"converting {machine.data} into {converted}")
    command = [str(converter), "--from", str(machine.data), "--to", str(converted)]
    if hop.judged:
        command += ["--old-fwd", str(machine.installed), "--judge", str(judge), "--report", str(report)]
    status, errors = run_tool(command, hop)
    if status > 0:
        raise Failure(f"the conversion failed: {errors.strip() or 'a store was refused'}")
    for line in errors.splitlines():
        say(f"the hop's tool said on its error stream: {line}")
    if status < 0:  # by a signal that this script did not send: no refusal
        raise Failure(f"the conversion was cut off by {signal.Signals(-status).name}, {which_killed_the_tool(hop)}")


def run_tool(command, hop):
    """Runs the hop's tool to its end, prints its output, and gives back its status and its errors.

    A signal must not kill the tool outright, as it does the other programs this script runs: the
    tool can have a copy of the database, with a daemon on it, that nothing else removes. So the tool
    runs in a session of its own, where a Ctrl-C or a closed terminal reaches this script alone, and
    this script asks it to end and waits. It prints to files and not to pipes, so that it goes on
    undisturbed when this script is killed, and so that a program it leaves running cannot keep this
    script waiting."""
    with signals.uninterrupted(), tempfile.TemporaryFile() as output, tempfile.TemporaryFile() as errors:
        tool = subprocess.Popen(
            command, stdin=subprocess.DEVNULL, stdout=output, stderr=errors, start_new_session=True,
            preexec_fn=signals.unblock_stopping_signals,
        )
        stopped = again = None
        while tool.poll() is None:
            received = signals.take_received_signals()
            if received and stopped is None:
                stopped = f"received {received}"
                tool.terminate()
                say(f"{stopped}: asked the hop's tool (pid {tool.pid}) to end, and waiting until it has cleaned up; another signal kills it")
            elif received:
                again = received
                os.killpg(tool.pid, signal.SIGKILL)
                tool.wait()
            time.sleep(0.1)
        output.seek(0)
        for line in output.read().decode(errors="replace").splitlines():
            say(line)
        if stopped is not None:
            # A tool that another killed while it cleaned up leaves the same as one that the second signal killed. One that
            # ended by the first signal itself, as those of the two earlier hops do, had nothing to clean up.
            if tool.returncode == -signal.SIGKILL:
                killed_by = f"and then {again}" if again else "and another sent the tool a SIGKILL"
                stopped += f" {killed_by}, {which_killed_the_tool(hop)}"
            raise Failure(stopped)
        errors.seek(0)
        return tool.returncode, errors.read().decode(errors="replace")


def which_killed_the_tool(hop):
    """What a person is told of a signal that gave the tool no time to clean up."""
    return (
        "which killed the hop's tool: beside the data folder it can have left what it was making and a copy of the data "
        f"folder, and at work a daemon on that copy and the judge; to end and remove them, {hop.finishing_by_hand()}"
    )
