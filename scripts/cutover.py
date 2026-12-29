#!/usr/bin/env python3
"""Moves a machine's fwd across one hop (`forward`), or back (`back`), so that no daemon of either
build serves the data folder between the old daemon's stop and the new one's start. Each hop has
two names its folders and binaries rest under, and a tool that makes the incoming data folder from
the old one, which `forward` is given (`--converter`):

  ankurah-main  f8e85d2 -> 5d8a000b       Ankurah f8e85d2's stored format into that of Ankurah
                                          main at 5d8a000b
  one-store     per-project -> one-store  every project's store into the daemon's one store
                                          (docs/DECISIONS.md, D174)
  ankurah-0.10  c8df01cc -> ankurah-0.10  Ankurah c8df01cc's stored format into that of the
                                          published Ankurah 0.10.2

The tool of ankurah-0.10 is given three things more, which `forward` takes for it: the installed
fwd, by which it checks that the old build has nothing left to migrate; the program that judges the
folder it made (`--judge`); and the folder its report goes into, which does not exist yet
(`--report`).

Other sessions keep running fwd commands throughout, and a command that finds no daemon starts
one. A command starts a daemon only while it holds the bootstrap lock in the runtime folder, and a
daemon serves only while it holds the lifetime lock there (both are flock locks on files fwd keeps
there). So this script takes the bootstrap lock before it stops the daemon and keeps it until the
next daemon answers: meanwhile every command waits 10 s for that lock and fails, starting nothing.
It takes the lifetime lock as soon as the old daemon has exited and keeps it until it starts the
next daemon itself: meanwhile no daemon of either build that uses this runtime folder can serve the
data folder. The folders are exchanged and the binary installed by renames, while both locks are held.
The locks hold off nothing that uses another runtime folder, as a command with a TMPDIR or an
FWD_RUNTIME_DIR of its own does, and neither build takes a lock in the data folder. So the script also
looks among the processes of the machine for another daemon of the data folder, or of the folder that is
to take its place: before it stops the daemon, once it has the lifetime lock and right before it exchanges
the folders, and it goes no further where it finds one. After the new daemon answers, and in an undo both
before the folders are put back and after, it only says what it found.
See that no `fwd admin backup` of the data folder runs meanwhile but the script's own, one that a schedule
starts among them: it opens each file by its path and takes no lock, so one that copies while the folders
are exchanged can hold files of both. Its command line does not name the folder that it copies, so the
script cannot tell such a one from a backup of another folder, and does not look for it.

forward:
   0. check that neither the runtime folder nor the installed fwd lies in a folder that is exchanged,
      that every program runs and that every name this run needs is free, and print where the data
      folder, the runtime folder and the installed fwd are, for whoever has to go on by hand, and each
      binary's SHA-256, which tells the two builds apart whatever they are named afterwards; then
      confirm that the daemon answering through the runtime folder serves the data folder (its
      command line names it) and that no other daemon serves it or the folder that is to take its place,
      and print the projects it hosts and each one's counts. Keep what is printed here: a switch that has
      to be finished or undone by hand goes by it
   1. take the bootstrap lock (no command can start a daemon from here on), and stop there where another
      daemon than the one that was looked at answers by now
   2. ask the daemon to stop, and wait until its process is gone, whatever `fwd daemon stop` says of
      it, and asking again where that ended with an error: for --stop-wait seconds at most, after
      which nothing is switched. This script never signals a daemon that it did not start
   3. take the lifetime lock (no daemon of this runtime folder can serve the data folder from here
      on), and look again for one of another
   4. back up the data folder with the installed fwd (`fwd admin backup`), the safety copy
   5. make the incoming folder <data>.<new> from the folder as it is on disk now, with the hop's
      tool, and have the disk hold it, so that a loss of power never leaves the data folder's name on
      a half-written folder; then check that no file other than the stores changed meanwhile (a
      command can write the project index or the anchors' cache without a daemon); if one did, stop
      with nothing switched
   6. look once more for a daemon of another runtime folder, and exchange the folders in one rename;
      the old one then rests as <data>.<old>. Check there once more that no file other than the stores
      changed: what a command wrote after the last look is not in the folder that is in place now, so
      the switch is undone
   7. install the staged fwd by a rename, once the disk holds its copy; the old binary rests as
      <installed>.<old>. Both are held to the SHA-256 that step 0 printed, since another can have
      replaced either since then
   8. release the lifetime lock and start the new daemon; commands reach it once it answers, for which
      it has --start-wait seconds
   9. check that it hosts every project the old one did, none with an error, and that it reads no
      fewer tasks and decisions in any of them. Sessions could still write between the first count and
      the stop, and they end relations and register projects as they work: fewer relations and a
      project more are said, in a line that begins `to read`, and fail nothing. That checks the daemon
      and not the store: whether every record was carried is for the hop's tool to say
  10. release the bootstrap lock

back: the same steps with the resting folder and binary, without the backup and the tool; the
incoming folder then rests as <data>.<new>. What was written after the cutover is only there, so in
step 9 a project that is missing and a lower count of any kind are lines to read too. So is, in step 0, a
project that the new daemon does not open: it is not counted, and `back` goes on. One that the old daemon
does not open ends a `forward`.

A failure, SIGINT, SIGTERM or SIGHUP up to step 8 undoes whatever was switched and ends the daemon
this script started, so the next command starts the previous build's daemon on the previous folder.
That daemon has --stop-wait seconds to end too, and is killed after that. A command can have reached
that daemon before this script did, or have registered a project without one, so the folder that was in
place meanwhile can hold a write that is nowhere else: it is moved aside when its name is needed, and
never removed. A signal while the hop's tool works is passed on to the tool, and this script waits until
the tool has cleaned up and ended, however long that takes; another signal kills the tool. Where that or
anything else has killed it, this script says what the tool can have left at work and beside the data
folder.
Every call of fwd has a limit, since a command that hangs would else hold the locks for good. One that
only reads is made again when it gives no answer, three times in all; one that can write is not.
The hop's tool and its judge have none, since a limit would end one that is right and only slow. So
whoever runs this watches them: "When the conversion does not end", in the file named below for
ankurah-0.10, says by what.
Once the new daemon has answered, clients may have written to it, so a failure in step 9 is
reported and the new pair is left in place, with a word on its daemon where that has ended meanwhile;
going back is the person's decision, and the command for it is printed.
Run one hop at a time, and go back across the later hop before the earlier one.
A SIGKILL runs no undo: what it leaves at the step it cut off is finished or undone by hand. What
that is at each step of `forward` and of `back`, and the commands that finish or undo it, are read
for ankurah-0.10 in cutover-ankurah-0.10-by-hand.md beside this file, and for the two hops before it
in fwd's source at commit bf9443ec: crates/fwd-store-convert/README.md, "Switching a machine over".
"""

