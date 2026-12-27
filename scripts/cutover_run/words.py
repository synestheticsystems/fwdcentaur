"""What a run says to a person, and the failure that ends it with such words."""

import time


class Failure(Exception):
    pass


def in_words(error):
    """What an error says to a person. One that Python raises where an answer is not what this script
    reads, such as a key that is missing, is told with its sort: its own words can be that key alone."""
    return str(error) if isinstance(error, (Failure, OSError)) else f"{type(error).__name__}: {error}"


def say(line):
    """Prints a line of progress, and never raises: an output that closed or filled must not stop
    the undo."""
    now = time.time()
    try:
        print(f"[{time.strftime('%H:%M:%S', time.localtime(now))}.{int(now % 1 * 1000):03d}] {line}", flush=True)
    except (OSError, ValueError):
        pass
