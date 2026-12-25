#!/bin/sh
# Stands in for the old build of fwd: a daemon that answers and ends when it is asked to, and an `admin migrate`
# that has nothing left to change. A test links this file into a folder of its own, where it finds what each call
# was given, and where it can put a script, `on-serve`, `on-migrate` or `on-stop`, that the call of that name runs
# first.
here=$(dirname "$0")
case "$*" in
    "daemon serve "*) call=serve ;;
    "daemon stop") call=stop ;;
    *" admin migrate") call=migrate ;;
    *) echo "no such command: $*" >&2; exit 2 ;;
esac
# Before the call can be seen, for whoever sees it looks for the daemon.
if [ $call = serve ]; then echo $$ > "$here/daemon.pid"; fi
printf '%s\n' "$*" >> "$here/calls"
/usr/bin/env > "$here/environment-of-$call"
if [ -e "$here/on-$call" ]; then . "$here/on-$call"; fi
case $call in
    serve)
        printf '{"port": 1, "pid": %s}' $$ > "$FWD_RUNTIME_DIR/new" && mv "$FWD_RUNTIME_DIR/new" "$FWD_RUNTIME_DIR/daemon.ws"
        while [ ! -e "$FWD_RUNTIME_DIR/stop" ]; do sleep 0.05; done
        ;;
    stop) : > "$FWD_RUNTIME_DIR/stop" ;;
    migrate)
        echo '{"assigned": [], "renamed": [], "triage": null, "readdressed": [], "visitors": [], "scopes_cleared": [],'
        echo ' "placed_in_recorded_scope": [], "intentions_moved": [], "repositories_moved": [], "roles_cleared": [],'
        echo ' "members": [], "readers": []}'
        ;;
esac
