"""Stands in for the judge that a hop's tool has the folder it made judged by. It passes the folder,
unless STAND_IN_JUDGE is `works`: then it goes on until it is ended."""

import hashlib
import json
import os
import sys
import time
from pathlib import Path


def main():
    if sys.argv[1:] == ["--version"]:
        return
    given = dict(zip(sys.argv[1::2], map(Path, sys.argv[2::2])))
    while os.environ.get("STAND_IN_JUDGE") == "works":
        if not given["--new"].exists():  # a scratch machine that is gone needs no judge
            sys.exit(1)
        time.sleep(0.2)
    given["--report"].mkdir()
    (given["--report"] / "verdict.json").write_text(json.dumps({
        "passed": given["--definitions"].exists(),
        "old_store_sha256": sha256(given["--old"] / "store.sqlite"),
        "new_store_sha256": sha256(given["--new"] / "store-0.10.sqlite"),
    }))


def sha256(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


main()
