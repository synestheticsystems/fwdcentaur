# fwd-store-convert-0-10

For a fwd data folder whose store Ankurah **c8df01cc** wrote, fwd's pin before it moved to Ankurah
0.10.2. A fwd built on 0.10.2 cannot open such a store: a creation event no longer names the system
root, so the id of every record and of every event is another, and the built-in kinds are numbered
anew.

The old store is read with plain SQLite, as a file that does not change, through shapes written by
hand from that revision's sources (`src/carry/c8df01cc`). No crate of that revision is linked.
Nothing is written into the folder.

## Use

In fwd's source, `cargo build --release -p fwd-store-convert-0-10 -p fwd-store-judge-0-10` builds the tool and the
judge that it runs.

Stop the daemon that serves the folder first, and keep it stopped: what is looked at when the tool
starts is no lock. Where the tool is run by itself, and not by `scripts/cutover.py`, run no `fwd` command on the folder
either, from the start of the conversion to its end: a command starts a daemon where it finds none, and can register a
project in `projects.toml` without any. The new folder can lack what such a command wrote, with
nothing said of it (step 6).

```
fwd-store-convert-0-10 --from <data folder> --to <a data folder that is not there>
                       --old-fwd <the build of fwd that wrote it> --judge <fwd-store-judge-0-10>
                       --report <a folder that is not there>
```

makes the new data folder. Nothing gets the name `--to` before all of this is done, in this order:

1. The folder is looked at, its store read, and everything that it becomes worked out. All that the folder itself
   is refused for is known before anything is made but the report.
2. The old build has nothing left to carry over: its `fwd admin migrate` is run for every project and must
   change nothing. No later build has that command. It writes where it changes something, so it runs on a copy of
   the folder, with a daemon of its own and an environment that names nothing outside the copy. The copy
   is without `daemon.toml`, by which its daemon would listen where the folder's own did, to whoever still waits
   for that one. It holds all that the store does, so it is removed before the run goes on, and a run that leaves
   something of it fails. A call that still runs when `--old-fwd-timeout` seconds have passed, 300 where that is not
   given, gave no answer, and none is run twice: a run that begins anew makes another copy.
3. The new store is written and read back, and the other files are laid beside it.
4. The judge passes the new folder, having read these two stores, and its maps are the ones made here. It is a
   program of its own that shares nothing with this one. It has no time limit: one that hangs is waited for until a
   signal ends the run, which then leaves nothing but its report, as below.
5. A copy of the new store is left in the report, for what looks into the store as it was made: a daemon writes
   into the one that it serves.
6. The former folder is as it was: every file has the SHA-256 it had, and nothing has a database of it open. The
   folder is looked through for that before its files are read again, and once more after, then by their names
   alone. What is written into a file after it was read, with no new name beside it, is not seen, and what is
   written once that last look has begun need not be.

A run that fails, or that SIGINT, SIGTERM or SIGHUP asks to end, leaves nothing but its report: it kills every
program that it started, waits without a limit until each is gone, and removes what it made. Where something of that
cannot be removed, the run says so and names the place. It looks for such a signal for the last time right before the
new folder gets its name: one that comes after that look no longer ends the run, which then ends well. A run that
is killed can leave the copy at `<to>.check-<its process's id>`, with a daemon on it, the new folder as far as it came
at `<to>.partial-<its process's id>`, and in the report a copy of the store, or a file whose name ends in `.draft`.

While a conversion runs, nothing else may write to `--to`, to those two names beside it or to the report's folder, nor
put something else in the place of one of them, and no other run may be given one of these paths: the tool goes by their
names, and can write into, rename or remove what has the name by then.

```
fwd-store-convert-0-10 survey --from <data folder> --report <a folder that is not there>
```

does the first of these steps alone.

## The new folder

| File | Is |
| --- | --- |
| `store-0.10.sqlite` | the new store, one file with no write-ahead log beside it |
| `store.sqlite` | a text file, the signpost, whose first line is `fwd store: store-0.10.sqlite`. A build of fwd on the former format fails when it opens it, and one on Ankurah 0.10 knows by it where the store is |
| `projects/<project>/checkouts.json` | the former file with the new id of each scope that it names. One that names nothing in the store stays, and the report says so |
| `projects/<project>/anchors.sqlite` | not there, nor what SQLite keeps beside it: it is a cache, which fwd makes again |
| every other file | the same |

