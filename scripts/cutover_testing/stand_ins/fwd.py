"""Stands in for one build of fwd, as far as cutover.py and a person finishing by hand call it.

Its store is a file that begins as an SQLite database does and names the build that wrote it, and a
daemon of another build refuses it, as fwd's do. While a daemon serves it, and after one that was
killed or that a SIGTERM met before it listened, a write-ahead log stands beside it. `note` and
`task create` are a client's writes, and `init` registers a project by the id it is given, each with the
same records. No call can be made in a folder that holds the file `broken-worktree`.

STAND_IN_FAULTS makes one build fail in a named way, as `<build>:<fault>`. Of a call that CALLS names,
`hangs-at-<call>` has it answer and then not end, and `fails-at-<call>` has it do nothing but end with an
error; `hangs-once-at-<call>` and `fails-once-at-<call>` do so the first time alone. `ends-the-daemon-at-<call>`
has the daemon end as the first such call begins, which then starts another as any call does where none answers, and
`ends-the-daemon-after-<call>` once the first such call has answered, so that none is at work.
`project-error` has the daemon not open the first project that its index lists, and each call that names this
project fail. `stops-once-it-listens` has the daemon end as one does that is asked to stop as soon as it listens. With
`starts-another-at-<call>` a second daemon, which has none of these faults, is at work on the data folder
from the first such call on, through the runtime folder that STAND_IN_ANOTHER_RUNTIME names. Once another folder
has the name of its own, that one writes a project's checkouts by the path that it began with, as fwd's do."""

import fcntl
import json
import os
import re
import signal
import subprocess
import sys
import time

BUILD, STORE = "unnamed", "unnamed"  # the scratch machine writes in what this copy is
DATABASE = b"SQLite format 3\0"
data, runtime = os.environ.get("FWD_DATA_DIR", ""), os.environ.get("FWD_RUNTIME_DIR", "")
port_file = os.path.join(runtime, "daemon.ws")
NOT_OPENED = "this project is made not to open"
CALLS = {
    ("--version",): "version", ("daemon", "status"): "status", ("daemon", "stop"): "stop",
    ("admin", "backup"): "backup", ("graph", "--all"): "graph", ("decision", "list"): "decisions",
}


def main(args):
    if os.path.exists("broken-worktree"):
        sys.exit("the project of this folder cannot be told")
    project = None
    if args[0] == "--project":
        _, project, *args = args
    call = CALLS.get(tuple(args[:2]))
    if call == "version" and os.path.basename(os.path.dirname(sys.argv[0])) == "staged":
        call = "version-of-the-staged"
    if faulty(f"fails-at-{call}") or faulty(f"fails-once-at-{call}") and is_first(call):
        sys.exit("this call is made to fail")
    if faulty("project-error") and project == registered()[0]["id"]:
        sys.exit(f"Error: the daemon could not open {project}\n\nCaused by:\n    {NOT_OPENED}")
    if faulty(f"ends-the-daemon-at-{call}") and is_first(call):
        end_the_daemon()
    if faulty(f"starts-another-at-{call}") and is_first(call):
        its_own = {"FWD_RUNTIME_DIR": os.environ["STAND_IN_ANOTHER_RUNTIME"], "STAND_IN_FAULTS": f"{BUILD}:writes-checkouts-once-moved"}
        subprocess.run([sys.argv[0], "daemon", "start"], env=os.environ | its_own, check=True)
    carry_out(args)
    if faulty(f"ends-the-daemon-after-{call}") and is_first(call):
        end_the_daemon()
    if faulty(f"hangs-at-{call}") or faulty(f"hangs-once-at-{call}") and is_first(call):
        sys.stdout.flush()
        open(os.path.join(os.environ["STAND_IN_RECORD"], f"hangs-at-{call}"), "w").close()
        while os.path.exists(runtime):  # a scratch machine that is gone needs no command
            time.sleep(0.2)


def end_the_daemon():
    os.kill(answering()["pid"], signal.SIGTERM)
    lock("daemon.lock", wait=30).close()  # which it has until it has done its last


def is_first(call):
    """Whether this build has not come to this fault in this call before."""
    try:
        open(os.path.join(os.environ["STAND_IN_RECORD"], f"{BUILD}-was-at-{call}"), "x").close()
        return True
    except FileExistsError:
        return False


def carry_out(args):
    match args:
        case ["--version"]:
            print(f"fwd {BUILD}")
        case ["daemon", "status"]:
            answer = answering()
            if answer is None or faulty("unseen"):
                sys.exit("no daemon is answering:\n  nothing listens where the last one did")
            print(json.dumps(answer))
        case ["daemon", "start"]:
            start_if_none_answers()
        case ["daemon", "stop"]:
            if faulty("slow-to-end") or faulty("never-ends"):
                if not is_first("stop"):  # once it has taken a stop it listens no more
                    sys.exit("`fwd daemon stop` stopped nothing, as it sends no signal")
                os.kill(answering()["pid"], signal.SIGTERM)
                sys.exit("a warning that comes before it\nError: the daemon acknowledged the stop but has not exited")
            print("stopped" if stop() else "no daemon was running")
        case ["daemon", "serve", "--runtime-dir", _, "--data-dir", _]:
            serve()
        case ["admin", "backup", "--to", into, "--keep", most]:
            back_up(into, int(most))
        case ["graph", "--all"]:
            start_if_none_answers()
            store = read_store()
            tasks = store["tasks"] + store["closed tasks"][1 if faulty("shrunk") else 0:]
            if faulty("no-json"):
                print("Opening the store")
            print(json.dumps({} if faulty("unreadable") else {"tasks": tasks, "relations": store["relations"]}))
        case ["decision", "list"]:
            start_if_none_answers()
            print(json.dumps(read_store()["decisions"]))
        case ["note", text]:
            start_if_none_answers()
            write_store(lambda store: store["notes"].append(text))
        case ["task", "create", title]:
            start_if_none_answers()
            write_store(lambda store: store["tasks"].append(title))
        case ["init", project]:
            start_if_none_answers()
            register(project)
            write_port_file(answering() | {"projects": registered()})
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


