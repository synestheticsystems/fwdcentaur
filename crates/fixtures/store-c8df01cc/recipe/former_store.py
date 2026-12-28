"""Reads a store of fwd's that Ankurah c8df01cc wrote, with plain SQLite and the standard library, and
nothing of fwd's or Ankurah's: its events, its catalog, and the present values of its records. The
file is opened as one that does not change, so that reading it writes nothing beside it."""

import base64
import json
import sqlite3
from dataclasses import dataclass, field
from pathlib import Path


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
