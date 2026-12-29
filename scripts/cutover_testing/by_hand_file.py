"""What cutover-ankurah-0.10-by-hand.md says, read from it by its headings, its links and its tables."""

import re

from cutover_testing.machine import SCRIPT

BY_HAND = SCRIPT.with_name("cutover-ankurah-0.10-by-hand.md")
# By the change of state before which a run was cut off, what the row that is for it begins with. The change
# before that one is then the last that was made, so it can be the row of the step before.
ROWS_OF_THE_KILLS = {
    "forward": {
        "backup": "steps 0 to 4", "conversion": "step 5", "exchange": "step 5", "rename": "step 6", "copy": "step 7",
        "link": "step 7", "install": "step 7", "start": "the end of step 7", "answer": "the end of step 7",
    },
    "back": {
        "exchange": "steps 0 to 3", "rename": "step 6", "link": "step 7", "install": "step 7",
        "start": "steps 8 to 10", "answer": "steps 8 to 10",
    },
}
# The undo has one row, the last, with a sentence for each state it can leave. By the change of the undo before
# which it was cut off, or its end, what the sentence that is for it begins with.
SENTENCES_ON_THE_UNDO = {
    "forward": {
        "install": "With the new `$fwd`", "rename": "with the old one", "exchange": "with the old one", "end": "After the last",
    },
    "back": {
        "link": "Until its last step", "install": "Until its last step", "rename": "Until its last step",
        "exchange": "Until its last step", "end": "After it",
    },
}


def below(heading):
    """The text of the file's section `heading`, up to the next heading."""
    return re.search(rf"^##+ {re.escape(heading)}\n(.*?)(?=^##+ |\Z)", BY_HAND.read_text(), re.MULTILINE | re.DOTALL)[1]


def commands(heading):
    """The first shell block below `heading`."""
    return re.search(rf"^##+ {re.escape(heading)}\n.*?^```sh\n(.*?)^```$", BY_HAND.read_text(), re.MULTILINE | re.DOTALL)[1]


def headings():
    """Each heading of the file, by the place that a link to it names."""
    found = re.findall(r"^##+ (.*)$", BY_HAND.read_text(), re.MULTILINE)
    return {re.sub(r"[^a-z0-9 -]", "", heading.lower()).replace(" ", "-"): heading for heading in found}


def places_linked(text):
    return re.findall(r"\]\(#(.*?)\)", text)


def table(heading):
    """The rows of the table below `heading`, each as its cells."""
    _, _, *rows = [line for line in below(heading).splitlines() if line.startswith("| ")]
    return [tuple(row.strip("| ").split(" | ")) for row in rows]


def rows_of_the_runs_undone():
    """The table by which a person finds what to do after a run that undid itself: of each row what the run
    says, which run can say it (`forward`, or `either`), and what is done."""
    return table("When a run undid itself")


def told_after_a_run_undone():
    """What a person is to do after any run that undid itself, which stands above the table of such runs."""
    return " ".join(below("When a run undid itself").partition("| It says |")[0].split())


def told_after_a_kill(direction, change, in_the_undo):
    """What a person is to do after a run in `direction`, or its undo, was cut off before a change, or as it went on
    after its last one: what the row for it says, and what the row says to which that one sends on. The last change of
    a run is `answer`, whose row is the same on either side; that of an undo is followed by its `end`."""
    rows = table(f"A kill during `{direction}`")
    if in_the_undo:
        _, left_behind, done = rows[-1]
        words = SENTENCES_ON_THE_UNDO[direction][change]
        (sentence,) = [part for part in re.split(r"(?<=[.;]) ", f"{left_behind} {done}") if part.startswith(words)]
        told = sentence if sentence in done else f"{sentence} {done}"
    else:
        told = done_in_the_row(rows, ROWS_OF_THE_KILLS[direction][change])
    sent_on = re.search(r"the row above|steps? \d", told)
    if sent_on is None:
        return told
    return f"{told} {rows[-2][2] if sent_on[0] == 'the row above' else done_in_the_row(rows, sent_on[0])}"


def done_in_the_row(rows, words):
    (done,) = [done for killed_during, _, done in rows if killed_during.startswith(words)]
    return done
