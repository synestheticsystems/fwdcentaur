# fwd-store-judge-0-10

Decides whether a store of fwd's that was carried over from the format of Ankurah `c8df01cc` to that of
Ankurah 0.10.2 holds what the old one held.

```
fwd-store-judge-0-10 --old <old store file> --new <new store file> --definitions <the table>
```

It ends with status 0 only if every check holds, with 1 if one does not, and with 2 if it could not judge.
It prints every check with the number of places where it does not hold, and each place by its old id, its
new id and the name of the property, never by a value. Two runs on the same files print the same.

**It judges a store and not a data folder.** Every record that is new in the new store must be a definition
of the Commons' mint. The records that carrying a whole folder over adds beside those, former ids among
them, are faults to it, and it looks at no other file of a folder.

## What it rests on

- It shares nothing with the program that carries a store over: no code, no map of ids, and no word of what
  that program did. It works out from the old store what the new one must hold, and pairs the two by the
  nonces of their events, which are carried as they are.
- It reads both files with plain SQLite, as files that nobody writes, and opens no engine: an engine writes
  beside the file it opens. A store with a write-ahead log, a shared-memory file or a journal beside it is
  refused, since what the log holds would be missed.
- The old format is read by shapes written out here (`src/store/format/former.rs`), since no published
  Ankurah reads it. The new one is read by the types that 0.10.2 publishes.
- `--definitions` is the table that gives each definition the Commons minted, by its id in the old store,
  the id it has in the Commons now. The judge knows the table by its SHA-256 and refuses another, and it
  holds every line against what both catalogs say. The table it knows is kept beside its tests, at
  `src/definitions/definitions.tsv`.

## What it checks

**That the old store is read rightly.** Every blob decodes and encodes back to its bytes; every event's id is
the hash of the event; every record has one creation event, and every other event names parents of the same
record at the generations it says; every head is the events that no other names; every value is of the
kind its property declares, and is what the record's events give. Nothing is attested and no event names an
author. Where one of these does not hold nothing is compared.

**That the new store holds together by itself.** The same, and: the catalog defines every component and every
property in use, each component under a label of its own; every text is what the record's edits give when
they are made again; SQLite finds the file whole; and the tables that fwd's lists are read from say what the
states say, row by row and column by column, with no table and no column named after an id.

**That the two correspond.** Each old event has one partner, with the same nonce, the same time, the partners
of its parents and the same operations in the same order, each with its ids replaced. The memberships that an
event adds beside one another are held as a set, since no reader goes by their order.

- A record's id becomes its partner's: in a reference, in a string of a JSON value that is an id whole, and in
  the scopes a principal serves. A reference to a record that the old store does not hold stays as it is and
  is listed. The key of a code anchor is worked out anew from the anchor.
- A definition of fwd's own is a record like any other. One of the Commons' becomes what the table says.
- The title of a task, a scope and a decision, and a task's `what`, `why`, `done_when`, priority and labels
  stand under the Commons' general components, which the record is a member of besides its own. So do an
  intention's title and description.
- What a message says, what it answers and its thread, who wrote it and when stand under the Commons' components,
  and its project under the component that places a record. When it was edited and by whom stands in a component
  that it is in from its first edit on, and when it was resolved in another. Until then the old store holds
  cleared values there, which say that nothing had happened and are left out: each is counted. A message that was
  resolved has a word for how that came out, which no old value gives.
- An intention's description was a value and is a text. After each event that set it, the text must be what
  the event set.
- Every other value is the same, a task's `hold` among them, and every edit of a text is the same edit.

And at present each record is in the components, at the head, and with the values and the texts that follow,
each value written by the partner of the event that wrote it.

## What may differ

- **Old records without a partner**: the old system's root; the definitions and the kinds of edge that the
  Commons minted; the definitions and declarations of the eighteen properties of fwd's that moved; and the
  record of a conversation that was undone. Each is listed with its reason, and one that holds more than its
  reason accounts for is a fault.
- **New records without a partner**: the definitions of the Commons' present mint. The new catalog must have
  those of every component that fwd writes or that a carried record is in.
- **The order of the rows** in a component's table is counted and listed, and fails nothing.
