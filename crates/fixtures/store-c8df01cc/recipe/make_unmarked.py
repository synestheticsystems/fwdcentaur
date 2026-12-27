"""Makes the folder `unmarked` of this fixture anew, as `make.py` beside this file makes the others and
with the same arguments.

    python3 make_unmarked.py --fwd <binary> --old-records <binary> --scratch <new folder> [--to <folder>]

The folder is one that the build made and served from its first record on. It holds nothing of an
earlier shape, so `fwd admin migrate` was never run on it and has nothing to change there."""

import sys

sys.dont_write_bytecode = True  # The fixture's folder holds what git holds and nothing else.

import account
from data_folder import DataFolder, arguments, put
from former_store import Store

LOG = "lit 16:20\ntrimmed 21:00\nput out 07:45\nlit 16:19\ntrimmed 21:10\n"

SESSION = "local_aaaaaaaa-0003-4000-8000-000000000003"
CONVERSATION = "c0000000-0004-4000-8000-000000000004"
PETREL = (SESSION, CONVERSATION, "main")
TERN = (SESSION, CONVERSATION, "a000004")


def main():
    args = arguments(__doc__)
    recipe = Recipe(args.fwd, args.old_records, args.scratch)
    try:
        recipe.steps()
        recipe.fwd.stop()
    except BaseException:
        recipe.fwd.daemon("stop")
        raise
    unmarked = recipe.kept("unmarked")
    if any(recipe.migrate_changes(unmarked, ["lighthouse"])):
        raise SystemExit("`fwd admin migrate` has something to change in the folder")
    if Store(unmarked / "store.sqlite").labelled("migrated"):
        raise SystemExit("the catalog has the component `migrated`")
    put([unmarked], args.to)
    account.write(args.to)


class Recipe(DataFolder):
    def run(self, *args: str, by=None):
        return self.fwd.run(self.lighthouse, *args, session=by)

    def task(self, title: str, *args: str) -> str:
        return self.run("task", "create", title, *args)["id"]

    def steps(self):
        self.lighthouse = self.checkout("lighthouse", "log.txt", LOG)
        self.fwd.start()
        project = self.run("init", "--handle", "mira", "--display-name", "Mira Solano")["project"]["id"]
        self.fwd.app_lists(SESSION, CONVERSATION)
        self.run("principal", "add", "petrel", "--role", "lead", by=PETREL)
        self.run("principal", "add", "tern", "--role", "implementer", by=TERN)
        lamp = self.run("scope", "create", "The lamp room", "--intention", "The lamp is lit every night.", by=PETREL)
        self.run("scope", "attach-dir", lamp["id"])

        swept = self.task("Sweep the stairs")
        self.run("task", "done", swept)
        # The task is done, and no build that hosts the folder puts such a one on hold. Nor does one write a
        # former id: that was done once, when the projects' stores were merged into one.
        self.fwd.stop()
        self.old("hold", project, swept, "Wait for the broom.")
        self.old("formerly", project, swept)
        self.fwd.start()

        self.held(self.task("Oil the lamp's gears"), "Wait for the new oil.")
        window = self.task("Mend the lamp room's window", "--what", "Two panes are cracked.", "--scope", lamp["id"])
        self.run("task", "start", window, by=TERN)
        self.held(window, "Wait for the glazier.", by=TERN)
        clock = self.task("Wind the clock", "--priority", "now", "--label", "lamp", "--after", window)
        self.held(clock, "Wait for the key.")
        self.run("task", "release", clock)

        asked = self.run("ask", "--to", "@mira", "--about", window, "Which side does the wind come from?", by=TERN)
        self.run("reply", asked["id"], "The west.")
        self.run("message", "resolve", asked["id"])
        self.run("message", "unresolve", asked["id"])
        self.run("comment", clock, "@tern, the key hangs by the door.")
        self.run("comment", "--path", "log.txt", "--lines", "2-3", "It burned eleven hours.")

        panes = self.run("decision", "create", "Panes are of thick glass", "--decision", "Thick glass.")["id"]
        self.run("cite", window, panes)
        wanted = ("The lamp is seen from the reef", "--words", "A boat off the reef sees the lamp in any weather.")
        self.run("intention", "create", *wanted, "--said-by", "mira", by=PETREL)
        self.fwd.settle()

    def held(self, task: str, reason: str, by=None):
        self.run("task", "hold", task, "--reason", reason, by=by)


if __name__ == "__main__":
    main()
