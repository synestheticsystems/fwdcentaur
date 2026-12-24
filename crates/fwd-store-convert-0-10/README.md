# fwd-store-convert-0-10

For a fwd data folder whose store Ankurah **c8df01cc** wrote, fwd's pin before it moved to Ankurah
0.10.2. A fwd built on 0.10.2 cannot open such a store: a creation event no longer names the system
root, so the id of every record and of every event is another, and the built-in kinds are numbered
anew.

The old store is read with plain SQLite, as a file that does not change, through shapes written by
hand from that revision's sources (`src/carry/c8df01cc`). No crate of that revision is linked.
Nothing is written into the folder or beside it.

## Use

Stop the daemon that serves the folder first, and keep it stopped: what is looked at when the tool
starts is no lock.

```
fwd-store-convert-0-10 survey --from <data folder>
```

prints how many records and events the store holds, how many records are in each component, and the
words under each property that fwd reads as one of a fixed set, or says why the folder is refused.

## What is refused

A folder:

- without `projects.toml`;
- without a database at `store.sqlite`: with nothing there, or a file that is no database, such as
  the text file a converted folder has there;
- with something at `store-0.10.sqlite` too;
- with a write-ahead log, a shared-memory file or a journal in it: a daemon serves it, or the last
  process to open that database did not close it, and the newest writes would be missed;
- with a project's own store, `projects/<project>/project.sqlite`, or any other Ankurah store;
- with anything that is neither a file nor a folder, a link among them.

A store:

- that lacks one of the engine's tables, records a protocol version other than 1, or holds a table
  that the engine registered for no component;
- with a blob that does not encode back to its own bytes once decoded, or an event stored under
  another id than the hash of what was decoded. This is what shows, on every run, that the shapes
  written by hand are the store's;
- whose parts disagree: an event without its record or its parent, a head that is not the record's
  last events, a membership that no event adds, a definition that lacks a value, a present value that
  is not what the last write of it gave or that names another event as that write. The refusal says
  each sort of fault once, with the first one met and how many more there are.

`Survey::require_known` refuses what a conversion has no translation for, by lists it is given: a
record in a component that is not among them; a present value that is none of the words given for its
property, while a word that earlier events alone hold is listed and refuses nothing; and a record
that `placement` places and that carries none, or more than one, of the components that say of which
kind a placed record is.

## Where things are

| | |
| --- | --- |
| `src/carry` | reading a store of one format to write it in another. It names nothing of fwd's or of the Commons': what must be known of fwd's store is given to it as data |
| `src/folder.rs` | what a data folder must be, and the folders a run makes beside it |
| `src/account.rs` | what `survey` prints |

The tests read the folders in `crates/fixtures/store-c8df01cc`, whose README says what each holds.