`<project>` is the UUID by which fwd calls a project's folder. In a folder of any other name below `projects/`,
files of those two names are nothing of fwd's and stay the same.

Each file and folder has the permissions of the former one.

## The report

Its folder can be read by its owner alone. It names records by their ids and says how many there are of
what. Beside the UUIDs of the projects and the names of components and properties, it holds of what a record says
three things: each word under a property that fwd reads one of a fixed set
from, now or in an earlier event, whatever string stands there; what the old build answered, in `old-build.txt`,
where it had something left to carry over; and the copy of the store.

While it runs, the tool writes into no file that stands in that folder already, since one could be a link to the
former store. Each of its own texts is written into a file made new, `<name>.draft`, which then takes the name from
whatever has it. Where something stands under the name of a draft, of `judge.txt`, of the copy of the store or of its
checksum, the run fails and leaves that as it is.

| File | Holds |
| --- | --- |
| `report.txt` | what the store holds, what is carried and what is not, the records of each kind in each project as they are and as they will be, the holds, the messages, and whatever was met that is carried and should be known of |
| `record-map.tsv`, `event-map.tsv` | the new id of every record and every event that is carried |
| `not-carried.tsv` | every other record, with the reason, and the id that the Commons gives for it now, if it gives one. The new store has a definition of that id only where fwd writes its component or a carried record is in it, and no kind of edge |
| `counts.tsv` | the counts that a judgment of the conversion makes too |
| `refusals.txt` | where the run failed, each thing it failed for. Where the folder itself is refused the tables are not there |
| `old-build.txt` | what the old build answered for each project, and how its daemon started and ended |
| `definitions.tsv` | what became of the definitions that the Commons minted, as the judge is given it |
| `judge/`, `judge.txt` | the judge's own report, and what it printed |
| `store-0.10.sqlite` | the copy of the new store, with its SHA-256 in `store-0.10.sqlite.sha256`. They are there only after a run that ended well |
| `run.txt` | the SHA-256 of this program, of the old build, of the judge and of the two stores, and how long each step took |

The first five and `definitions.tsv` are the same files from every run on the same folder. The store is the same
too, record for record and row for row, and byte for byte but for eight: SQLite counts its own writes at bytes 24
to 27 and 92 to 95 of the file, and how many there are goes by when it took the write-ahead log in. So its
SHA-256 shows whether somebody changed the file since, and not whether another run would make the same store.

## What is refused

A folder:

- without `projects.toml`;
- without a database at `store.sqlite`: with nothing there, or a file that is no database, such as
  the text file a converted folder has there;
- with something at `store-0.10.sqlite` too;
- with a file named as SQLite names a write-ahead log, a shared-memory file or a journal (`-wal`, `-shm`,
  `-journal`): a daemon serves it, or the last process to open that database did not close it, and the newest
  writes would be missed. Those beside the cache of a project's anchors are passed over, since that is not
  carried;
- with a project's own store, `projects/<project>/project.sqlite`, or any other Ankurah store;
- with anything that is neither a file nor a folder, a link among them;
- with an index of projects that does not read, or a file of checkouts that is no JSON, or that names a record that
  is not carried;
- where a folder to make is there already, or lies in another of the run's or around it.

A store:

- that lacks one of the engine's tables, records a protocol version other than 1, or holds a table
  that the engine registered for no component;
- with a blob that does not encode back to its own bytes once decoded, or an event stored under
  another id than the hash of what was decoded. This is what shows, on every run, that the shapes
  written by hand are the store's;
- whose parts disagree: an event without its record or its parent, a head that is not the record's
  last events, a membership that no event adds, a component whose table lacks the row of a record that is in
  it or has another, a definition that lacks a value, a present value that is not what the last write of it
  gave or that names another event as that write. The refusal says each sort of fault once, with the first
  one met and how many more there are.

A store of fwd's:

- with a record in a component that no build on the former pin had; with a present value that is not one of
  the words fwd reads there, while a word that earlier events alone hold is listed and refuses nothing;
- that lacks one of the definitions that the Commons minted;
- with a record that is not carried and holds more than it is left behind for, which would be lost: a definition
  or a kind of edge that the Commons minted, with a second event; the definition or the declaration of a property
  that moved, with a second event or with anything else in its first; the declaration by which a component has, under
  the name of a property of its own that moved, one that was not made for it; or an undone conversation that is in
  another component too or has an event that writes what was not made for a conversation;
