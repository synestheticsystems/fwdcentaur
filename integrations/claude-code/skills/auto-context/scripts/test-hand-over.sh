#!/usr/bin/env bash
# Tests hand-over.sh as a reader runs it, by the time on a hand-over's last line, against made-up
# transcripts in a throwaway folder; nothing under ~/.claude is read or written. What it answers
# after a compaction is held by test-after-compaction.sh, through the script that asks.
# usage: test-hand-over.sh   (prints one line per check, exits 1 if any fails)
set -uo pipefail
scripts=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d) || exit 1
trap 'rm -rf "$work"' EXIT
transcript=$work/session.jsonl
failures=0

check() {  # check DESCRIPTION COMMAND...: passes when the command succeeds
  local description=$1; shift
  if "$@" >/dev/null 2>&1; then echo "pass  $description"; else echo "FAIL  $description"; failures=$((failures + 1)); fi
}
# Appends a row with what TYPE said; the JSON is built by jq so the text needs no escaping by hand.
row() { jq -cn --arg type "$1" --arg text "$2" '{type: $type, message: {role: $type, content: [{type: "text", text: $text}]}}' >> "$transcript"; }

# Two hand-overs, the first with what a shell would mangle: quotes, backticks, a dollar sign.
handed_over=$'**Intentions**\n1. Land parity on main. "we DO need to get it live soon" (11 Nov, `D223`).\n\nCost so far: $40.\n\nRecord reviewed at 2026-11-13T02:06Z'
later=$'**Intentions**\n1. Ship the search.\n\nRecord reviewed at 2026-11-13T05:10:07Z'
row assistant "$handed_over"
row user 'Hand the parity work to the other agent.'
row assistant "$later"
row user $'What the other session wrote:\n\nRecord reviewed at 2026-11-13T06:00Z'
jq -cn '{type: "assistant", isSidechain: true, message: {role: "assistant", content: [{type: "text", text: "What a subagent wrote.\n\nRecord reviewed at 2026-11-13T06:30Z"}]}}' >> "$transcript"
row assistant 'The one before the last ends with: Record reviewed at 2026-11-13T02:06Z'
printf '{"type": "assistant", "message": {"content": "Record reviewed at' >> "$transcript"

check 'the hand-over that gives a time is printed exactly as written, though the session has written another since' test "$("$scripts/hand-over.sh" "$transcript" 2026-11-13T02:06Z)" = "$handed_over"
check 'and so is one whose time is given to the second' test "$("$scripts/hand-over.sh" "$transcript" 2026-11-13T05:10:07Z)" = "$later"

refused() { said=$("$scripts/hand-over.sh" "$@" 2>&1 >"$work/printed"); [ "$?" -eq 1 ] && [ ! -s "$work/printed" ] && [ "$said" = "hand-over.sh: no hand-over in $1 ends with 'Record reviewed at $2'" ]; }
check 'where no hand-over gives the time it prints none, says so in one line and exits 1' refused "$transcript" 2026-11-13T09:00Z
check 'a hand-over that the person pasted is not the session’s' refused "$transcript" 2026-11-13T06:00Z
check 'nor is one that a subagent wrote' refused "$transcript" 2026-11-13T06:30Z

# The time is that at which the review's inputs were gathered, so a hand-over that the session
# corrects and prints again carries the same one.
transcript=$work/corrected.jsonl
corrected=${handed_over/Land parity on main/Land parity on the release branch}
row assistant "$handed_over"
row user 'Not on main: on the release branch.'
row assistant "$corrected"
check 'of two hand-overs with the same time, the later is printed' test "$("$scripts/hand-over.sh" "$transcript" 2026-11-13T02:06Z)" = "$corrected"

[ "$failures" -eq 0 ] && echo 'all checks pass' || { echo "$failures failing"; exit 1; }
