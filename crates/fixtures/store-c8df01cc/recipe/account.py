"""Says what the data folders of this fixture hold, read with plain SQLite and the standard library,
and nothing of fwd's or Ankurah's: the part of the README that begins at `HEADING`, and `FILES.tsv`.

    python3 account.py <the fixture's folder>

rewrites both from the folders as they stand. A store is opened as a file that does not change, so
that reading one writes nothing beside it."""

import base64
import hashlib
import json
import sqlite3
import sys
from collections import Counter
from dataclasses import dataclass, field
from pathlib import Path

HEADING = "## What each folder holds\n"

# The components whose records name their project themselves, and those that `placement` places.
KINDS = [
    "project", "principal", "scope", "task", "message", "relation", "notification", "decision",
    "codeanchor", "sessionconversation", "formerid",
]
PLACED = {"cognition.intention": "intention", "text.quotation": "quotation", "git.repository": "repository"}


class Bytes:
    """What is left to read of a value that bincode wrote with its default options."""

    def __init__(self, held: bytes):
        self.held, self.at = held, 0

    def take(self, n: int) -> bytes:
        taken = self.held[self.at : self.at + n]
        if len(taken) != n:
            raise ValueError(f"{n} bytes wanted at {self.at} of {len(self.held)}")
        self.at += n
        return taken

    def number(self, width: int) -> int:
        return int.from_bytes(self.take(width), "little")

    def run(self) -> bytes:
        return self.take(self.number(8))

    def optional(self, read):
        return read() if self.number(1) else None

    def id(self) -> str:
        return text_of_id(self.take(32))

    def choice(self, *cases):
        return cases[self.number(4)]()


def text_of_id(raw: bytes) -> str:
    return base64.urlsafe_b64encode(raw).rstrip(b"=").decode()


def value(b: Bytes):
    """A stored value; an id is its text, and JSON its bytes as text."""
    whole = lambda width: lambda: int.from_bytes(b.take(width), "little", signed=True)
    text = lambda: b.run().decode()
    real = lambda: b.take(8)
    return b.choice(whole(2), whole(4), whole(8), real, lambda: bool(b.number(1)), text, b.id, b.run, b.run, text)


def changes(diff: bytes) -> dict:
    """What one last-writer-wins change sets, by the id of the property; a cleared one is None."""
    b = Bytes(diff)
    b.number(1)
    data = Bytes(b.run())
    key = lambda: data.choice(lambda: "id", data.id, lambda: f"system {data.number(4)}")
    return {key(): data.optional(lambda: value(data)) for _ in range(data.number(8))}


@dataclass
class Event:
    id: str
    record: str
    generation: int
    parents: int
    time: int
    creates: bool
    # A creation event made outside a node, as the system root's own is.
    names_no_root: bool
    sets: dict = field(default_factory=dict)


def event(id: str, record: str, body: bytes, parent: str) -> Event:
    b = Bytes(body)
    creates = b.number(4) == 0
    root = b.optional(b.id) if creates else None
    b.take(32)
    time = b.number(8)
    b.choice(b.id, lambda: None, lambda: None)
    parents = json.loads(parent)
    read = Event(
        id, record, max((g for g, _ in parents), default=0) + 1, len(parents), time, creates, creates and root is None
    )
    for _ in range(b.number(8)):
        if b.number(4) == 0:
            backend = b.run().decode()
            for diff in [b.run() for _ in range(b.number(8))]:
                if backend == "lww":
                    read.sets |= changes(diff)
        else:
            b.number(4)
            component(b)
    return read


def component(b: Bytes) -> str:
    return b.choice(b.id, lambda: ["system", "component", "property", "declaration"][b.number(4)])


