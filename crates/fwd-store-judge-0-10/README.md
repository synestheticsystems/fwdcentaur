# fwd-store-judge-0-10

Decides whether a data folder of fwd's whose store was carried over from the format of Ankurah `c8df01cc` to
that of Ankurah 0.10.2 may be used: whether it holds what the old one held, and nothing that the old one does
not account for.

```
fwd-store-judge-0-10 --old <old data folder> --new <new data folder> --definitions <the table>
                     --report <a folder that is not there>
```

It ends with status 0 only if every check holds, with 1 if one does not, and with 2 if it could not judge.
It prints each check that does not hold with the number of places where it does not, and writes the whole
into the report's folder, which it makes; the folder above it must be there. Each run is given a new one, also after
a run that ended with 2, which may leave its folder empty: a report's folder that is there already is refused and
left as it was, since it may hold the files of an earlier run, whose verdict could be taken for this run's. No file of
the report is written over one that came into the folder since, which could be one of the stores by another name: the
run ends with 2. The report cannot stand in one of the two folders that are judged, since both are only read. Two runs
on the same folders write the same report.

| File of the report | What it holds |
| --- | --- |
| `verdict.json` | `passed`, and the SHA-256 that the two stores had when they were read: `old_store_sha256`, `new_store_sha256`. It is written last: a judgement that comes to no end leaves none, but a run that is cut off in the middle of writing it can leave a part of the object, which is no JSON. |
| `record-map.tsv` | every old record that has a partner, with it |
| `event-map.tsv` | every old event that has a partner, with it, their generation and their records |
| `not-carried.tsv` | every old record that is not carried, with the reason, and the id that a definition has in the Commons now. The new store must have a definition of that id only where fwd writes its component, a carried record is in that component or a carried definition names that id, and must have no kind of edge |
| `counts.tsv` | the new records of each kind in each project, and over every project of the kinds that fwd reads so; and the old records and events, those that were carried, those that were not for each reason, and, where there are any, those that should have a partner and have none |
| `report.txt` | the rest: every count, every check with the number of places where it does not hold, and each place by its old id, its new id and the name of the property, the component, the file or the folder, never by a value. A component that is not one of the engine's own is named by its label and its id, since labels can be equal, and for the same reason a property whose column is listed twice or is missing is named with its id. A row that cannot be read is named by its table and its place there: `row 3 of the table thing` is the third in the order of `rowid`, whatever its `rowid` is |

`--version` alone prints the version.

## What it rests on

- It shares nothing with the program that carries a store over: no code, no map of ids, and no word of what
  that program did. It works out from the old store what the new one must hold, and pairs the two by the
  nonces of their events, which are carried as they are.
- It reads both files with plain SQLite, as files that nobody writes, and opens no engine: an engine writes
  beside the file it opens. A folder with a write-ahead log, a shared-memory file or a journal beside a
  database is refused, since what the log holds would be missed. The names decide: a file whose name ends as
  SQLite's do (`-wal`, `-shm`, `-journal`), beside a file of the name without that ending, is taken for one of
  these, whatever the two hold. Beside a project's `anchors.sqlite` in the old folder they are passed over, since
  nothing of it is carried.
- What it says is of the folders it read. It takes the SHA-256 of every file before it opens the stores, and
  looks at both folders once more when everything is read: first at the SHA-256 of every file of both, and after
  that at the names and the permissions in both. Where something was written meanwhile, came or went or was given
  other permissions, or a file that is refused stands beside a database, it ends with status 2, names the place and
  leaves no verdict.
  Of a project's `anchors.sqlite` in the old folder, and of the files that SQLite keeps beside it, only the names
  and the permissions are looked at. The judge takes no lock and cannot see what is written after that last look:
  whoever runs it sees to it that nothing else writes to the two folders, nor to the report's folder while it runs, and
  that nothing puts another folder or a link in that one's place, through which the report could be written into one of
  the two.
- The old format is read by shapes written out here (`src/store/format/old.rs`), since no published
  Ankurah reads it. The new one is read by the types that 0.10.3 publishes.
- `--definitions` is the table that gives each definition the Commons minted, by its id in the old store,
  the id it has in the Commons now. The judge knows the table by its SHA-256 and refuses another, and it
  holds every line against what both catalogs say. The table it knows is kept beside its tests, at
  `src/definitions/definitions.tsv`.
- Its tests judge a folder that the program which carries stores over made of the fixture's folder `migrated`.
  It stands beside that one as the program wrote it, at `crates/fixtures/store-c8df01cc/converted`.

## What it checks

**That the old store is read rightly.** Every blob decodes and encodes back to its bytes; every event's id is
the hash of the event; every record has one creation event, and every other event names parents of the same
record at the generations it says; every head is the events that no other names; every value is of the
kind its property declares, and is what the record's events give. No record has two states, and no membership and no
component's table is listed twice. Nothing is attested and no event names an author. Where one of these does not hold
nothing is compared.

**That the new store holds together by itself.** The same, and: the catalog defines every component and every
property in use, each component under a label of its own; every text is what the record's edits give when they are
made again; SQLite finds the file whole, with no trigger and no view in it; the engine's settings hold the version
of its protocol alone; and the tables that fwd's lists are read from say what the states say, row by row and column
by column, with no table and no column named after an id. In the engine's map of columns every key is as the engine
writes it, no property stands twice for one component, a record's own id has no other column than `id`, and no column
of a component's table is left out. That the map lacks the row of that id is no fault, since the engine writes it when
it opens the table. A column of JSON in which an object gives a key twice is a fault, since a path into it finds the
first value and a parser keeps the last.

