"""What stands on a scratch machine at each change of state of a run of cutover.py."""

# What stands under each name (ScratchMachine.standing) before and after each change of state, in the
# order in which a run comes to them.
BEFORE_FORWARD = {"data": "original", "fwd": "old"}
CONVERTED = {"data": "original", "data.new": "converted", "fwd": "old"}
FORWARD_EXCHANGED = {"data": "converted", "data.new": "original", "fwd": "old"}
FORWARD_RENAMED = {"data": "converted", "data.old": "original", "fwd": "old"}
FORWARD_COPIED = {**FORWARD_RENAMED, "fwd.incoming": "new"}
FORWARD_LINKED = {**FORWARD_COPIED, "fwd.old": "old"}
NEW_PAIR = {"data": "converted", "data.old": "original", "fwd": "new", "fwd.old": "old"}
FORWARD = [
    ("backup", BEFORE_FORWARD, BEFORE_FORWARD),
    ("conversion", BEFORE_FORWARD, CONVERTED),
    ("exchange", CONVERTED, FORWARD_EXCHANGED),
    ("rename", FORWARD_EXCHANGED, FORWARD_RENAMED),
    ("copy", FORWARD_RENAMED, FORWARD_COPIED),
    ("link", FORWARD_COPIED, FORWARD_LINKED),
    ("install", FORWARD_LINKED, NEW_PAIR),
    ("start", NEW_PAIR, NEW_PAIR),
    ("answer", NEW_PAIR, NEW_PAIR),
]
UNDO_OF_FORWARD = [
    ("install", NEW_PAIR, FORWARD_RENAMED),
    ("rename", FORWARD_RENAMED, FORWARD_EXCHANGED),
    ("exchange", FORWARD_EXCHANGED, CONVERTED),
]
BACK_EXCHANGED = {"data": "original", "data.old": "converted", "fwd": "new", "fwd.old": "old"}
BACK_RENAMED = {"data": "original", "data.new": "converted", "fwd": "new", "fwd.old": "old"}
BACK_LINKED = {**BACK_RENAMED, "fwd.new": "new"}
OLD_PAIR = {"data": "original", "data.new": "converted", "fwd": "old", "fwd.new": "new"}
BACK = [
    ("exchange", NEW_PAIR, BACK_EXCHANGED),
    ("rename", BACK_EXCHANGED, BACK_RENAMED),
    ("link", BACK_RENAMED, BACK_LINKED),
    ("install", BACK_LINKED, OLD_PAIR),
    ("start", OLD_PAIR, OLD_PAIR),
    ("answer", OLD_PAIR, OLD_PAIR),
]
UNDO_OF_BACK = [
    ("link", OLD_PAIR, {**OLD_PAIR, "fwd.old": "old"}),
    ("install", {**OLD_PAIR, "fwd.old": "old"}, BACK_RENAMED),
    ("rename", BACK_RENAMED, BACK_EXCHANGED),
    ("exchange", BACK_EXCHANGED, NEW_PAIR),
]
DIRECTIONS = {"forward": (BEFORE_FORWARD, FORWARD, UNDO_OF_FORWARD, "new"), "back": (NEW_PAIR, BACK, UNDO_OF_BACK, "old")}