- with a record of no kind that fwd writes, or of two; one that names no project that is carried, or two;
- with a task on hold whose reason is blank, or whose assignee, or who made it where it has none, is no principal,
  or a message that says already that it is such a reason;
- that lacks one of fwd's own properties under which the conversion writes what it adds, or has it as another
  kind of value: a store that never had a former id is one. Or whose component labelled `migrated` is not fwd's;
- with a record that no list of fwd's would find once it is carried, or that fwd could not read: a task
  without a title or with labels that are no array of strings, a message without an author, a time or a text, an
  intention, a quotation or a repository whose project another component names and its placement does not;
- with more than 30,000 records of a kind in a project, or, of the kinds that the daemon reads over all
  projects at once, in all of them together, what the conversion makes among them: no read selects more than
  32,766;
- of more than 32,766 records in which no message holds a value now for one of the properties by which fwd
  selects messages: where none ever held one, Ankurah puts such a selection aside and loads the whole store.

What a translation refuses, since no rule says what it becomes:

- an event that is attested or has an author, one that adds a record to no component or to one twice, one
  of which nothing is left, and one with a change of another backend than Ankurah's two;
- a value under what is no property, or of another kind than its property's; JSON that `serde_json` would
  write in other bytes or does not read, but for JSON kept as text in which no record's id is seen, which is carried
  as it is; JSON that has a record's id for a key. An id that is spelt with an escape is not seen in a text that
  `serde_json` does not read, nor in what a member that is given twice holds before the last time;
- a component, a property, a reference or an id in a value, a plain string among them, that names a record that
  is not carried, as a declaration does by which a component has another's property that moved, under any other
  name than that of a moved property of its own; a reference to a record that is not there, unless the plan names
  it;
- a value that stands because its event has the greatest id of several at one generation, where by the new ids
  the value of another of them would stand. The refusal names both events. The ids are a function of the store,
  so a second run refuses it too, and one more write of that property settles it. Where the new ids leave the
  same event the greatest, the value is carried;
- a string that becomes a text where two events set it and neither follows the other, or where one event
  sets it twice or beside a change of a text;
- of a value that a component comes with: a write of it that neither follows the first nor comes before it;
  something said of it before it is there; its being cleared, where the plan says that it cannot be; and a
  present one where another property is not what the plan says it must be;
- a record whose state is attested or holds a buffer of another backend than those two.

All of it is looked for before the store is refused, and the refusal says each sort once, as above.

## What becomes of an event

`carry::translation` gives, for a store that was read and a plan, every event as one of Ankurah 0.10.2, and
the new id of each record and event. It writes no store. An event keeps its nonce, its time, its place
among the others and the order of what it does. What the format forces is changed: a creation event names
no system root, an unknown author has another number, and so every id is another, wherever an event names
a component, a property, a record or a parent. A record's id inside a JSON value is changed where a string is
that id and nothing else, and an event's stays there and is counted. An id in running text stays as it was
typed.

The plan (`carry::translation::plan`) says what must be known of one application's store: which records are not carried,
which definitions another takes the place of, which properties' values move, a last-writer-wins string to a
collaborative text among them, which components an event adds beside another or with the first value of a
property, which strings hold ids, and which ids name nothing. Where values or a component go is given by the new id, or by the old one of a
definition that is itself carried, whose new id is known only once it is translated.

A component can also come with a value, such as the time of an edit: a record is in it from the event that
first gives the value on, and not before. The old store cleared such values from the start on nearly every
record; those entries are left out, since the component's absence says as much, and are counted.

fwd's own plan (`fwd::plan`) moves six properties of a task, the titles of a scope and of a decision, and ten
of a message to the Commons' components and to fwd's `placement`. What becomes of each definition that the
Commons minted stands in `src/fwd/commons/definitions.tsv`, which was made by comparing the mints of the two
commits, and which is refused if the linked Commons is not of the second. The definitions of properties that
moved are not carried, nor is a record of a session's conversation that was undone. The entries of a hold stay as
they are.

An id is a hash of what is written, so everything is written the same way every time: a text that the
conversion writes itself has a writer of a fixed number, no clock is read, and a store is translated twice
and refused where the two differ.

## What is added

