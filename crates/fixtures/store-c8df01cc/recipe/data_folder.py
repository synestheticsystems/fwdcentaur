"""A data folder that a recipe makes in scratch with the build of fwd, and what every recipe does with
one: the checkouts of its projects, the records of `old_records.rs` in it, the copy of it that the
fixture keeps, and what `fwd admin migrate` still changes in that."""

import argparse
import shutil
import subprocess
from pathlib import Path

from fwd_build import Fwd

# Where the checkouts of the projects stood, as the folders say it.
NEUTRAL = "/work"


def arguments(doc: str) -> argparse.Namespace:
    """What a recipe is run with; the scratch folder is made."""
    parser = argparse.ArgumentParser(description=doc, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--fwd", type=Path, required=True)
    parser.add_argument("--old-records", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    parser.add_argument("--to", type=Path, default=Path(__file__).resolve().parent.parent)
    args = parser.parse_args()
    args.scratch.mkdir(parents=True)
    args.fwd, args.old_records, args.scratch = (p.resolve() for p in (args.fwd, args.old_records, args.scratch))
    return args


def put(folders: list[Path], to: Path):
    """Puts each of `folders` into `to`, in the place of the one of its name."""
    for folder in folders:
        there = to / folder.name
        if there.exists():
            shutil.rmtree(there)
        shutil.copytree(folder, there)


class DataFolder:
    def __init__(self, fwd: Path, old_records: Path, scratch: Path):
        self.scratch, self.old_records = scratch, old_records
        self.fwd = Fwd(fwd, scratch, scratch / "data")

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

    def old(self, step: str, *args: str):
        """Runs `old_records.rs` on the data folder, which no daemon serves then."""
        command = [str(self.old_records), step, str(self.fwd.data), *args]
        subprocess.run(command, env=self.fwd.environment(), check=True)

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

    def migrate_changes(self, folder: Path, projects: list[str]) -> list[dict]:
        """What `fwd admin migrate` changes in each of `projects` of a copy of `folder`, which the build
        hosts."""
        scratch = self.scratch / f"check-{folder.name}"
        scratch.mkdir()
        fwd = Fwd(self.fwd.binary, scratch, scratch / "data")
        shutil.copytree(folder, fwd.data)
        fwd.start()
        try:
            said = [fwd.run(scratch, "--project", name, "admin", "migrate") for name in projects]
        finally:
            fwd.daemon("stop")
        changed = [{key: of for key, of in answer.items() if of} for answer in said]
        print(folder.name, "migrate changes", changed)
        return changed
