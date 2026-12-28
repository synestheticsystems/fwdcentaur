"""One build of fwd run in a scratch folder of its own, which reaches nothing outside it: every
process gets an environment made for it, whose home folder, temporary folder and three folders of
fwd's all stand in the scratch folder. One of them left out would lead fwd to the data folder of
whoever runs this."""

import json
import sqlite3
import subprocess
import time
from pathlib import Path

# What a command says that a busy machine kept from reading the catalog as it connected: it has
# written nothing yet, so it is run again.
NOT_BEGUN = "failed to reconstruct the local catalog"

# How long a command is waited for, in seconds. This build can hang as it ends, and what it printed by
# then is no answer: the write that it speaks of was once not in the store. So a command that does not
# end ends the recipe, which is begun anew in another scratch folder.
ENDS_WITHIN = 120


class Fwd:
    """The build `binary` over the data folder `data`, which stands in `scratch`."""

    def __init__(self, binary: Path, scratch: Path, data: Path):
        if scratch not in data.parents:
            raise SystemExit(f"{data} is not inside {scratch}")
        self.binary, self.scratch, self.data = binary, scratch, data
        self.home = scratch / "home"
        for folder in (self.home, scratch / "tmp"):
            folder.mkdir(parents=True, exist_ok=True)

    def environment(self) -> dict:
        return {
            "PATH": "/usr/bin:/bin",
            "TZ": "UTC",
            "HOME": str(self.home),
            "TMPDIR": str(self.scratch / "tmp"),
            "FWD_DATA_DIR": str(self.data),
            "FWD_RUNTIME_DIR": str(self.scratch / "run"),
            "FWD_DEV_RUNNER_DIR": str(self.scratch / "dev-runner"),
        }

    def run(self, folder: Path, *args: str, session=None) -> object:
        """What `fwd <args>` prints in `folder`, as the agent `session` names (the session, its
        conversation and the agent's id in it), else as the person."""
        env = self.environment()
        if session:
            app, conversation, agent = session
            env |= {
                "FWD_CLAUDE_APP_SESSION": app,
                "FWD_CLAUDE_SESSION": conversation,
                "FWD_CLAUDE_AGENT": agent,
            }
        for _ in range(5):
            done = self.ended(folder, env, "--format", "json", *args)
            if done.returncode == 0:
                return json.loads(done.stdout)
            if NOT_BEGUN not in done.stderr:
                break
        raise SystemExit(f"fwd {' '.join(args)} ended with {done.returncode}: {done.stderr}")

    def ended(self, folder: Path, env: dict, *args: str) -> subprocess.CompletedProcess:
        """The command `fwd <args>` once it has ended by itself. The recipe ends with one that does not."""
        command = [str(self.binary), *args]
        try:
            return subprocess.run(command, cwd=folder, env=env, capture_output=True, text=True, timeout=ENDS_WITHIN)
        except subprocess.TimeoutExpired:
            raise SystemExit(f"fwd {' '.join(args)} had not ended after {ENDS_WITHIN} s and was killed; what it was to write can be missing") from None

    def app_lists(self, session: str, current: str, earlier=()):
        """Writes the desktop app's record of `session`, which says whose conversations are its own,
        where fwd reads it on macOS."""
        folder = self.home / "Library/Application Support/Claude/claude-code-sessions/account/org"
        folder.mkdir(parents=True, exist_ok=True)
        record = {"sessionId": session, "cliSessionId": current, "lastActivityAt": 1}
        if earlier:
            record["priorCliSessionIds"] = list(earlier)
        (folder / f"{session}.json").write_text(json.dumps(record))

    def start(self):
        """Starts the daemon. macOS checks a program it has never run before it runs it, for longer
        than the launcher waits for a daemon, so the build runs once first, and a daemon that is slow
        to listen is waited for."""
        self.ended(self.scratch, self.environment(), "--version").check_returncode()
        for _ in range(20):
            started = self.daemon("start")
            if started.returncode == 0:
                return
            time.sleep(3)
        raise SystemExit(f"the daemon did not start: {started.stderr}")

    def settle(self):
        """Waits until the daemon has routed what was written: until three seconds bring no event."""
        store = f"file:{self.data / 'store.sqlite'}?mode=ro"
        seen, since = -1, time.monotonic()
        while time.monotonic() - since < 3:
            opened = sqlite3.connect(store, uri=True)
            (now,) = opened.execute('SELECT count(*) FROM "_ankurah_event"').fetchone()
            opened.close()
            if now != seen:
                seen, since = now, time.monotonic()
            time.sleep(0.2)

    def daemon(self, *args: str) -> subprocess.CompletedProcess:
        return self.ended(self.scratch, self.environment(), "daemon", *args)

    def stop(self):
        """Stops the daemon, and requires that it did and closed every database."""
        ended = self.daemon("stop")
        left = [p.name for p in self.data.rglob("*") if p.name.endswith(("-wal", "-shm", "-journal"))]
        if ended.returncode != 0 or left:
            raise SystemExit(f"the daemon did not stop cleanly: {ended.stderr} {left}")