class Store:
    def __init__(self, path: Path):
        self.db = sqlite3.connect(f"file:{path}?immutable=1&mode=ro", uri=True)
        self.db.row_factory = sqlite3.Row
        self.events = [
            event(*row)
            for row in self.rows('SELECT "id", "entity_id", "body", "parent" FROM "_ankurah_event" ORDER BY "rowid"')
        ]
        self.minted = {e.record for e in self.events if e.names_no_root}
        self.labels = {r["id"]: r["label"] for r in self.rows('SELECT "id", "label" FROM "_ankurah_model"')}
        self.members: dict[str, list[str]] = {}
        for record, key in self.rows('SELECT "entity_id", "model_key" FROM "_ankurah_entity_model" ORDER BY "rowid"'):
            self.members.setdefault(component(Bytes(key)), []).append(record)
        self.tables = {
            component(Bytes(key)): name for key, name in self.rows('SELECT * FROM "_ankurah_sqlite_model_map"')
        }
        self.projects = {r["id"]: r["name"] for r in self.of("project")}
        self.handles = {r["id"]: r["handle"] for r in self.of("principal")}

    def rows(self, query: str) -> list:
        return self.db.execute(query).fetchall()

    def labelled(self, label: str) -> str | None:
        """The component `label` names: the one the Commons minted where two have the label."""
        found = [id for id, given in self.labels.items() if given == label]
        return max(found, key=lambda id: id in self.minted, default=None)

    def of(self, label: str) -> list[dict]:
        """The present values of the component's records, in the order of its table; a property that
        no record has ever had is None."""
        table = self.tables.get(self.labelled(label))
        return [Present(row) for row in self.rows(f'SELECT * FROM "{table}" ORDER BY "rowid"')] if table else []

    def property(self, label: str, name: str) -> str:
        (found,) = self.db.execute(
            'SELECT d."property" FROM "_ankurah_model_property" d JOIN "_ankurah_property" p ON p."id" = d."property"'
            ' WHERE d."model" = ? AND p."name" = ?',
            (self.labelled(label), name),
        ).fetchone()
        return found

    def writes_of(self, property: str, cleared=True) -> dict[str, list[Event]]:
        """The events that write `property`, by record, the one that wrote its present value last;
        without those that clear it where `cleared` is false."""
        found: dict[str, list[Event]] = {}
        for e in self.events:
            if property in e.sets and (cleared or e.sets[property] is not None):
                found.setdefault(e.record, []).append(e)
        for writes in found.values():
            writes.sort(key=lambda e: (e.generation, e.id))
        return found


class Present(dict):
    def __missing__(self, _):
        return None


def table(head: list[str], rows: list[list]) -> list[str]:
    line = lambda cells: "| " + " | ".join(str(c) for c in cells) + " |"
    return [line(head), line(["---"] * len(head)), *map(line, rows), ""]


def words(text: str) -> str:
    """`text` as a JSON string, so that a space or a line break at an end of it shows."""
    return f"`{json.dumps(text, ensure_ascii=False)}`"


def account(name: str, store: Store) -> list[str]:
    total = lambda table: store.rows(f'SELECT count(*) FROM "{table}"')[0][0]
    out = [f"### `{name}`", "", f"{total('_ankurah_entity')} records and {total('_ankurah_event')} events.", ""]
    out += [*by_kind(store), *by_component(store), *holds(store)]
    return [*out, "Beside those:", "", *undone(store), *oddities(store), ""]


def by_kind(store: Store) -> list[str]:
    counts = {kind: Counter(store.projects[r["project"]] for r in store.of(kind)) for kind in KINDS[1:]}
    counts["project"] = Counter(r["name"] for r in store.of("project"))
    placed = {r["id"]: store.projects[r["project"]] for r in store.of("placement")}
    for label, kind in PLACED.items():
        counts[kind] = Counter(placed[id] for id in store.members.get(store.labelled(label), []))
    names = sorted(store.projects.values())
    rows = [[k, *(counts[k][n] for n in names), counts[k].total()] for k in [*KINDS, *PLACED.values()]]
    return ["Records by kind and by project:", "", *table(["Kind", *names, "All"], rows)]


def by_component(store: Store) -> list[str]:
    creations = [e for e in store.events if e.creates]
    catalog = {id for kind in ("component", "property", "declaration") for id in store.members[kind]}
    rows = []
    for id, members in store.members.items():
        outside = sum(m in store.minted for m in members)
        by = "" if id not in store.labels else "minted" if id in store.minted else "node"
        rows.append([f"`{store.labels.get(id, id)}`", by, len(members) - outside, outside])
    rows.sort(key=lambda row: (row[1], row[0]))
    head = ["Component", "Its definition is", "Records a node made", "Records made outside a node"]
    said = (
        f"Records by component, a record counted under each it carries. {len(creations)} creation events, of which"
        f" {len(store.minted)} name no system root: the root itself and what the Commons minted. {len(catalog)} records"
        " are definitions."
    )
    return [said, "", *table(head, rows)]


