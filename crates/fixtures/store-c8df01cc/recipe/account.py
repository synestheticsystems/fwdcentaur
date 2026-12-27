"""Says what the data folders of this fixture hold, as `former_store.py` reads them: the part of the
README that begins at `HEADING`, and `FILES.tsv`.

    python3 -B account.py <the fixture's folder>

rewrites both from the folders as they stand."""

import hashlib
import json
import sys
from collections import Counter
from pathlib import Path

from former_store import Store

HEADING = "## What each folder holds\n"

# The components whose records name their project themselves, and those that `placement` places.
KINDS = [
    "project", "principal", "scope", "task", "message", "relation", "notification", "decision",
    "codeanchor", "sessionconversation", "formerid",
]
PLACED = {"cognition.intention": "intention", "text.quotation": "quotation", "git.repository": "repository"}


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
            # The one that stands now is in the table above, and one that the next entry repeats is told of with that.
            if e.sets[property] not in (None, reason, after.sets[property]):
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
    for name in ("migrated", "unmigrated", "unmarked"):
        out += account(name, Store(fixture / name / "store.sqlite"))
    readme.write_text(kept + "\n".join(out).rstrip("\n") + "\n")
    (fixture / "FILES.tsv").write_text(listing(fixture))


if __name__ == "__main__":
    write(Path(sys.argv[1]))