`fwd::added` makes what no old event says. Every record that a person, a text or another session can have cited
by its id gets a former id, by which fwd finds it still: all that belong to a project but the former ids that are
there. A task on hold said why in a field, and now a comment does: one for each hold that stands, in the reason's
own words, by who the task is assigned to or else by who made it, at the time that it was put on hold, and in the
component `migrated`, which says that a conversion wrote it. Its definition is made where the store has none. A task
that was open or in progress gets the status on hold too, in one event more. A hold that ended gets no comment, nor
does a reason that another replaced: each stays in its event, and the report counts them.

A nonce of these is a hash of what the event is about, and the time of all but the comments is the greatest that
an event of the old store bears, so a second run makes the same ones.

## The order of rows

Ankurah's SQLite engine writes a record's row in the table of each of its components anew at every write,
and a selection from one component comes in the order of that table. The order cannot be worked out from the
events, so it is read from the old tables, and one order that agrees with all of them is made before
anything is written (`carry::new_store::row_order`). Where two tables contradict each other, the record whose
last event the store wrote first goes next, and the report names it with its tables.

## The new store

Ankurah's published engine writes it (`carry::new_store`): it is given the events and works out every state
anew. The definitions of the Commons' components come first, those that fwd writes whatever records the store
has, then the store's own definitions, and then every other record, in the order the old store first wrote
them. The engine names a component's table and its columns once, at their first use, and names them by an id
where it finds no definition. Then each record's rows are written anew, in the order of rows, from the state that
the store holds, which stays as it is to the byte: Ankurah's own tool takes a store only where each state is the
one that a replay of the record's events gives. That tool replays events by their ids where they did not know of
each other, and the import gives them by generation and, within one, in the order the old store wrote them, so a
text that two of them changed can come out in other bytes. The state of a record whose events the two orders put
differently is therefore the one that a new node, in memory, gives when it has them in the tool's order
(`carry::new_store::replay`), and its events stay in the order they were imported in. What is added comes last, the
comments in the order of their holds' times: a list that goes by a table has them after what was there.

In the catalog a component of fwd's own has the name that the old store gives it, or, for the `migrated` that the
conversion makes where the old store has none, the name `Migrated`; one of the Commons' has the name that the Commons
gives it. The first start of a build sets the names that its own models have, as it would after any renaming of a
model. The component labelled `message` is the one case: the conversion leaves it the name `Message`, and the first
start makes that `MessageRouting`.

The store is then read back through the engine. It must hold the events that were written and no others, each
record with the head and the components that its events give, and as many records and events as were counted
from the old records and the holds; every state must decode, and every value name the event that wrote it; and
no table or column may have an id for its name. The events of each record are also replayed in a new node, in
memory and in the order in which Ankurah's own tool replays them, and what the record holds must be what that
gives, byte for byte. So a store is refused here that the tool would refuse, for a text that says the same in
other bytes too. The refusal names the record and the backend. A warning of Ankurah's while it writes or reads
fails the run. At the end SQLite checks the file, which is then the whole store: no write-ahead log is left
beside it.

## Where things are

| | |
| --- | --- |
| `src/carry` | reading a store of one format, translating its events to another, and writing the new store. It names nothing of fwd's or of the Commons': what must be known of fwd's store is given to it as data |
| `src/fwd` | what must be known of fwd's store: what it kept (`former`), what the Commons has (`commons`), the plan, what is added (`added`), and what the new store will hold (`expected`) |
| `src/files.rs` | the files that a run is given and makes: what a data folder must be, what becomes of its files, and the folders a run makes beside it (`files/folder.rs`), and what is true of any SQLite file (`files/sqlite.rs`) |
| `src/programs.rs` | the programs that a run is given and starts: that the old build has nothing left to carry over (`programs/old_build.rs`), and what is required of the judge (`programs/judge.rs`) |
| `src/run.rs`, `src/stop.rs` | the steps of a run, in their order, and how it is asked to end |
| `src/report.rs` | the files of the report, and what it says to a person (`report/text`) |
| `src/testing.rs` | what the tests of several modules run on and with |

The tests read the folders in `crates/fixtures/store-c8df01cc`, whose README says what each holds. In the place of
the old build and of the judge they run the scripts in `tests/stand-ins`. Those in `tests/joined` run the judge and
fwd themselves, which they have cargo build first, and a stand-in for the old build alone. What the new store holds is
held to fwd's own code, in the tests beside what writes it.
