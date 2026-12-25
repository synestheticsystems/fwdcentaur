#!/usr/bin/env bash
# Prints one hand-over from a Claude Code transcript, exactly as the session wrote it: a message of
# the session's own that ends with the last line of a record review, "Record reviewed at <time>".
# TIME is the time on that line. It names the same hand-over whenever the command is run, however many
# the session has written since. Where the transcript holds none of that time, it says so and exits 1.
# With --before-compaction, after-compaction.sh asks for the latest that the session wrote in the
# stretch of conversation that the compaction just run replaced. A first line then says whether the
# conversation went on after it, `followed` or `last`. Nothing is printed where the stretch holds none,
# or where KEPT_ROW is its row: a mod that kept a hand-over in the conversation names it so.
# usage: hand-over.sh TRANSCRIPT.jsonl TIME
#        hand-over.sh --before-compaction TRANSCRIPT.jsonl [KEPT_ROW]
set -euo pipefail
scripts=$(cd "$(dirname "$0")" && pwd)
usage='usage: hand-over.sh TRANSCRIPT.jsonl TIME | --before-compaction TRANSCRIPT.jsonl [KEPT_ROW]'

# The latest where two of them give the same time: reduce keeps one hand-over in memory, whatever
# the transcript's size.
written_at() {  # written_at TIME TRANSCRIPT
  jq -R -n -r -L "$scripts" --arg time "$1" 'include "transcript";
    reduce (inputs | select(could_be_hand_over) | row | select(.type == "assistant" and (.isSidechain | not))
            | .message.content | text | select(reviewed_at == $time)) as $handover (null; $handover)
    | values' "$2"
}

# The engine writes a compaction's own rows (its boundary, then its summary or what a mod kept) only
# once the hook that asks has run, so the stretch is all that follows the last boundary in the
# transcript. A mod that kept the previous stretch's hand-over wrote it again after that boundary,
# stamped with the time it was first written: only a row stamped later than the boundary was written
# in the stretch.
# The conversation went on where the session said more or called a tool, and where the person wrote: a
# correction whose turn was cut off has no answer, and must not be overruled by what it corrects. A
# command of the person's does not count, since most act on the session and not on the work, as
# /model and /compact do.
before_compaction() {  # before_compaction TRANSCRIPT KEPT_ROW
  jq -R -n -r -L "$scripts" --arg kept "$2" 'include "transcript";
    def went_on:
      if .type == "assistant" then (.message.content | text) != "" or any(.message.content[]?; .type? == "tool_use")
      else any(persons_message; .[0] != "command") end;
    reduce inputs as $line ({since: null, handover: null, row: null, followed: false};
      if ($line | could_be_boundary or could_be_hand_over)
         or (.handover != null and (.followed | not) and ($line | could_be_persons or contains("\"assistant\""))) then
        ($line | row) as $r
        | if $r.isSidechain then .
          elif $r.subtype == "compact_boundary" then {since: ($r.timestamp // ""), handover: null, row: null, followed: false}
          elif .since != null and ($r.timestamp // "") <= .since then .
          elif $r.type == "assistant" and any($r.message.content | text | reviewed_at; true) then
            .handover = ($r.message.content | text) | .row = $r.uuid | .followed = false
          elif .handover != null and ($r | went_on) then .followed = true
          else . end
      else . end)
    | select(.handover != null and .row != $kept)
    | (if .followed then "followed" else "last" end), .handover' "$1"
}

if [ "${1:-}" = --before-compaction ]; then
  before_compaction "${2:?$usage}" "${3:-}"
else
  transcript=${1:?$usage}
  reviewed_at=${2:?$usage}
  handover=$(written_at "$reviewed_at" "$transcript")
  [ -n "$handover" ] || { echo "hand-over.sh: no hand-over in $transcript ends with 'Record reviewed at $reviewed_at'" >&2; exit 1; }
  printf '%s\n' "$handover"
fi
