"""The hops, each with what it has of its own."""

from dataclasses import dataclass
from pathlib import Path


@dataclass(frozen=True)
class Hop:
    """What one hop has of its own, so that no step asks which hop it is."""

    name: str  # what --hop calls it
    old: str  # the name the old layout's folder and binary rest under
    new: str  # the name the new layout's folder and binary rest under
    by_hand: str  # where a person reads how to finish or undo a switch that this script could not
    judged: bool = False  # its tool has the folder it made judged: it takes --old-fwd, --judge and --report too

    def finishing_by_hand(self):
        return f"{self.by_hand}; in this hop the old folder and binary rest under the name {self.old}, the new ones under {self.new}"

    def looking_first(self, met):
        """A name that is taken or missing before a run is most often what an earlier run left, and until
        a person has looked no name tells which folder is the original."""
        return (
            f"{met}. A run that was cut off, or that ended after the switch, can have left the names so, and any of these folders "
            f"can be the original data: move nothing before you have looked into each; {self.finishing_by_hand()}"
        )


# The steps of the two hops of November 2026 are in no later tree. Their first row removes by a glob
# that also matches the original folder, in the state a kill between two renames leaves.
NOVEMBERS_STEPS = (
    "read how in fwd's source at commit bf9443ec, crates/fwd-store-convert/README.md, \"Switching a machine over\", and "
    "before any `rm` there see which folder holds the original, whatever its name"
)
SCRIPT = Path(__file__).resolve().parent.with_name("cutover.py")
HOPS = {
    hop.name: hop
    for hop in (
        Hop("ankurah-main", "f8e85d2", "5d8a000b", NOVEMBERS_STEPS),
        Hop("one-store", "per-project", "one-store", NOVEMBERS_STEPS),
        Hop(
            "ankurah-0.10", "c8df01cc", "ankurah-0.10", f"read how in {SCRIPT.with_name('cutover-ankurah-0.10-by-hand.md')}",
            judged=True,
        ),
    )
}
