"""Stands in for one build of fwd, as far as cutover.py and a person finishing by hand call it.

Its store is a file that begins as an SQLite database does and names the build that wrote it, and a
daemon of another build refuses it, as fwd's do. `note` is a client's write. STAND_IN_FAULTS makes
one build fail in a named way, as `<build>:<fault>`."""

import fcntl
import json
import os
import signal
import subprocess
import sys
import time

BUILD, STORE = "unnamed", "unnamed"  # the scratch machine writes in what this copy is
DATABASE = b"SQLite format 3\0"
data, runtime = os.environ.get("FWD_DATA_DIR", ""), os.environ.get("FWD_RUNTIME_DIR", "")
port_file = os.path.join(runtime, "daemon.ws")


def main(args):
    if args[0] == "--project":
        args = args[2:]
    match args:
        case ["--version"]:
            print(f"fwd {BUILD}")
        case ["daemon", "status"]:
            answer = answering()
            if answer is None or faulty("unseen"):
                sys.exit("no daemon is answering")
            print(json.dumps(answer))
        case ["daemon", "start"]:
            start_if_none_answers()
        case ["daemon", "stop"]:
            print("stopped" if stop() else "no daemon was running")
        case ["daemon", "serve", "--runtime-dir", _, "--data-dir", _]:
            serve()
        case ["admin", "backup", "--to", into, "--keep", _]:
            back_up(into)
        case ["graph", "--all"]:
            start_if_none_answers()
            store = read_store()
            tasks = store["tasks"] + store["closed tasks"][1 if faulty("shrunk") else 0:]
            print(json.dumps({} if faulty("unreadable") else {"tasks": tasks, "relations": store["relations"]}))
        case ["decision", "list"]:
            start_if_none_answers()
            print(json.dumps(read_store()["decisions"]))
        case ["note", text]:
            start_if_none_answers()
            store = read_store()
            store["notes"].append(text)
            with open(os.path.join(data, STORE), "wb") as file:
                file.write(DATABASE + json.dumps(store).encode())
        case _:
            sys.exit(f"the stand-in for fwd has no command {args}")


def faulty(fault):
    return f"{BUILD}:{fault}" in os.environ.get("STAND_IN_FAULTS", "").split(",")


def read_store():
    try:
        with open(os.path.join(data, STORE), "rb") as file:
            header, store = file.read(len(DATABASE)), file.read()
    except FileNotFoundError:
        sys.exit(f"{data} holds no store of {BUILD}")
    if header != DATABASE or json.loads(store)["build"] != BUILD:
        sys.exit(f"{data} holds a store that is not of {BUILD}")
    return json.loads(store)


def lock(name, wait):
    file = open(os.path.join(runtime, name), "a")
    deadline = time.monotonic() + wait
    while True:
        try:
            fcntl.flock(file, fcntl.LOCK_EX | fcntl.LOCK_NB)
            return file
        except BlockingIOError:
            if time.monotonic() >= deadline:
                sys.exit(f"{name} is held by another process")
            time.sleep(0.05)


def exists(pid):
    try:
        os.kill(pid, 0)
        return True
    except ProcessLookupError:
        return False


def answering():
    try:
        with open(port_file) as file:
            answer = json.load(file)
    except FileNotFoundError:
        return None
    return answer if exists(answer["pid"]) else None


def start_if_none_answers():
    if answering():
        return
    bootstrap = lock("daemon.bootstrap.lock", wait=1)
    command = [sys.argv[0], "daemon", "serve", "--runtime-dir", runtime, "--data-dir", data]
    with open(os.path.join(data, "daemon.log"), "ab") as log:
        daemon = subprocess.Popen(command, stdin=subprocess.DEVNULL, stdout=log, stderr=log, start_new_session=True)
    while not answering():
        if daemon.poll() is not None:
            sys.exit("the daemon this command started ended before it answered")
        time.sleep(0.05)
    bootstrap.close()


def serve():
    lifetime = lock("daemon.lock", wait=0)
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(0))
    projects = [{"id": project} for project in read_store()["projects"]]
    if faulty("refuses"):
        sys.exit("this daemon is made to refuse its folder")
    if faulty("project-error"):
        projects[0]["error"] = "this project is made not to open"
    if faulty("hosts-none"):
        projects = []
    if not faulty("silent"):
        with open(f"{port_file}.tmp", "w") as file:
            json.dump({"pid": os.getpid(), "build": BUILD, "projects": projects}, file)
        os.rename(f"{port_file}.tmp", port_file)
    try:
        while os.path.exists(runtime):  # a scratch machine that is gone needs no daemon
            time.sleep(0.2)
    finally:
        if os.path.exists(port_file):
            os.remove(port_file)
        lifetime.close()


def stop():
    answer = answering()
    if answer is None:
        return False
    os.kill(answer["pid"], signal.SIGTERM)
    deadline = time.monotonic() + 30
    while exists(answer["pid"]):
        if time.monotonic() >= deadline:
            sys.exit(f"the daemon (pid {answer['pid']}) has not exited")
        time.sleep(0.02)
    return True


def back_up(into):
    import shutil

    if faulty("backup-fails"):
        sys.exit("this backup is made to fail")
    whole = os.path.join(into, f"backup-{os.getpid()}")
    shutil.copytree(data, f"{whole}.partial")
    if faulty("backup-killed-with-its-caller"):
        os.kill(os.getppid(), signal.SIGKILL)
        os.kill(os.getpid(), signal.SIGKILL)
    os.rename(f"{whole}.partial", whole)


main(sys.argv[1:])
