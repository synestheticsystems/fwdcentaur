"""The signals that ask a run to stop: when they are held back, and what the first one does."""

import signal
from contextlib import contextmanager

from cutover_run.words import Failure

STOPPING = {signal.SIGINT, signal.SIGTERM, signal.SIGHUP}


@contextmanager
def uninterrupted():
    """Holds SIGINT, SIGTERM and SIGHUP back while one change and the flag that records it are
    made; they are delivered, and raise, right after."""
    signal.pthread_sigmask(signal.SIG_BLOCK, STOPPING)
    try:
        yield
    finally:
        signal.pthread_sigmask(signal.SIG_UNBLOCK, STOPPING)


def hold_signals_back():
    """From here to the end of the run, so that a signal neither cuts short what is left to do nor has a
    run that is done end as one that changed nothing."""
    signal.pthread_sigmask(signal.SIG_BLOCK, STOPPING)


def stop_by_signal(signum, _frame):
    """Ends the run at the first signal. The next ones do nothing, one that came together with the
    first among them: raised in turn, it would cut short the undo that the first set off."""
    for stopping in STOPPING:
        signal.signal(stopping, signal.SIG_IGN)
    raise Failure(f"received {signal.Signals(signum).name}")


def take_received_signals():
    """The names of the stopping signals that came while they are held back, or None, taken so that
    they are not delivered later. Those that came together count as one request to stop: a terminal
    that closes can send several."""
    received = [signal.Signals(signal.sigwait({pending})).name for pending in signal.sigpending() & STOPPING]
    return " and ".join(sorted(received)) or None


def unblock_stopping_signals():
    """Runs in each child before it executes. A child inherits the signals this script holds back
    at that moment, and keeps them held back for its whole life: the daemon it starts would then
    ignore a plain `kill`, and its own shutdown on SIGTERM would never run."""
    signal.pthread_sigmask(signal.SIG_UNBLOCK, STOPPING)
