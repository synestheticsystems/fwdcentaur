"""Makes the two data folders of this fixture anew, with the build of fwd that the README beside them
names and with `old_records.rs`, built in that build's tree as the README says.

    python3 make.py --fwd <binary> --old-records <binary> --scratch <new folder> [--to <folder>]

It runs on macOS, where fwd reads the desktop app's records of its sessions. It works in the scratch
folder alone, checks there on copies that the build hosts both folders and what `fwd admin migrate`
says of each, and then puts both into `--to`, this fixture's own folder unless it is given, with the
account of what they hold. The ids and the times are new at every run. Every name and word is made
up."""

import argparse
import shutil
import subprocess
import sys
from pathlib import Path

sys.dont_write_bytecode = True  # The fixture's folder holds what git holds and nothing else.

import account
from fwd_build import Fwd

HARBOR_TIDES = "north pier\nhigh 04:10\nlow 10:25\nhigh 16:40\nlow 22:55\nsouth pier\nhigh 04:30\nlow 10:50\n"
ORCHARD_ROWS = "row 1 pears\nrow 2 plums\nrow 3 quinces\nrow 4 medlars\nrow 5 apples\n"

# The two sessions the agents run in, as the desktop app names one, and their conversations.
FIRST_SESSION = "local_aaaaaaaa-0001-4000-8000-000000000001"
SECOND_SESSION = "local_aaaaaaaa-0002-4000-8000-000000000002"
FIRST_CONVERSATION = "c0000000-0001-4000-8000-000000000001"
EARLIER_CONVERSATION = "c0000000-0002-4000-8000-000000000002"
LATER_CONVERSATION = "c0000000-0003-4000-8000-000000000003"

# The agents that act through the command: the session of each, its conversation, its id there.
OTTER = (FIRST_SESSION, FIRST_CONVERSATION, "main")
TEAL = (FIRST_SESSION, FIRST_CONVERSATION, "a000001")
DUNNOCK = (FIRST_SESSION, FIRST_CONVERSATION, "a000002")
REDSHANK = (FIRST_SESSION, FIRST_CONVERSATION, "a000003")
CURLEW = (SECOND_SESSION, LATER_CONVERSATION, "main")