def write_store(change):
    store = read_store()
    change(store)
    with open(os.path.join(data, STORE), "wb") as file:
        file.write(DATABASE + json.dumps(store).encode())


def registered():
    """The projects that the folder's index lists, which a daemon hosts."""
    with open(os.path.join(data, "projects.toml")) as index:
        return [{"id": project} for project in re.findall(r'^id = "(.*)"$', index.read(), re.MULTILINE)]


def register(project):
    with open(os.path.join(data, "projects.toml"), "a") as index:
        index.write(f'\n[[project]]\nid = "{project}"\nname = "made up"\n')


def write_checkouts(project):
    folder = os.path.join(data, "projects", project)
    os.makedirs(folder, exist_ok=True)
    write_whole(os.path.join(folder, "checkouts.json"), [{"root": "/a/checkout", "scope": f"a scope by its id in {BUILD}"}])


def write_port_file(answer):
    write_whole(port_file, answer)


def write_whole(path, content):
    with open(f"{path}.tmp", "w") as file:
        json.dump(content, file)
    os.rename(f"{path}.tmp", path)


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
    gives_up = time.monotonic() + (1 if faulty("start-gives-up") else 60)
    while not answering():
        if daemon.poll() is not None:
            sys.exit("the daemon this command started ended before it answered")
        if time.monotonic() >= gives_up:
            sys.exit(f"no command reaches the daemon: it has not begun to listen; ending it lets the next command start a fresh daemon:\n  kill {daemon.pid}")
        time.sleep(0.05)
    bootstrap.close()


def end(*_):
    for fault, seconds in (("slow-to-end", 1), ("late-to-end", 12)):
        if faulty(fault):
            time.sleep(seconds)
    if faulty("drops-a-relation-as-it-ends"):
        write_store(lambda store: store["relations"].pop())
    if not faulty("never-ends"):
        sys.exit(0)


def serve():
    lifetime = lock("daemon.lock", wait=0)
    if faulty("tries-for-long"):  # to open its store
        time.sleep(3)
    read_store()
    projects = registered()
    if faulty("is-killed-as-it-opens"):
        os.kill(os.getpid(), signal.SIGKILL)
    if faulty("refuses"):
        sys.exit("this daemon is made to refuse its folder")
    if faulty("project-error"):
        projects[0]["error"] = NOT_OPENED
    if faulty("hosts-none"):
        projects = []
    write_ahead_log = os.path.join(data, f"{STORE}-wal")
    open(write_ahead_log, "a").close()
    served, writes_checkouts = os.stat(data).st_ino, faulty("writes-checkouts-once-moved")
    try:
        if not faulty("silent"):
            signal.signal(signal.SIGTERM, end)  # which ends it at once until it listens, as it does fwd's daemon
            write_port_file({"pid": os.getpid(), "build": BUILD, "projects": projects})
        if faulty("stops-once-it-listens"):
            end()
        while os.path.exists(runtime):  # a scratch machine that is gone needs no daemon
            if writes_checkouts and os.stat(data).st_ino != served:
                write_checkouts(projects[0]["id"])
                writes_checkouts = False
            time.sleep(0.2)
    finally:
        for its in (port_file, write_ahead_log):
            if os.path.exists(its):
                os.remove(its)
        lifetime.close()


def stop():
    answer = answering()
    if answer is None:
        lock("daemon.lock", wait=0).close()  # a daemon that has it and does not answer is not stopped
        return False
    os.kill(answer["pid"], signal.SIGTERM)
    deadline = time.monotonic() + 30
    while exists(answer["pid"]):
        if time.monotonic() >= deadline:
            sys.exit(f"the daemon (pid {answer['pid']}) has not exited")
        time.sleep(0.02)
    return True


def back_up(into, most):
    """Removes the oldest backups there beyond `most`, as fwd does."""
    import shutil

    if faulty("backup-fails"):
        sys.exit(f"Error: nothing was backed up into {into}, and no backup was removed\n\nCaused by:\n    this backup is made to fail")
    if faulty("a-project-is-registered-at-backup"):  # by another command, which needs no daemon for it
        register("3d813cbb-47fb-42ba-91df-831e1593ac29")
    whole = os.path.join(into, f"backup-{os.getpid()}")
    shutil.copytree(data, f"{whole}.partial")
    if faulty("backup-killed-with-its-caller"):
        os.kill(os.getppid(), signal.SIGKILL)
        os.kill(os.getpid(), signal.SIGKILL)
    os.rename(f"{whole}.partial", whole)
    backups = [os.path.join(into, name) for name in os.listdir(into) if not name.endswith(".partial")]
    for oldest in sorted(backups, key=os.path.getmtime)[:-most]:
        shutil.rmtree(oldest)


main(sys.argv[1:])