def holds(store: Store) -> list[str]:
    tasks = {t["id"]: t for t in store.of("task")}
    property = store.property("task", "hold")
    writes = store.writes_of(property)
    standing, ended = [], []
    for id, events in writes.items():
        task = tasks[id]
        *before, last = events
        reason = last.sets[property]
        if reason is not None:
            author = task["assignee"] or task["created_by"]
            whose = "assignee" if task["assignee"] else "maker"
            standing.append([
                task["title"], f"`{id}`", store.projects[task["project"]], task["status"],
                f"{store.handles[author]}, its {whose}", f"`{author}`", last.time, words(reason),
            ])  # fmt: skip
        for e, after in zip(before, events[1:]):
            if e.sets[property] is not None:
                how = "ended" if after.sets[property] is None else "replaced"
                ended.append([task["title"], f"`{id}`", how, words(e.sets[property])])
    by_status = ", ".join(f"{n} {status}" for status, n in sorted(Counter(row[3] for row in standing).items()))
    entries = sum(map(len, writes.values()))
    return [
        f"Tasks that hold a hold: {len(standing)}. By status: {by_status}."
        f" Entries written under `hold`, cleared ones included: {entries}. Where the store is carried over, the reason of"
        " each becomes a comment on its task, whose author, time and text are these:",
        "",
        *table(["Task", "Its id", "Project", "Status", "Author", "The author's id", "Time", "Reason"], standing),
        f"Reasons that stand in an entry under `hold` alone, since the hold ended or was given another: {len(ended)}.",
        "",
        *table(["Task", "Its id", "The hold was", "Reason"], ended),
    ]


def undone(store: Store) -> list[str]:
    records = store.of("sessionconversation")
    left = [r["id"] for r in records if r["undone"] is not None]
    listed = "".join(f" `{id}`" for id in left)
    last = max(store.events, key=lambda e: e.time)
    ties = sum(e.time == last.time for e in store.events)
    out = [
        f"- Records of a conversation: {len(records)}, of them undone: {len(left)}{listed}.",
        f"- The greatest timestamp of the store is {last.time}, on `{last.record}`; events that bear it: {ties}.",
    ]
    if left:
        others = max(e.time for e in store.events if e.record not in left)
        out.append(f"- The greatest on a record that is not undone is {others}.")
    return out


def oddities(store: Store) -> list[str]:
    records = {id for (id,) in store.rows('SELECT "id" FROM "_ankurah_entity"')}
    former = {r["former"]: r["record"] for r in store.of("formerid")}
    out = []
    for r in store.of("relation"):
        for end in ("from_id", "to_id"):
            if r[end] not in records:
                named = former.get(r[end])
                known = f"which a former id says `{named}` had" if named else "which no former id has"
                out.append(f"- The relation `{r['id']}` holds in `{end}` the id `{r[end]}`, {known}.")
    tips = store.rows('SELECT "id", "head" FROM "_ankurah_entity"')
    out += [f"- The head of `{id}` has {n} tips." for id, head in tips if (n := len(json.loads(head))) > 1]
    out += [f"- An event of `{e.record}` has {e.parents} parents." for e in store.events if e.parents > 1]
    created = [e.record for e in store.events if e.creates]
    for kind in ("task", "message"):
        rows = [r["id"] for r in store.of(kind)]
        if min(rows, key=created.index) == rows[-1]:
            out.append(f"- The last row of `{kind}` is `{rows[-1]}`, the first record of its kind that was made.")
    for record, (first, *_) in store.writes_of(store.property("codeanchor", "anchor_key"), cleared=False).items():
        if not first.creates:
            out.append(f"- The key of the anchor `{record}` came by a later event than its creation.")
    role = store.property("principal", "agent_role")
    now = {p["id"]: p["agent_role"] for p in store.of("principal")}
    for record, writes in store.writes_of(role).items():
        for word in {e.sets[role] for e in writes} - {now[record], None}:
            who = f"`{record}` ({store.handles[record]})"
            out.append(f"- {who} held the role `{word}`, which an earlier event alone says.")
    return out


def listing(fixture: Path) -> str:
    lines = ["file\tbytes\tsha256"]
    for path in sorted(p for folder in data_folders(fixture) for p in folder.rglob("*") if p.is_file()):
        held = path.read_bytes()
        lines.append(f"{path.relative_to(fixture)}\t{len(held)}\t{hashlib.sha256(held).hexdigest()}")
    return "\n".join(lines) + "\n"


def data_folders(fixture: Path) -> list[Path]:
    return sorted(p.parent for p in fixture.glob("*/projects.toml"))


def write(fixture: Path):
    readme = fixture / "README.md"
    kept, heading, _ = readme.read_text().partition(HEADING)
    if not heading:
        raise SystemExit(f"{readme} has no line {HEADING.strip()!r}")
    out = [HEADING, "Printed by `recipe/account.py`, times in milliseconds since the epoch.", ""]
    for name in ("migrated", "unmigrated"):
        out += account(name, Store(fixture / name / "store.sqlite"))
    readme.write_text(kept + "\n".join(out).rstrip("\n") + "\n")
    (fixture / "FILES.tsv").write_text(listing(fixture))


if __name__ == "__main__":
    write(Path(sys.argv[1]))
