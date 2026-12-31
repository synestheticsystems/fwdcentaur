# Finishing or undoing the switch to Ankurah 0.10 by hand

`cutover.py --hop ankurah-0.10` undoes what it switched when it fails, or is stopped by a signal, before the
new daemon has answered. After that it leaves the new pair in place. When it is killed outright (SIGKILL, a
crash, a power cut) it undoes nothing, and an undo can fail too. What it said last tells which it was:

| It said | What stands on this Mac | Go on at |
| --- | --- | --- |
| that a path `exists already`, or that one `is missing, so there is nothing to go back to`; or, on a line with no time before it, another reason not to begin, such as `does not run` or `no daemon answers through` | What stood there before the run, which began nothing. | [When a run refuses to begin](#when-a-run-refuses-to-begin) |
| `nothing was changed, and the daemon was not stopped`, or `nothing is switched over` | The folder and the `fwd` from before the run. | [When a run undid itself](#when-a-run-undid-itself) |
| `done`, and before it a line that begins `to read` | The pair that the run was to put in place, with its daemon at work. | [Check what the daemon hosts](#check-what-the-daemon-hosts), which says what each such line means |
| `FAILED AFTER THE SWITCH` | The pair that the run was to put in place, with its daemon at work unless the script says that it has ended. | [When it failed after the switch](#when-it-failed-after-the-switch) |
| `converting` one folder `into` another, and nothing after it for a long time | The folder and the `fwd` from before the run, with no daemon. The run is at work and holds both locks. | [When the conversion does not end](#when-the-conversion-does-not-end) |
| `THE UNDO FAILED`, or none of these, since it was killed | The screen does not say. | Steps 1 to 3, which follow, and then [a kill during `forward`](#a-kill-during-forward) or [during `back`](#a-kill-during-back) |

In every case [name the paths](#1-name-the-paths) first. `cutover.py --help` numbers the steps that the tables
below name. The locks go with the script's process, so any `fwd` command may meanwhile start the daemon of
whichever build is installed on whichever folder is in place. A build on the other build's folder refuses it
and leaves its store as it was; the old build tries for about thirty seconds first.

**After a kill, or an undo that failed, the step is not told by the last line on the screen.** Between two of
its renames the script has the original folder at `<data>.ankurah-0.10`, the very name a finished conversion
has, and it says nothing until after the second. So do the three things that follow before anything else, in
this order.

## 1. Name the paths

Each command below is pasted into the shell in which these are set. `new_fwd` and `backups` are what
the run was given as `--staged` and `--backups`, and `scripts` is the folder of `cutover.py`.

`data` and `fwd` are the ones that the run names in its first line, after `the data folder is` and
`the installed fwd`. They need not be the standard ones that stand below: the run takes them from `--data-dir`, or
else from an `FWD_DATA_DIR` that its shell had, and from `--installed`. The same line names `the runtime folder`: set
and export `FWD_RUNTIME_DIR` to that one.

Give each as a whole path, from `/` on. The first line leaves the folder in which the shell stands, since a
command of `fwd` looks up the project of that folder and ends with an error where it cannot be told. So a command
of `cutover.py` that is run again in this shell needs a whole path for each of its options too.

```sh
cd /
data="$HOME/Library/Application Support/fwd"
fwd="$HOME/.cargo/bin/fwd"
new_fwd="<new fwd>"
backups="<backups>"
scripts="<scripts>"
export FWD_DATA_DIR="$data"
unset FWD_PROJECT FWD_AS FWD_SCOPE
```

## 2. End what still runs

What the script started can outlive it.

```sh
ps -axww -o pid=,command= | grep -F -e cutover.py -e "$data" -e "$backups" -e "admin backup" | grep -v -F grep
```

- `cutover.py` with this run's folders: the script is not dead. Everything here waits until it is. Where
  it goes on because the conversion does, see [there](#when-the-conversion-does-not-end). One that names other
  folders, as its test does, is left alone.
- `fwd admin backup`: let it end, or `kill` it. It opens each file by its path and takes no lock, so one that copies
  while the folders are exchanged, by the script or by hand, can hold files of both. Its line does not name the
  folder that it copies, which is why the script itself does not look for one: see that none of `$data` runs, one
  that a schedule starts among them. One of another folder can be left alone.
- The converter (`--from "$data"`): let it end, or `kill` it once and wait until it is gone. It then
  removes what it was making, and ends the judge and the daemon it had started. Only if it does not
  end is it killed with `kill -9`. After that, or where it was killed before, these are ended one by one:
  - the judge (`--old "$data"`);
  - a daemon whose `--data-dir` lies in `<data>.ankurah-0.10.check-<pid>`, the converter's copy.
- A daemon whose `--data-dir` is `$data` itself is the installed build's. It stays, but where it never answers and
  keeps a `forward` from being undone: [there](#undo-forward) it is ended. Where there are two, a command started
  one of them through another runtime folder: that is the one whose process `"$fwd" daemon status` does not name.
  `kill` it, and wait until it is gone.
- A daemon whose `--data-dir` is `$data.c8df01cc` or `$data.ankurah-0.10` was started by a command that looked into
  a folder that rests. `kill` it, and wait until it is gone: were that folder put in place under it, two daemons
  would have one store open.

## 3. Look into each folder

Go by what a folder's `store.sqlite` begins with, and never by the folder's name.

```sh
for folder in "$data" "$data.c8df01cc" "$data.ankurah-0.10"; do
  [ -d "$folder" ] && { printf '%s: ' "$folder"; head -c 15 "$folder/store.sqlite"; echo; }
done
for binary in "$fwd" "$fwd.c8df01cc" "$fwd.ankurah-0.10" "$fwd.incoming"; do
  [ -e "$binary" ] && shasum -a 256 "$binary"
done
```

- `SQLite format 3` is **the original. No command of this file removes it**, whatever name it has.
- `fwd store: stor` is a converted folder. It is moved aside and never removed: a daemon can have
  served it, and then what was written to it is nowhere else.
- Anything else is a state this file does not know. Change nothing, and ask.

Which build a binary is, its SHA-256 says: `forward` printed those of the installed and the staged
`fwd` before it changed anything, and `back` those of the installed and the resting one.

## When a run refuses to begin

It changed nothing, and the daemon was not stopped. Most of its reasons say themselves what is to be mended:
that a program `does not run`, that `no daemon answers through` the runtime folder, that this folder or the installed
`fwd` `lies in a folder that this run moves`, or what is wrong with the folder for the report. Mend that, and run
the same command again. Where one lies in such a folder, the command is given its new place, outside `$data`,
`$data.c8df01cc` and `$data.ankurah-0.10`, as the `--runtime-dir` or the `--installed`. Where the script goes on with
`name a folder for the report that does not`, only the `--report` is taken: give another.

A `back` that says `no daemon answers through` the runtime folder begins once any `fwd` command has started the daemon.
Where no command gets the new build's daemon to answer, since it does not start or hangs as it starts, the way back is
to [undo `forward`](#undo-forward), which also says how a daemon that hangs is ended.

It is another matter where it says that a path `exists already`, or that one
`is missing, so there is nothing to go back to`. An earlier run has left the names so, and the folder that it
speaks of can be the original, `$data.c8df01cc` as well as `$data.ankurah-0.10`. Move nothing and remove nothing
before the look of [step 3](#3-look-into-each-folder). Then go by the first row that fits what it shows:

| The look shows | What that is | What is done |
| --- | --- | --- |
| the original at `$data`, the old `$fwd`, and the new binary at `$fwd.ankurah-0.10` | A `back` that is done, or one whose undo was cut off as it began: then a link to the old `$fwd` is at `$fwd.c8df01cc` too. | Nothing, or [go forward again](#going-forward-again-after-back). If it was a `back` that refused, the pair that it goes to is in place already. |
| the original at `$data`, the old `$fwd`, and a converted folder at `$data.ankurah-0.10` | A `forward` that undid itself, or that was killed before it exchanged the folders. | If it was a `back` that refused, nothing: the pair that it goes to is in place already. If it was a `forward`, [move the converted folder aside](#move-a-converted-folder-aside), and run it again with another `--report`. |
| the original at `$data` and the old `$fwd`, with neither a folder nor a binary under another name but `$fwd.incoming`, at which the script stopped. The look does not list it where it is a link that leads nowhere. | What `forward` calls its copy of the staged `fwd` until that is installed. This one was left by a run that was cut off, or another program put it there. | Give it another name, as with `mv -i "$fwd.incoming" "$fwd.set-aside"`. If the run was given this very path as `--staged`, give it the new one. Then run `forward` again. |
| the converted folder at `$data`, and the new `$fwd` | A `forward` that is done. | Do not run `forward` again. Make [the check](#check-what-the-daemon-hosts). If it was a `back` that refused, clear the name that it speaks of as for [going forward again](#going-forward-again-after-back), and run `back` again. |
| the converted folder at `$data`, and the old `$fwd` | A `forward` that was cut off between the folders and the binary. | [Finish `forward`](#finish-forward) or [undo `forward`](#undo-forward), then [the check](#check-what-the-daemon-hosts). |
| the original at `$data`, and the new `$fwd` | A `back` that was cut off so. | [Finish `back`](#finish-back), then [the check](#check-what-the-daemon-hosts). |
| anything else | | Change nothing, and ask. |

## When the conversion does not end

Between `converting` and the end of the converter the script says nothing, so silence is no fault. Neither the
converter nor the judge has a limit: one would end a judge that is right and only slow, on a Mac that is busy.
Meanwhile no command of `fwd` is answered. So look twice, a minute apart, from another terminal in which the
[paths are named](#1-name-the-paths):

```sh
ps -axww -o pid=,time=,command= | grep -F -e "--from $data" -e "--old $data" | grep -v -F grep
```

It lists the converter (`--from`) and, once that has made the new folder, the judge (`--old`), each with the
processor time it has used. While the judge is listed go by its line alone, since the converter only waits for it.

- Its time has grown by seconds: it works. Wait.
- The converter is alone, and its time has hardly grown: it can be waiting for the old build, which it calls on its
  copy of the folder. Each of those calls has 300 seconds. Look again after that.
- The time still stands, or the judge's does: it hangs. End the run by one Ctrl-C in its terminal, or by one `kill`
  of the `cutover.py` that the command of [step 2](#2-end-what-still-runs) lists. The script passes that on, the
  converter ends the judge and clears away what it made, and [the run undoes itself](#when-a-run-undid-itself).

Do not end the judge or the converter instead. A judge that is killed is told as a conversion that failed. So is a
converter that is ended by a plain `kill`, with the words `the run was asked to end before it was done`, though it
clears up; and one that is killed with `kill -9` leaves the judge and a daemon at work. Only where the converter has
not ended some minutes after the script said that it waits for it does a second signal to the script kill it: what
that leaves is told in the row for `which killed the hop's tool`.

## When a run undid itself

It says so: `nothing is switched over`, or, where it ended before it stopped the daemon,
`nothing was changed, and the daemon was not stopped`. The data folder and the installed `fwd` are those from
before the run, but for a `fwd` that another program installed meanwhile, which has a row of its own. So nothing is
to be undone by hand, and any `fwd` command starts the installed build's daemon. What the script says before those
words names the reason. Look it up here, do what its row says, and only then run the same command again, from its
start and with a daemon that answers.

A `forward` that is run again is given another `--report`, and
[the converted folder is moved aside](#move-a-converted-folder-aside) first if one is at
`$data.ankurah-0.10`. A `back` has no converter and makes no backup, so only the rows marked `either` are for it.

| It says | Which run | What that means, and what is done |
| --- | --- | --- |
| the daemon `was asked to stop, and its process is still there` | either | Both locks are released and nothing is backed up or converted. The script does not signal the daemon. Under load it can need long to end: `ps -p <pid>`, with the id that the script names, shows whether it is still there, and `--stop-wait` gives it more than 300 seconds. If it never ends, `kill <pid>`, and after that `kill -9 <pid>`, which can leave a write-ahead log. A `forward` refuses that: [fold it in](#fold-in-a-write-ahead-log) first. |
| no `fwd daemon stop` `is known to have reached the daemon` | either | The daemon serves as before. It can be sound and only slow to answer, so do not `kill` it for this. Run the same command again when the Mac is less busy. |
| that the daemon that answers `does not name --data-dir` with the data folder | either | The runtime folder is that of another data folder's daemon, or a command that had an `FWD_DATA_DIR` of its own started one through this one. The script did not stop it. Give the run the `--data-dir` and the `--runtime-dir` that belong together, or end that daemon by `"$fwd" daemon stop`. Any `fwd` command starts the data folder's then. Run the same command again. |
| the data folder, or the one that is to take its place, `is served through another runtime folder` | either | A second daemon has the folder open. A command that had a `TMPDIR` or an `FWD_RUNTIME_DIR` of its own started it, maybe to look into the resting folder, and the script's locks do not hold it off. End the process that the line names, and no other: `kill <pid>`, once, and wait until `ps -p <pid>` lists it no more. Then run the same command again. If a second daemon is there again, a session still has that variable: find it first. Where the line begins with `to read`, the next row holds too. |
| of such a daemon, that `where it began after this run had exchanged the folders it goes on serving` another folder, or that `where it began before the folders were put back it serves` another | either | The folders were exchanged back, and that daemon was at work meanwhile. Which folder it serves is told by the store that it has open: `lsof -wnP -p <pid>` lists that file, with `sqlite` in its name, by the name that its folder has now. End the daemon before any other command of `fwd` is run. If its store is in `$data`, it began before the folders were exchanged, and what was written through it is where it belongs. If not, what was written through it is in that other folder, and nowhere else. Only each project's `checkouts.json` it wrote by the path that it began with, which is in `$data`: [look after the checkouts](#look-after-the-checkouts). |
| of such a daemon, that `it serves the folder that is put back at` the data folder's path | either | A command looked into the folder at rest, and that folder is `$data` again. The daemon has its store open, though its command line names the folder by the name that it had: neither a daemon that a command starts nor the next run's look among the processes meets it. End it before any other command of `fwd` is run. What was written through it is in `$data`. |
| whether another daemon serves the folders, that it `is not known, since the look for one gave no answer` | either | The undo was done for all that. Make the look of [step 2](#2-end-what-still-runs) before any command of `fwd` is run, and end what it lists on `$data`, `$data.c8df01cc` or `$data.ankurah-0.10`. |
| `the bootstrap lock at` a path `is held by another process` | either | Another command was starting a daemon, or looking for one, for more than 60 seconds. The daemon was not stopped. Run the same command again. |
| that another daemon `took the place of the one that was looked at` | either | The daemon ended between the script's first look and its lock, and a command started the next one. That one was not stopped, and serves as before. Run the same command again, which looks at it anew. |
| `the lifetime lock at` a path `is held by another process` | either | The daemon ended as it was asked to, and another took its place before the script could. `pgrep -fl 'fwd daemon serve'` lists it. If `"$fwd" daemon status` answers, that is the installed build's daemon on the folder from before: run the same command again. If it does not answer, it can still be opening its projects, and a `kill` would cut that off: ask again for some minutes. Only if it never answers, `kill` the one that names this run's runtime folder. |
| `the daemon it started exited with status` a number above zero, or `the daemon it started did not answer within` so many seconds | either | The build that was to come could not open its folder, or was too slow. The pair from before is in place again. The reason is at the end of the `daemon.log` that the script names in its last lines: in `$data.ankurah-0.10` after a `forward`, in `$data.c8df01cc` after a `back`. Read it before you run anything again. A command can have written to that folder: [look for what a command wrote](#look-for-what-a-command-wrote) there first. Neither folder is removed, and `$data.c8df01cc` is the original and keeps its name. If the daemon was only slow, run the same command again when the Mac is less busy: `--start-wait` gives it more than 120 seconds. If it refused its folder, the next run ends the same way: ask first. |
| of that daemon, that it `exited with status -15`, `exited with status -9` or with another number below zero | either | A signal ended it, and the number is the signal's. -15 is a plain `kill`: most likely a session ran the `kill` line that a waiting `fwd` command prints while the daemon opens its projects. -9 is a `kill -9`, by a person or by a Mac that is short of memory. With these two the folder has no fault, and the log gives no reason. The pair from before is in place again. Tell the sessions not to run that line, [look for what a command wrote](#look-for-what-a-command-wrote), and run the same command again. With any other number the daemon broke off by itself: read its log as in the row above, and ask first. |
| of that daemon, that it `exited with status 0` | either | It ended in order before the script had an answer from it, and neither folder has a fault. The `daemon.log` that the script names in its last lines says near its end what had it stop: `stop requested`, which is a `fwd daemon stop`, or a `fwd daemon start` or `fwd ui` that was to change on which network the daemon listens (`--lan`, `--loopback`); `terminated`, which is a plain `kill`; or `another daemon holds the lifetime lock`, with which it did not begin. The pair from before is in place again. Either way a daemon can have served that folder, this one or the one that had the lock, so a session can well have written to it, and it is not removed: [look for what a command wrote](#look-for-what-a-command-wrote) there. See that no session runs one of these commands until the next run is done, and run the same command again. |
| of a `store.sqlite-wal` or a `store-0.10.sqlite-wal`, that it `belongs with its database` | either | The daemon that the script started was ended before it had begun to listen, or was killed, and did not fold its newest writes into the store beside that file. This is no fault. Neither of the two is moved, copied or removed without the other. After a `back` they are in `$data.c8df01cc`, the original, and stay there: the daemon that the next `back` starts folds the log in. |
| a command of `fwd` `had not ended after` so many seconds | either | A command that the script runs can hang under load. The script gives one that only reads 300 seconds and makes it three times (`READ_LIMIT` and `READ_TRIES` in `cutover_run/system/programs.py`), and the backup 1800 seconds, once (`BACKUP_LIMIT` in `cutover_run/steps/directions.py`). If it was the backup, [clear a stopped backup](#clear-a-stopped-backup). Then run the same command again. |
| a command of `fwd`, or `ps`, that it `failed:` | either | It ended with an error, and its own words follow. One that only reads was made three times. Where it was the backup, `fwd` has removed what it had begun. Mend what the words name, such as a full disk or a `--backups` folder that cannot be written to, and run the same command again. If it ends so a second time, ask. |
| `received SIGINT`, `received SIGTERM` or `received SIGHUP` | either | A Ctrl-C, another program or a terminal that was closed ended the run. If that was during the backup, [clear a stopped backup](#clear-a-stopped-backup). Then run the same command again. |
| the same, or that the conversion was cut off by a signal, `which killed the hop's tool` | `forward` | The converter had no time to clean up, and refused nothing. A second signal to the script killed it, or a `kill -9` of the converter alone, by a person or by a Mac that is short of memory. What it had started can still be at work: end that first, as [step 2](#2-end-what-still-runs) says. Then do what the [row for step 5](#a-kill-during-forward) says. Where the script says that `the conversion was cut off by` another signal than SIGKILL, the converter broke off by itself, and the next one can do the same: clear what it left in the same way, but ask before you run `forward` again. |
| `the run was asked to end before it was done` | `forward` | Another ended the converter alone, by a plain `kill`. The converter cleared away what it was making, and refused nothing. Run `forward` again, with another `--report`. |
| `store.sqlite-wal is beside a database`, or `-shm` | `forward` | The last daemon was killed and did not fold its newest writes into the store, so the converter refuses the folder. [Fold in the write-ahead log](#fold-in-a-write-ahead-log). |
| `store-0.10.sqlite are both there`, or `store-0.10.sqlite-wal is beside a database` | `forward` | Beside the original store lies a new one, or a file of SQLite's of that name. A daemon of the new build makes it when it is still at work while the folders are exchanged under it. The original store is as it was. Do not remove the new one: a command can have written to it. [Move it aside](#move-a-stray-new-store-aside), and run `forward` again. |
| of the old build, that it `gave no answer`, that `the old build's daemon did not answer`, that it `did not end` in so many seconds, or that it `ended with` a status or a signal | `forward` | A command of the old build, or its daemon, can hang under load or fail as it starts. This one ran on the converter's copy, which is removed, and nothing was written to the data folder. `old-build.txt` in the report's folder has what it printed. Nothing is to be mended: run `forward` again, with another `--report`. The same end a second time is no accident of load, since the command ends with an error of its own where a record cannot be moved, or where that build does not know `fwd admin migrate`. Then the row for `the conversion failed` holds. |
| the value of a property `is that of event` one, `which stands over event` another `by its id alone` | `forward` | Two writes of that property did not know of each other, the ids alone say which stands, and by the new ids it would be the other. The line names the record, the property and both events. One more write of that property on that record, with the installed `fwd` and the value it should have, follows both and settles it. |
| that a file `is not as it was when the run began` | `forward` | Another command wrote the project index or a cache while the converter worked, which left no converted folder. Nothing is to be mended: run `forward` again. |
| that `these files changed while the incoming folder was made ready` | either | Another command wrote the project index or a cache meanwhile. Nothing is to be mended: run the same command again. After a `forward` there is a converted folder to move aside first. |
| that `these files changed right before the folders were exchanged` | either | Another command wrote the project index or a cache after the script's last look at them, so that the folder which came into place did not have it. The folders are exchanged back, and what it wrote is in `$data`. Nothing is to be mended: run the same command again. After a `forward` there is a converted folder to move aside first. |
| of a `fwd`, that it `is not the program whose SHA-256 this run printed` | either | Another program took its place during the run, most likely a `cargo install` or a build. The line names its path, and the SHA-256 of what is there now. If it was the staged one, put the new `fwd` back there. If it was the one that rests at `$fwd.c8df01cc`, put a build of the old `fwd` there. If it was the installed one, that other program is `$fwd` now, and the `fwd` from before the run is no longer there. Ask it for `"$fwd" daemon start`: if it serves the folder, it reads the store there, and the next run prints its SHA-256 as that of the installed one. If it refuses the folder, put a build of the `fwd` from before the run back at `$fwd` first. See that no one installs or builds `fwd` until the next run is done, and run the same command again. |
| `the conversion failed`, and none of the rows above | `forward` | The converter refuses the folder. What it refuses stands after these words, each thing by itself. If the report's folder is there, its `refusals.txt` says the same; if it was the judge that did not pass the new folder, what the judge met is in `judge.txt` and in the folder `judge` there. A folder that is refused as it is opened, for a link in it or a file that SQLite keeps beside a database, has no report. The store stays as it is, and the installed build serves it, until that is settled: do not run `forward` again before. |
| anything else, such as an error of the system as the folders are exchanged, or a `KeyError:` | either | If the words name what is to be mended, mend it and run the same command again. If they do not, ask. A `back` that ends so each time is not the only way back: [undo `forward`](#undo-forward). |

## When it failed after the switch

It says `FAILED AFTER THE SWITCH`, and then which pair `is in place and serving`: the new one after a `forward`,
the previous one after a `back`. Or it says that the pair `is in place, but its daemon has ended`. Either way the
switch is made. Its daemon has answered, so commands can have written to the folder since, and the script undid
nothing. Do not run the same command again, do not undo anything by hand, and move no folder: after a `forward` the
original is at `$data.c8df01cc`.

| It says | What that means |
| --- | --- |
| `counts shrank in` a project | After a `forward` the daemon reads fewer tasks or decisions than the one before it. A session can have moved a task with `fwd task move` in between: look for that task in the project it can have gone to. If it is nowhere, this is a fault. |
| that projects are `missing` | After a `forward` the daemon does not host a project that the one before it did. This is a fault, unless a session took the project out of `$data/projects.toml` meanwhile. |
| that the daemon `could not open` so many projects | This is a fault. The line has the error of each. |
| that the daemon it started exited with a status `after it had answered` | The daemon ended while the script made its check, so the reason for which that failed can be this alone. 0 or -15 is an end that was asked for, by `fwd daemon stop` or a plain `kill`, and -9 is a `kill -9`, by a person or by a Mac that is short of memory. Neither is a fault of the folder. With any other number the daemon broke off by itself: read the end of `$data/daemon.log`, which has its reason. The first command of the check starts the daemon again. |
| anything else, such as a command that `had not ended after` so many seconds | The script's check did not come to its end. No fault is known. |

Make [the check](#check-what-the-daemon-hosts) by hand, and then:

- It finds no fault: the switch is done, and nothing more is to be done.
- It finds a fault after a `forward`: whether to go back is your decision. The command for it, with the folders of
  this run, stands in the script's last lines after `going back is your decision:`, from `python3` to the end of the
  line. What was written since the switch is then only in `$data.ankurah-0.10`, so stop the sessions from writing
  while you decide. Before you go back, look at the two that rest as [step 3](#3-look-into-each-folder) does:
  `$data.c8df01cc` is to be the original, and `$fwd.c8df01cc` to have the SHA-256 that `forward` printed of the
  installed `fwd`. `back` puts in place what has these names. Where either is something else, do not go back, and
  ask. `back` needs a daemon that answers. Where the new one does not even start any more, or where it answers and
  `back` cannot go all the same, [undo `forward`](#undo-forward) by hand.
- It finds a fault after a `back`: leave everything as it is, and ask.

## A kill during `forward`

| Killed during | Left behind | To finish or undo |
| --- | --- | --- |
| steps 0 to 4 | The original at `$data`, the old `$fwd`, maybe no daemon, and maybe a stopped backup's `.partial` folder in `$backups`. | [Clear a stopped backup](#clear-a-stopped-backup). Any `fwd` command starts the daemon again; then run `forward` again. |
| step 5, or after a signal that killed the converter: a second one to the script, or one of another's to the converter alone | The original at `$data` and the old `$fwd`. Beside them, maybe: a converted folder at `$data.ankurah-0.10`; the converter's copy of the data folder, `$data.ankurah-0.10.check-<pid>`, which begins with `SQLite format 3` too; what it was making, `$data.ankurah-0.10.partial-<pid>`; its report's folder, maybe with a copy of the new store, which no `fwd` reads. | [Clear what the converter left](#clear-what-the-converter-left), and [move the converted folder aside](#move-a-converted-folder-aside). Any `fwd` command starts the daemon again; then run `forward` again with another `--report`. Where the look shows the original at `$data.ankurah-0.10`, this is the next row. |
| step 6 | The converted folder at `$data`, the original at `$data.ankurah-0.10` or at `$data.c8df01cc`, the old `$fwd`. | [Finish `forward`](#finish-forward) or [undo `forward`](#undo-forward), then [the check](#check-what-the-daemon-hosts). |
| step 7 | The same, with the original at `$data.c8df01cc`, and maybe `$fwd.incoming` and `$fwd.c8df01cc`, a link to the old binary. `$fwd` is still the old build: where it is the new one the step was done, and the next row holds. | As for step 6. |
| the end of step 7, or steps 8 to 10 | The new pair in place, with the original at `$data.c8df01cc` and the old binary at `$fwd.c8df01cc`. A daemon that the script started keeps running. | Nothing is to be moved. [The check](#check-what-the-daemon-hosts). If `"$fwd" daemon status` answers, commands can have written to the folder, so nothing is undone by hand: to go back, run `cutover.py back --hop ankurah-0.10`. Only where the new daemon does not start, or where `back` cannot go though it answers, is [undo `forward`](#undo-forward) the way. |
| the undo, or an undo that failed | The undo puts back the binary, then the folder's name, then the folder. Until the last of these the look shows the converted folder at `$data`, with the new `$fwd` at first and then with the old one. After it the original is at `$data` with the old `$fwd`, and the converted folder at `$data.ankurah-0.10`. | With the new `$fwd`, as for the row above; with the old one, as for step 6. After the last, [move the converted folder aside](#move-a-converted-folder-aside). |

Finishing and then `cutover.py back --hop ankurah-0.10` also undoes a `forward`, but `back` asks for a daemon
that answers. Where the new build's daemon does not start, or where `back` cannot go though it answers, undo by hand.

## A kill during `back`

`back` makes no backup and no folder, so nothing is to be removed in any row.

| Killed during | Left behind | To finish or undo |
| --- | --- | --- |
| steps 0 to 3 | The converted folder at `$data` and the new `$fwd`, with `$data.c8df01cc` and `$fwd.c8df01cc` beside them, and maybe no daemon. | Keep everything. Any `fwd` command starts the daemon again; then run `back` again. |
| step 6 | The original at `$data`, the converted folder at `$data.c8df01cc` or at `$data.ankurah-0.10`, the new `$fwd`, and `$fwd.c8df01cc`. | [Finish `back`](#finish-back), then [the check](#check-what-the-daemon-hosts). |
| step 7 | The same, with the converted folder at `$data.ankurah-0.10`, and maybe `$fwd.ankurah-0.10`, a link to the new binary. `$fwd` is the old build once the step is done. | As for step 6. |
| steps 8 to 10 | The old pair in place, with the converted folder at `$data.ankurah-0.10` and the new binary at `$fwd.ankurah-0.10`. The daemon the script started keeps running. | Nothing is to be moved. [The check](#check-what-the-daemon-hosts). |
| the undo, or an undo that failed | Until its last step the look shows the original at `$data`: a state of step 6 or 7. After it, the state of steps 0 to 3. | As for that row. |

## The commands

### Clear a stopped backup

Once no backup runs, by its one whole name, as `ls "$backups"` lists it. A backup without `.partial`
at the end of its name is whole, and is kept.

```sh
rm -rf "$backups/<name>.partial"
```

### Clear what the converter left

Once no converter runs, and only with the original seen at `$data`. `ls "$(dirname "$data")"` lists
the names; each folder is removed by its one whole name. No step gives the original either name.

```sh
rm -rf "$data.ankurah-0.10.check-<pid>"
rm -rf "$data.ankurah-0.10.partial-<pid>"
```

### Fold in a write-ahead log

The installed build's daemon folds the log into the store once it has opened the folder and is then stopped
as it should be. A start gives up after ten seconds while its daemon goes on opening, so the first line asks
again until the daemon answers. Meanwhile it can print a `kill` line. **Do not run that line**: it ends the
daemon at once and leaves the log again.

```sh
until "$fwd" daemon start; do sleep 2; done
"$fwd" daemon stop
ls "$data" | grep '^store'
```

If it goes on for some minutes, end it with Ctrl-C and read the end of `$data/daemon.log`.

The last command lists `store.sqlite` alone when it is done. If it still lists `store.sqlite-wal`, a daemon has
the folder open, and the log is that daemon's and no fault. The command of [step 2](#2-end-what-still-runs)
shows it. If it is the one that `"$fwd" daemon status` names, another command has started it: run `forward`,
which stops it and so folds the log in. If it is another, end it as step 2 says, and paste the block again.

### Move a stray new store aside

Only where `store.sqlite` in the same folder is the original, and once no daemon has the new one open:
the block looks for both, and names the process that still has it open. That one is ended with
`kill <pid>`, and the block is pasted again. If it prints an error of `lsof` instead, it could not look: mend that first.

The store's files belong together, the write-ahead log with its database. They go into `$data.stray`, and that
folder gets the time into its name once all of them are there. Where the block was cut off before that, paste it
again, in this shell or in another: it goes on with the same folder, and where no file is left to move it gives
that folder its name.

```sh
new="$(ls "$data" | grep '^store-0\.10\.sqlite')"
if [ "$(head -c 15 "$data/store.sqlite")" != "SQLite format 3" ]; then
  echo "nothing changed: $data is not the original folder"
elif [ -z "$new" ] && [ ! -e "$data.stray" ]; then
  echo "nothing changed: no new store is in $data"
elif [ -n "$new" ] && lsof -wnP "$data"/store-0.10.sqlite* 2>&1 | grep .; then
  echo "nothing changed: the process above has the new store open, or the look for one failed"
elif [ -n "$new" ] && ls "$data.stray" 2>/dev/null | grep -F -x -e "$new"; then
  echo "nothing changed: $data.stray has files of these names from another new store; give that folder another name first"
else
  mkdir -p "$data.stray" &&
    { [ -z "$new" ] || mv "$data"/store-0.10.sqlite* "$data.stray"; } &&
    mv -v "$data.stray" "$data.stray-$(date +%Y-%m-%dT%H%M%S)"
fi
```

### Look for what a command wrote

Where the script says of a folder that it `was in place for a time, so a command can have written to it`, a session can
take for written what is only in that folder. This tells whether there is such a write in its store, and changes nothing
in the folder.

`<folder>` is that folder, by the name that it has now. `<before>` is its store as it was before the daemon: after a
`forward`, the `store-0.10.sqlite` in the folder that the run was given as `--report`; after a `back`, the `store.sqlite`
in the backup that `forward` made, which is in `$backups` under the time of that run.

```sh
folder="<folder>"
before="<before>"
look="$(mktemp -d)" &&
  cp "$folder/$(basename "$before")"* "$look" &&
  cp "$before" "$look/before.sqlite" &&
  sqlite3 "$look/$(basename "$before")" "ATTACH '$look/before.sqlite' AS earlier;
    SELECT count(*) FROM main._ankurah_event WHERE id NOT IN (SELECT id FROM earlier._ankurah_event)
      AND entity_id NOT IN (SELECT id FROM main._ankurah_model);" &&
  rm -r "$look"
```

It prints how many events the folder's store has and the earlier one lacks. Those of a model's definition are left out,
since a daemon makes one by itself where its build has another name for a model.

- `0`: no command wrote a record.
- Any other number: a session wrote. Ask those that ran a command of `fwd` while the script's daemon was at work, between
  `installed` and `undone` in what the script said. Once a run has ended with `done`, each looks whether its write is
  there, and makes it again where it is not. The folder is kept as it is.

Two things that a command writes are not in the store, so the number says nothing of them. The binding of a checkout to a
scope (`fwd scope attach-dir`) is in the folder's `projects/<project id>/checkouts.json`. A session that made one
meanwhile looks with `"$fwd" checkouts`, in that checkout, whether it is there, and makes it again where it is not. And
what a command changed of the projects themselves (one was registered, joined by a repository or renamed, or a claim was
withdrawn) is in the folder's own index:
[look for a project that a command registered or changed](#look-for-a-project-that-a-command-registered-or-changed).

### Look for a project that a command registered or changed

A command registers or changes a project (`fwd init`, `fwd project rename`, `fwd project unclaim`) by a write to the
index of the folder that is in place, and it takes no daemon to do so. `<folder>` is the one of which the script said
that it `was in place for a time`, by the name that it has now.

```sh
diff "$data/projects.toml" "<folder>/projects.toml"
```

A line that begins with `>` is in `<folder>` alone, and one that begins with `<` in `$data` alone. Each `id` in such a
line is of a project that the other folder does not have, and the lines of its entry come with it:

- With `>`: the project was registered in `<folder>` meanwhile. Register it again with `"$fwd" init`, in its checkout.
- With `<`: nothing is done. After a `back` that undid itself, it was registered since the switch.

Any other line is of a project that both folders have. It was changed in `<folder>` meanwhile or in `$data` since, which
the lines do not tell: ask those that ran a command of `fwd` while the script was at work. What was changed in `$data`
since stays as it is. For what was changed in `<folder>` meanwhile, read the project's entry in both files, where its
`id` is too:

- An upstream that `<folder>` alone lists: a repository joined the project. It joins it again with
  `"$fwd" init --project <project id>`, in its checkout.
- An upstream that `$data` alone lists: its claim was withdrawn. Withdraw it again with
  `"$fwd" project unclaim <project id> <upstream>`.
- Another `name`: the project was renamed. Rename it again with `"$fwd" project rename <name>`, in its checkout.

### Move a converted folder aside

Where the script said that it `was in place for a time`, [look for what a command wrote](#look-for-what-a-command-wrote) first.

```sh
if [ "$(head -c 15 "$data.ankurah-0.10/store.sqlite")" = "fwd store: stor" ]; then
  mv "$data.ankurah-0.10" "$data.aside-$(date +%Y-%m-%dT%H%M%S)"
else
  echo "nothing changed: $data.ankurah-0.10 is not a converted folder"
fi
```

### Look after the checkouts

This is for a daemon that serves another folder than `$data` and whose command line names `$data`. A daemon writes each
project's `checkouts.json` by the path that it began with, so one that went on while the folders were exchanged under it
can have written that file into the folder at `$data`, in which each scope has another id than in
its own. The daemon of `$data` passes over an id that it does not know, and a checkout that was bound to that scope is
then bound to none.

After a `forward` that undid itself, the backup that it made has the files as they were. `<name>` is that backup's whole
name, the newest that `ls "$backups"` lists. This is run once the other daemon is gone, and before any command of `fwd`:

```sh
backup="$backups/<name>"
if [ -f "$backup/projects.toml" ]; then
  diff -rqN -x 'store*' "$backup" "$data" | grep 'checkouts.json differ'
else
  echo "nothing was looked at: $backup is no backup"
fi
```

It prints nothing where the files are alike, and names a file too that only one of the two has. While no daemon serves
`$data`, each that it names is put back by a `cp` from the backup, or moved away where the backup has none. Where it says
`nothing was looked at`, `<name>` is not as `ls` lists it, and nothing is known of the files yet.

If a command of `fwd` was run first, a difference can be its daemon's own. After a `back` that undid itself, and after
`done`, no backup need have the ids of the folder at `$data`. Go then by what `"$fwd" --project <project id> checkouts`
lists: where `"$fwd" --project <project id> scope show` does not find the `scope` of a checkout, bind that checkout anew,
in its own folder, with `"$fwd" scope attach-dir <scope id>`.

### Finish `forward`

```sh
if [ "$(head -c 15 "$data/store.sqlite")" = "fwd store: stor" ]; then
  { [ -e "$data.c8df01cc" ] || mv "$data.ankurah-0.10" "$data.c8df01cc"; } &&
    { [ -e "$fwd.c8df01cc" ] || ln "$fwd" "$fwd.c8df01cc"; } &&
    rm -f "$fwd.incoming" &&
    cp "$new_fwd" "$fwd.incoming" &&
    mv "$fwd.incoming" "$fwd" &&
    "$fwd" daemon stop
else
  echo "nothing changed: $data is not the converted folder"
fi
```

Each command waits on the one before it: the new binary takes the place of the old one only once that has its
second name. Where `mv`, `ln`, `rm` or `cp` ends with an error, nothing after it was done. Mend what it names, and
paste the whole block again.

Where the `daemon stop` says that no command reaches the daemon, it names its process and the line that ends it.
It is most likely the old build's, which a command has started on the converted folder and which has not given up
yet. End it by that line, or wait until it has given up, and paste the whole block again: what it has done it does
not do twice.

### Undo `forward`

Where a `forward` is done and the new build's daemon answers, `cutover.py back --hop ankurah-0.10` is the way back,
and it goes past a project that the new build does not open. Only where it cannot go all the same, since each `back`
ends without having switched anything and what it says is not to be mended, is this the way though the daemon answers:
the block stops that daemon itself. What commands have written to it is then only in the folder that is set aside,
where [a look](#look-for-what-a-command-wrote) tells whether there is any.

The script's own function undoes it, as the script would have. It takes both locks first, so that no
other command starts a daemon meanwhile, stops a daemon that answers, and waits for one that still tries
to open the folder: for each lock 60 seconds at most. It says `nothing changed` and why where it does not
get one, and then the whole block is pasted again. It says so too where the daemon that answers
`does not name --data-dir` with `$data`: that one serves another folder, and is not stopped. Then `data` or the
runtime folder is not the run's, and [step 1](#1-name-the-paths) says which they are; or, where both are, a command
that had an `FWD_DATA_DIR` of its own started it: end it by `"$fwd" daemon stop`, and paste the block again.

It can go on saying that `the lifetime lock at` a path is held by another process. An old build that tries the folder
gives up by itself, but the new build's daemon has that lock from its first moment, and one that hangs before it answers
keeps it for good. So where the block has said this for some minutes, and `"$fwd" daemon status` still finds no daemon
that answers, `kill` the one that the command of [step 2](#2-end-what-still-runs) lists with `$data` as its
`--data-dir`, by `kill -9` if it does not end, wait until it is gone, and paste the block again. A write-ahead log that
it leaves is moved aside with its store. If a command has started the next one before you paste, find that one's process
id first, by the same command and in this shell. Then paste the block, and within the minute after it has said
`holding the bootstrap lock` run `kill <pid>`, or `kill -9 <pid>`, with that id in another terminal: from then on no
command starts another.

The two folders are exchanged in one step: were `$data` to name nothing for a moment, a command could make an
empty folder there. The converted folder is then moved aside.

```sh
original="$data.c8df01cc"
[ -e "$original" ] || original="$data.ankurah-0.10"
if [ "$(head -c 15 "$data/store.sqlite")" = "fwd store: stor" ] &&
  [ "$(head -c 15 "$original/store.sqlite")" = "SQLite format 3" ]; then
  python3 -c 'import sys; sys.path.insert(0, sys.argv[1]); from cutover_run.steps.undo import undo_forward_by_hand; undo_forward_by_hand(*sys.argv[2:])' "$scripts" ankurah-0.10 "$data" "$fwd" &&
    mv "$data.ankurah-0.10" "$data.aside-$(date +%Y-%m-%dT%H%M%S)"
else
  echo "nothing changed: the folders are not as this undo needs them"
fi
```

### Finish `back`

```sh
if [ "$(head -c 15 "$data/store.sqlite")" = "SQLite format 3" ]; then
  { [ -e "$data.ankurah-0.10" ] || mv "$data.c8df01cc" "$data.ankurah-0.10"; } &&
    if [ -e "$fwd.c8df01cc" ]; then
      { [ -e "$fwd.ankurah-0.10" ] || ln "$fwd" "$fwd.ankurah-0.10"; } &&
        mv "$fwd.c8df01cc" "$fwd" && rm -f "$fwd.c8df01cc"
    fi &&
    "$fwd" daemon stop
else
  echo "nothing changed: $data is not the original folder"
fi
```

Where `mv`, `ln` or `rm` ends with an error, nothing after it was done, as in [the block above](#finish-forward):
mend what it names, and paste the whole block again.

Where the `daemon stop` says that no command reaches the daemon, wait and paste the whole block again: what it has
done it does not do twice. The daemon can be the old build's, which is opening its own folder. Do not run the
`kill` line that is printed then. One of the new build gives up on this folder by itself.

### Check what the daemon hosts

The script checks this in its step 9, and a switch finished or undone by hand has skipped it. The
first command says so if the daemon is still opening its projects; run it again until it answers.

```sh
"$fwd" daemon start
"$fwd" daemon status | jq -r '.projects[] | "\(.id) \(.error // "no error")"'
grep '^id' "$data/projects.toml"
for id in $("$fwd" daemon status | jq -r '.projects[].id'); do
  "$fwd" --project "$id" graph --all | jq -r --arg id "$id" '"\($id): tasks \(.tasks | length), relations \(.relations | length)"'
  "$fwd" --project "$id" decision list | jq -r --arg id "$id" '"\($id): decisions \(length)"'
done
```

All is well where the daemon hosts every project that `projects.toml` lists, none with an error, and no project
has fewer tasks or fewer decisions than the script printed for it before it stopped the daemon. Where the
script's lines are gone, `counts.tsv` in the report's folder has each project's `task` and `decision` records as
the conversion left them: a number below those is a fault. It has more `relation` records than the command
lists, which leaves out those that are no longer in force.

Some differences are no fault. The script tells them in lines that say `to read, and no fault by itself`:

- After a `forward`, fewer relations, or a project more. Sessions could still write between the script's count
  and the stop, and they end relations and register projects as they work.
- After a `back`, a lower number of any kind, or a project that is not there. That is
  `what was written since the cutover is only in` the converted folder, at `$data.ankurah-0.10`, where it is kept.
  The original has all that it had when `forward` converted it, though. So a project that `forward` listed before it
  stopped the daemon, and that is not there after the `back` or has fewer tasks or decisions than `forward` printed
  for it, is a fault, unless a session moved a task or took the project out between that count and the stop.

A `back` says before the stop that a project `is not counted`, where the new build gives no answer for it, and the line
gives the reason. That the build `could not open` the project is the build's fault; that a command `had not ended after`
so many seconds can be a busy Mac alone. Either way `back` goes on, and its last lines have no number from before for
that project: hold the tasks and decisions that the check lists for it to those that `forward` printed.

Two more lines that begin `to read` are of another daemon, one that a command started through a runtime folder of its
own. After `done` the switch is made for all that, and is not run again:

- That `$data`, or the folder that took its place, `is served through another runtime folder`: `kill` the process that
  the line names, and wait until it is gone. If the line names `$data`, and the process began before the folders were
  exchanged, what was written through it is only in the folder that rests, `$data.c8df01cc` after a `forward` and
  `$data.ankurah-0.10` after a `back`. Look there before you go on, and [look after the checkouts](#look-after-the-checkouts),
  which it can have written into `$data`.
- That whether another daemon serves the folder `is not known, since the look for one gave no answer`: make the look
  with the command of [step 2](#2-end-what-still-runs).

This checks what the daemon reads, and not the store. That every record is there is the judge's word,
which the converter had before it gave the folder its name.

## Going forward again after `back`

The names that `forward` and the next `back` need free are cleared first. The converted folder that rests at
`$data.ankurah-0.10` is [moved aside](#move-a-converted-folder-aside): what was written between the two switches is
only there. The link to the new binary goes, since `forward` does not look for it and the next `back` stops
on it. So does a second link to the installed old binary, which an undo of `back` that was cut off can have left
at `$fwd.c8df01cc` and on which `forward` stops. Under that name the old binary can also be the only one there is,
beside an installed new one: then it stays.

```sh
[ "$fwd.c8df01cc" -ef "$fwd" ] && rm -f "$fwd.c8df01cc"
rm -f "$fwd.ankurah-0.10"
```

And `forward` is given another `--report`.
