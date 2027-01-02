#!/usr/bin/env bash
# Fails when a read in crates/ carries an ORDER BY, and prints the line: a list is sorted in Rust,
# where it is listed. In Ankurah's storage engine for the browser (IndexedDB) an ORDER BY leaves out
# each record that lacks the ordered property, with no error, where SQLite keeps it (the task
# OFQQEEDj of the Ankurah project), so a list ordered by its read is shorter on the page than on
# the command line. This script goes once the Ankurah that fwd builds on has the mend.
#
# It takes both ways to write one: in a selection's text, whose words Ankurah reads in either case,
# and in the field of a `Selection` built by hand, every use of whose name counts but
# `order_by: None`, since the order may be given on another line or by a variable. It passes over a
# line that is a comment, and over the page's JSON fixtures, which hold the two words in prose. It leaves
# out the tools that carry a store over and judge it, the fixture they are tested on, and the crate that
# searches: theirs is SQL given to SQLite itself, which keeps every record. What a search gives SQLite
# reads the search index, a file of its own on this machine, and no store of Ankurah's.
set -euo pipefail
cd "$(dirname "$0")/.."
order='order[[:space:]]+by|order_by'
no_reads=(':!crates/fwd-web/tests/*.json'
    ':!crates/fwd-store-convert-0-10' ':!crates/fwd-store-judge-0-10' ':!crates/fixtures'
    ':!crates/fwd-search')
# `git grep` ends with 1 where it finds nothing, and with more where it could not search.
written=$(git grep -nEi "$order" -- crates "${no_reads[@]}") || [ $? -eq 1 ]
reads=$(grep -vE '^[^:]+:[0-9]+:[[:space:]]*//' <<<"$written" | sed 's/order_by: None//g' | grep -Ei "$order") ||
    [ $? -eq 1 ]
[ -z "$reads" ] || {
    printf '%s\n' "$reads"
    echo "a read of fwd's carries an ORDER BY; sort the list where it is listed instead" >&2
    exit 1
}
