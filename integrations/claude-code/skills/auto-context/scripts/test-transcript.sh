#!/usr/bin/env bash
# Tests what transcript.jq takes for the last line of a hand-over, against the cases that the mod's
# own rule is tested with (hooks/auto-context/review/hand-over.cases.ts): the mod compacts on that
# line and the scripts find the hand-over by it, so the two must know the same texts by it. What
# transcript.jq says of a transcript's rows is held by the tests of the scripts that read them.
# usage: test-transcript.sh   (prints one line per case, exits 1 if any fails)
set -uo pipefail
scripts=$(cd "$(dirname "$0")" && pwd)
cases=$scripts/../../../hooks/auto-context/review/hand-over.cases.ts

# The file is TypeScript whose one value is written as JSON, from the bracket after its equals sign on.
sed -n '/^export const LAST_LINE_CASES/,$p' "$cases" | sed '1s/.*= //' | jq -r -L "$scripts" 'include "transcript";
  if type != "array" or length == 0 then error("no cases") else .[] end
  | [.text | reviewed_at] as $read
  | if $read == [.reviewedAt | values] then "pass  \(.what)"
    else "FAIL  \(.what): \($read | tojson) in place of \(.reviewedAt)" end' | awk '
  { print } /^FAIL/ { failing++ }
  END { if (NR && !failing) print "all cases pass"; else { print (NR ? failing : "all") " failing"; exit 1 } }'