**That the two correspond.** Each old event has one partner, with the same nonce, the same time, the partners
of its parents and the same operations in the same order, each with its ids replaced. The memberships that an
event adds beside one another are held as a set, since no reader goes by their order.

- A record's id becomes its partner's: in a reference, in a string of a JSON value that is an id whole, and in
  the scopes a principal serves. A reference to a record that the old store does not hold stays as it is and
  is listed. What a principal serves is the same string to the byte where it names no old record, is no JSON or
  gives a key twice. The key of a code anchor is worked out anew from the anchor, and is the same where the old
  store does not hold its repository.
- A definition of fwd's own is a record like any other. One of the Commons' becomes what the table says.
- The title of a task, a scope and a decision, and a task's `what`, `why`, `done_when`, priority and labels
  stand under the Commons' general components, which the record is a member of besides its own. So do an
  intention's title and description. What moved is found by its name, so an old catalog in which two properties of
  one of fwd's own components have one name is a fault.
- What a message says, what it answers and its thread, who wrote it and when stand under the Commons' components,
  and its project under the component that places a record. When it was edited and by whom stands in a component
  that it is in from its first edit on, and when it was resolved in another. Until then the old store holds
  cleared values there, which say that nothing had happened and are left out: each is counted. A message that was
  resolved has a word for how that came out, which no old value gives.
- An intention's description was a value and is a text. After each event that set it, the text must be what
  the event set. Two old events that set one intention's and of which neither follows the other are a fault: of two
  values the later one stands, and a text would merge the two edits.
- Every other value is the same, a task's `hold` among them, and every edit of a text is the same edit.

And at present each record is in the components, at the head, and with the values and the texts that follow,
each value written by the partner of the event that wrote it.

**That the files are as they must be.** In the place of the old store stands a file that begins with the line
`fwd store: store-0.10.sqlite`, by which a build of fwd tells that the store has moved; what follows the line is
for a person. A project's `checkouts.json` gives no key twice and is the same but for the ids in it, and its
`anchors.sqlite` is not there, nor is a file that SQLite kept beside it, since fwd makes it anew; how many such
files the old folder holds is counted. A project's files are those in a folder below `projects/` whose name has
the form of a UUID, as fwd names it, whether or not `projects.toml` has the project. Every other file is the
same byte for byte, and there is no other. Every folder is there, also one of which nothing is carried, and
there is no other.

Each file and folder has the permissions of what it comes of, the new store and the file in the place of the old one
those of the old store. Not compared are the permissions of the two folders that the judge is given: whoever makes the
new one may keep it closed to others until it has passed.

## What was added

Every record of the new store that no old one became is one of these, and has its creation event alone. Each is
worked out from the old store, and is compared whole: its memberships, its values, its text and its time.

- **The definitions of the Commons' present mint.** The new catalog must have those of every component that fwd
  writes or that a carried record is in, and each one that a carried definition names.
- **The definition of the mark**, a component labelled `migrated`, where the old store does not have it. One that has
  it under another name than `Migrated`, without its property `migration`, a last-writer-wins string, or without the
  declaration of that as one which is not optional is a fault.
- **A former id** for every old record that is of a project and is no former id itself, by which fwd finds the
  record under the id it had. An old record that names no project, or two, is a fault. No former id, those that were
  there among them, leads to two records: by the whole of it in the whole store, where it is no record's id either,
  and by its first eight characters in its project. One that led to no record in the old store leads to none in the
  new.
- **The comment of a hold** for every task whose `hold` has a reason: a message on the task with that reason, by
  whoever has the task or else made it, at the time it was held. An old task on hold is a fault where it names
  neither, or names there a record that is no principal or is not carried.

And a held task that was open or in progress has one event more, after all others, which sets its status to
`on_hold`. No other event is without a partner. What was added bears the time of the old store's latest event, but
for the comments of holds.

## What fwd can read

- fwd lists a kind of record by a read over several components, which passes over a record that is not in all of
  them. So each kind is counted by the components that mark it and by those of its whole read, and the two are the
  same records. Every record that is placed in a project is an intention, a quotation, a repository or a message.
- Every project has a UUID that no other project has. fwd finds a project by it, and opens none where two have it.
- No kind has more than 30,000 records in a project, and none that the daemon reads whole at its start has more
  over all of them.
- The messages that say they were edited, or resolved, are those that some old event edited or resolved.
- In a store of more than 32,766 records, each of the ten properties that fwd selects messages by has a value now in
  some message. Where none ever had one, the engine answers the selection by loading the whole store, and
  fails. A value that was cleared since would do for the engine, and is a fault here all the same.

## What may differ

- **Old records without a partner**: the old system's root; the definitions and the kinds of edge that the
  Commons minted; the definitions of the eighteen properties of fwd's that moved, each with its own component's
  declaration of it; and the record of a conversation that was undone. Each is listed with its reason, and one that
  holds more than its reason accounts for is a fault: one with a second event or in a second component, a definition
  that moved whose event writes more than the definition, and a conversation, which can have many events, that holds
  what was not made for one.
- **What the old store's tables that fwd's lists were read from said**, where it was not what the records' events
  give. Of these the order of the rows alone is compared. The new store's are held to the events, so they are right
  where the two differ, and the difference is neither looked for nor named.
- **The order of the rows** in a component's table is counted and listed, and fails nothing. So are the former
  ids and the comments of holds that stand before what was there.