# Where the checkouts of the two projects stood, as the folders say it.
NEUTRAL = "/work"


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--fwd", type=Path, required=True)
    parser.add_argument("--old-records", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    parser.add_argument("--to", type=Path, default=Path(__file__).resolve().parent.parent)
    args = parser.parse_args()
    args.scratch.mkdir(parents=True)
    recipe = Recipe(args.fwd.resolve(), args.old_records.resolve(), args.scratch.resolve())
    try:
        recipe.before_the_migration()
        recipe.fwd.stop()
        unmigrated = recipe.kept("unmigrated")
        recipe.the_migration_and_after()
        recipe.fwd.stop()
    except BaseException:
        recipe.fwd.daemon("stop")
        raise
    recipe.old("last")
    migrated = recipe.kept("migrated")
    recipe.check(migrated, unmigrated)
    for folder in (migrated, unmigrated):
        there = args.to / folder.name
        if there.exists():
            shutil.rmtree(there)
        shutil.copytree(folder, there)
    account.write(args.to)


class Recipe:
    def __init__(self, fwd: Path, old_records: Path, scratch: Path):
        self.scratch, self.old_records = scratch, old_records
        self.fwd = Fwd(fwd, scratch, scratch / "data")
        self.harbor = self.checkout("harbor", "tides.txt", HARBOR_TIDES)
        self.orchard = self.checkout("orchard", "rows.txt", ORCHARD_ROWS)

    def checkout(self, name: str, file: str, text: str) -> Path:
        """A repository of one commit, whose author is made up."""
        root = self.scratch / name
        root.mkdir()
        who = {"NAME": "Mira Solano", "EMAIL": "mira@example.com", "DATE": "2026-01-05T09:00:00Z"}
        env = self.fwd.environment()
        env |= {f"GIT_{role}_{key}": value for role in ("AUTHOR", "COMMITTER") for key, value in who.items()}
        git = lambda *args: subprocess.run(["git", *args], cwd=root, env=env, check=True)
        git("init", "-q", "-b", "main")
        git("remote", "add", "origin", f"git@example.com:tidewater/{name}.git")
        (root / file).write_text(text)
        git("add", file)
        git("commit", "-q", "-m", f"Write {file}")
        return root

    def old(self, step: str):
        """Runs `old_records.rs` on the data folder, which no daemon serves then."""
        env = self.fwd.environment()
        subprocess.run([str(self.old_records), step, str(self.fwd.data)], env=env, check=True)

    def in_harbor(self, *args: str, by=None):
        return self.fwd.run(self.harbor, *args, session=by)

    def in_orchard(self, *args: str, by=None):
        return self.fwd.run(self.orchard, *args, session=by)

    def task(self, title: str, *args: str) -> str:
        return self.in_harbor("task", "create", title, *args)["id"]

    def held(self, title: str, *reasons: str) -> str:
        """An open task of harbor's that was put on hold for each of `reasons` in turn."""
        task = self.task(title)
        for reason in reasons:
            self.in_harbor("task", "hold", task, "--reason", reason)
        return task

    def before_the_migration(self):
        self.old("before")
        self.fwd.start()
        self.in_harbor("init", "--handle", "mira", "--display-name", "Mira Solano")
        self.in_orchard("init")
        self.first = next(t["id"] for t in self.in_harbor("task", "list") if t["title"].startswith("Chart the tides"))
        self.agents_and_scopes()
        self.tasks()
        self.holds()
        self.messages_and_steps()
        self.decisions()
        self.intentions()
        self.code_and_a_move()
        self.fwd.settle()

    def agents_and_scopes(self):
        self.fwd.app_lists(FIRST_SESSION, FIRST_CONVERSATION)
        self.in_harbor("principal", "add", "otter", "--role", "lead", by=OTTER)
        self.in_harbor("principal", "add", "teal", "--role", "implementer", by=TEAL)
        boards = self.in_harbor("scope", "create", "Pier boards", "--intention", "A board on every pier.", by=OTTER)
        log = self.in_harbor("scope", "create", "The tide log", "--branch", "log", by=OTTER)
        self.boards, self.log = boards["id"], log["id"]
        self.in_harbor("scope", "rename", self.log, "The tide log, kept daily")
        self.in_harbor("scope", "branches", self.log, "--add", "log-winter")
        self.in_harbor("scope", "intention", self.boards, "--append", "Each is read from a boat.")
        # A triage agent that serves two scopes.
        self.in_harbor("principal", "add", "redshank", "--role", "triage", "--scope", self.boards, by=REDSHANK)
        self.in_harbor("principal", "scope", "add", self.log, by=REDSHANK)
        self.in_harbor("scope", "attach-dir", self.boards)

    def tasks(self):
        self.bare = self.task("Sweep the pier")
        # Every field set, and set again over several events.
        full = self.in_harbor(
            "task", "create", "Draw the board for the north pier",
            "--what", "A board of oak, a metre wide.",
            "--why", f"The table of [[{self.first}]] has nowhere to hang.",
            "--done-when", "It hangs by the ladder.",
            "--label", "design,pier", "--priority", "now", "--not-before", "2027-03-01T09:00:00Z",
            "--under", self.first, "--after", self.bare, "--needs-review", "--scope", self.boards,
            by=OTTER,
        )  # fmt: skip
        self.full = full["id"]
        self.in_harbor("task", "amend", self.full, "--title", "Draw and hang the north pier's board")
        self.in_harbor("task", "amend", self.full, "--what", "A board of larch, a metre wide.", "--priority", "later")
        self.in_harbor("task", "amend", self.full, "--why-append", "A paper one would not last.", "--clear-not-before")
        self.in_harbor("task", "amend", self.full, "--done-when", "It hangs by the ladder, at eye height.")
        self.in_harbor("task", "amend", self.full, "--label", "larch", "--unlabel", "design")
        self.in_harbor("task", "assign", self.full, "teal")
        self.in_harbor("task", "start", self.full, by=TEAL)
        self.in_harbor("task", "submit", self.full, "--evidence", "It is drawn.", by=TEAL)
        self.in_harbor("task", "return", self.full, "--reason", "The letters are too small.")
        self.in_harbor("task", "submit", self.full, "--evidence", "The letters are larger.", by=TEAL)
        self.in_harbor("task", "accept", self.full, "--note", "It is read from the water.")
        proposed = self.in_harbor("task", "create", "Buy a second gauge", "--propose", by=TEAL)["id"]
        self.in_harbor("task", "approve", proposed)
        self.in_harbor("task", "cancel", proposed, "--reason", "One gauge is enough.")
        self.in_harbor("task", "reopen", proposed, "--reason", "The first one broke.")
        # A string that is, whole, the id of a record.
        self.in_harbor("link", self.bare, "relates_to", self.full, "--note", self.first)
        self.in_harbor("link", self.bare, "relates_to", proposed)
        self.in_harbor("unlink", self.bare, "relates_to", proposed, "--reason", "They are apart.")

    def holds(self):
        nail = self.task("Nail up the south board")
        self.in_harbor("task", "start", nail, by=TEAL)
        self.in_harbor("task", "hold", nail, "--reason", "Wait for the tide to drop.", by=TEAL)
        self.held("Varnish the boards", "Wait for two dry days.")
        released = self.held("Order the brass numbers", "Wait for the price.")
        self.in_harbor("task", "release", released)
        moved_on = self.held("Clear the slipway", "Wait for the boats to leave.")
        self.in_harbor("task", "done", moved_on)
        self.held("Fit a lamp over the board", "Wait for the lamp.", "Wait for the lamp's bracket.")
        edited = self.held("Letter the west board", "Wait for the sign writer.")
        self.in_harbor("task", "amend", edited, "--title", "Letter the west pier's board", "--why", "It is blank.")
        reassigned = self.task("Raise the ladder")
        self.in_harbor("task", "assign", reassigned, "teal")
        self.in_harbor("task", "hold", reassigned, "--reason", "Wait for teal's rope.")
        self.in_harbor("principal", "add", "dunnock", "--role", "implementer", "--succeeds", "teal", by=DUNNOCK)
        self.in_harbor("task", "assign", reassigned, "dunnock")
        # Reasons that are hard to carry word for word.
        self.held("Lift the old post", "Held: the crane is out until Monday.")
        self.held("Paint the numbers", f"Wait for [[{self.bare}]], which comes first; @dunnock has the key.")
        self.held("Fetch the spare board", "  \n\tWait for the ferry.\n\n ")

    def messages_and_steps(self):
        said = self.in_harbor("comment", self.bare, f"@dunnock, start at the steps, as [[{self.first}]] does.")["id"]
        answer = self.in_harbor("reply", said, "From the steps to the lamp, then.", by=DUNNOCK)["id"]
        self.in_harbor("reply", answer, "And back along the rail.")
        asked = self.in_harbor("ask", "--to", "@mira", "--about", self.full, "Which side is the ladder on?", by=OTTER)
        self.in_harbor("reply", asked["id"], "The east side.")
        self.in_harbor("message", "resolve", asked["id"])
        self.in_harbor("ask", "Does anyone have the old log?", "--scope", self.log, by=DUNNOCK)
        self.in_harbor("message", "edit", said, f"@dunnock, start at the lamp. [[{self.first}]] ends there.")
        self.in_harbor("step", "add", self.bare, self.full)
        self.in_harbor("step", "check", self.bare, "1")
        self.fwd.settle()
        unread = self.in_harbor("inbox", "--unread")
        self.in_harbor("read", unread[0]["id"])
        self.in_harbor("dismiss", unread[1]["id"])

    def decisions(self):
        record = lambda title, *args: self.in_harbor("decision", "create", title, *args)["id"]
        larch = record(
            "Boards are of larch", "--area", "product", "--context", "Oak was dear.", "--decision", "Larch.",
            "--consequences", "They are oiled each spring.", "--decided-by", "mira", "--attach", self.boards,
        )  # fmt: skip
        self.in_harbor("cite", self.full, larch, "--note", "The board is of larch.")
        # Closed by a move that writes its reason as a comment.
        self.in_harbor("decision", "repeal", larch, "--note", "The sawyer has oak again.")
        daily = record("The gauge is read once a day")
        twice = record("The gauge is read twice a day", "--propose", "--from", self.first)
        self.in_harbor("decision", "accept", twice, "--note", "Once missed the spring tide.")
        self.in_harbor("decision", "supersede", daily, twice, "--note", "Twice a day covers it.")
        hourly = record("The gauge is read each hour", "--propose")
        self.in_harbor("decision", "reject", hourly, "--note", "Nobody is there at night.")

    def intentions(self):
        def wanted(title, text, *args):
            return self.in_harbor("intention", "create", title, "--words", text, *args, by=OTTER)["id"]

        act = lambda *args: self.in_harbor("intention", *args)
        stands = wanted("A board survives a storm", "No board is lost to a winter storm.", "--said-by", "mira")
        self.in_harbor("intention", "assign", stands, by=OTTER)
        reworded = wanted("Boards are kept clean", "Each board is wiped weekly.", "--said-by", "mira")
        act("reword", reworded, "--words", "Each board is wiped after every storm.")
        act("reword", reworded, "--title", "Boards are clean enough to read")
        fulfilled = wanted("The steps are safe", "Nobody slips on the steps.", "--said-by", "mira")
        act("fulfil", fulfilled, "--reason", "They have a rail now.")
        withdrawn = wanted("The boards are lit", "Every board is lit all night.", "--said-by", "mira")
        act("withdraw", withdrawn, "--reason", "The lamps draw moths.")
        # Descriptions that are empty, from the start and after a rewording.
        wanted("The rail is painted", "", "--said-by", "mira")
        emptied = wanted("The bell rings at high tide", "The bell rings by itself.", "--said-by", "mira")
        act("reword", emptied, "--words", "")
        act("reword", emptied, "--words", "Someone rings the bell.")

    def code_and_a_move(self):
        self.in_orchard("comment", "--path", "rows.txt", "--lines", "2-3", "These two rows ripen together.")
        self.in_orchard("comment", "--path", "rows.txt", "Row 6 is missing from [[rows.txt@HEAD]].")
        moved = self.held("Carry the spare board inland", "Wait for the cart.")
        self.in_harbor("comment", moved, "The orchard has room for it.")
        self.in_harbor("task", "move", "--to", "orchard", moved)

    def the_migration_and_after(self):
        self.fwd.start()
        self.in_harbor("admin", "migrate")
        self.in_orchard("admin", "migrate")
        # The repository is found again, so the anchor from before anchors had keys is given its own.
        (anchor,) = self.in_harbor("anchor", "list", "--path", "tides.txt")
        if not self.in_harbor("anchor", "show", anchor["id"])["anchor_key"]:
            raise SystemExit("the anchor from before anchors had keys was given none")
        self.in_harbor("comment", "--path", "tides.txt", "--lines", "7-8", "The south pier runs twenty minutes late.")
        self.in_harbor("admin", "undo-session-keys")
        self.fwd.app_lists(SECOND_SESSION, LATER_CONVERSATION, [EARLIER_CONVERSATION])
        self.in_harbor("principal", "add", "curlew", "--role", "reviewer", by=CURLEW)
        # The first task and the first message of the store are the last of their kind to be written.
        said = self.in_harbor("message", "list", "--on", self.first)
        gauge = next(m["id"] for m in said if m["content"].startswith("The gauge reads low"))
        self.in_harbor("--as", "sandpiper", "message", "edit", gauge, "The gauge reads low at dawn and at dusk.")
        self.in_harbor("task", "amend", self.first, "--done-when", "Every high and low of a month is on it.")
        self.fwd.settle()

    def kept(self, name: str) -> Path:
        """A copy of the data folder as it stands, as the fixture holds it: without the daemon's log,
        and with a neutral path where each checkout stood."""
        folder = self.scratch / "kept" / name
        shutil.copytree(self.fwd.data, folder)
        (folder / "daemon.log").unlink()
        for registry in folder.glob("projects/*/checkouts.json"):
            registry.write_text(registry.read_text().replace(str(self.scratch), NEUTRAL))
        for path in folder.rglob("*"):
            held = path.read_bytes() if path.is_file() else b""
            for told in (str(self.scratch), str(Path.home()), Path.home().name):
                if told.lower().encode() in held.lower() or told.lower() in path.name.lower():
                    raise SystemExit(f"{path} names {told}")
        return folder

    def check(self, migrated: Path, unmigrated: Path):
        """The build hosts a copy of each folder, and `fwd admin migrate` changes nothing in either
        project of the one and something in a project of the other."""
        changed = {}
        for folder in (migrated, unmigrated):
            scratch = self.scratch / f"check-{folder.name}"
            scratch.mkdir()
            fwd = Fwd(self.fwd.binary, scratch, scratch / "data")
            shutil.copytree(folder, fwd.data)
            fwd.start()
            try:
                said = [fwd.run(scratch, "--project", name, "admin", "migrate") for name in ("harbor", "orchard")]
            finally:
                fwd.daemon("stop")
            changed[folder.name] = [{key: of for key, of in answer.items() if of} for answer in said]
            print(folder.name, "migrate changes", changed[folder.name])
        if any(changed["migrated"]) or not any(changed["unmigrated"]):
            raise SystemExit("one of the folders is not what its name says")


if __name__ == "__main__":
    main()