import argparse
import sys
from pathlib import Path

# The script's modules lie beside it, where `python3 -I` does not look.
sys.path.insert(0, str(Path(__file__).resolve().parent))

from cutover_run.hops import HOPS
from cutover_run.machine import START_WAIT, STOP_WAIT, Machine, default_data_dir, default_runtime_dir
from cutover_run.steps.directions import back, forward
from cutover_run.words import in_words, say


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("direction", choices=["forward", "back"])
    parser.add_argument("--hop", choices=sorted(HOPS), required=True)
    parser.add_argument("--data-dir", type=Path, default=default_data_dir())
    parser.add_argument("--runtime-dir", type=Path, default=default_runtime_dir())
    parser.add_argument("--installed", type=Path, default=Path.home() / ".cargo/bin/fwd", help="the fwd other sessions run")
    parser.add_argument(
        "--stop-wait", type=int, default=STOP_WAIT, metavar="SECONDS",
        help="how long a daemon has to end once it is asked to stop (default: %(default)s)",
    )
    parser.add_argument(
        "--start-wait", type=int, default=START_WAIT, metavar="SECONDS",
        help="how long the daemon it starts has to open every project and answer (default: %(default)s)",
    )
    parser.add_argument("--staged", type=Path, help="forward: the fwd built for the new layout, to install")
    parser.add_argument("--converter", type=Path, help="forward: the hop's tool, run as `<tool> --from <data folder> --to <incoming folder>`")
    parser.add_argument("--judge", type=Path, help="forward: the program by which the hop's tool has the folder it made judged")
    parser.add_argument("--report", type=Path, help="forward: the folder the hop's tool makes for its report")
    parser.add_argument("--backups", type=Path, help="forward: the folder `fwd admin backup` writes into")
    args = parser.parse_args()
    hop = HOPS[args.hop]
    machine = Machine(args.data_dir.absolute(), args.runtime_dir.absolute(), args.installed.absolute(), args.stop_wait, args.start_wait)
    if args.direction == "forward":
        if not (args.staged and args.converter and args.backups):
            parser.error("forward needs --staged, --converter and --backups")
        if any((given is not None) != hop.judged for given in (args.judge, args.report)):
            parser.error(f"the tool of {args.hop} {'needs' if hop.judged else 'takes neither'} --judge {'and' if hop.judged else 'nor'} --report")
    try:
        # The locks are files of the runtime folder: moved with the data folder, they would hold no one off.
        for path, option in ((machine.runtime, "--runtime-dir"), (machine.installed, "--installed")):
            if machine.moves(path, hop):
                raise SystemExit(
                    f"{path} lies in a folder that this run moves, and would move with it: have it outside the data folder and "
                    f"the two folders that rest beside it, and name that place with {option}"
                )
        say(f"the data folder is {machine.data}, the runtime folder {machine.runtime}, and the installed fwd {machine.installed}")
        if args.direction == "forward":
            forward(
                machine, hop, args.staged.absolute(), args.converter.absolute(), args.backups.absolute(),
                judge=args.judge and args.judge.absolute(), report=args.report and args.report.absolute(),
            )
        else:
            back(machine, hop)
    except Exception as error:  # of step 0: `switch` ends those of every later step itself
        raise SystemExit(f"{in_words(error)}; nothing was changed, and the daemon was not stopped") from None


if __name__ == "__main__":
    main()
