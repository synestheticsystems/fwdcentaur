#!/bin/sh
# Stands in for the judge: it passes whatever pair it is given, with the tables of the report that its own is made
# in. A test links this file into a folder of its own, where it finds what the judge was given, and where it can
# put a script, `on-judge`, that is run before the judge answers with the status `$status`.
here=$(dirname "$0")
printf '%s\n' "$*" >> "$here/calls"
while [ $# -gt 1 ]; do
    case $1 in
        --old) old=$2 ;;
        --new) new=$2 ;;
        --report) report=$2 ;;
    esac
    shift 2
done
sum() { shasum -a 256 "$1" | cut -d ' ' -f 1; }
mkdir "$report"
printf '{"passed": true, "old_store_sha256": "%s", "new_store_sha256": "%s"}\n' \
    "$(sum "$old/store.sqlite")" "$(sum "$new/store-0.10.sqlite")" > "$report/verdict.json"
for table in record-map event-map not-carried; do cp "$report/../$table.tsv" "$report/"; done
echo "The new folder passes"
status=0
if [ -e "$here/on-judge" ]; then . "$here/on-judge"; fi
exit $status
