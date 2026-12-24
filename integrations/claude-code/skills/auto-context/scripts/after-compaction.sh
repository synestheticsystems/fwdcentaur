#!/usr/bin/env bash
# Runs as the SessionStart hook after a compaction, and prints what joins the session's context.
# A compaction summary is written by a second model, which re-renders what it is asked to copy:
# most summaries do not hold the hand-over as the session wrote it. So this script carries it.
# When the session wrote a hand-over from a record review in the stretch of conversation the
# compaction replaced, it prints that hand-over exactly, intentions first, unless a mod kept it in
# the conversation as the session's own message. Input queued during the review (a message typed
# meanwhile, a background task's notification) can start a turn that runs before the compaction:
# the hand-over is printed all the same, under a first line that says what is above also covers
# what came after it. It always says where the transcript is, with everything said before the
# compaction.
# The engine adds at most 10,000 characters of a hook's output to the context and drops the rest,
# so a hand-over too long for that is printed up to its last whole paragraph that fits, followed
# by the command that prints all of it.
# The hook prints only where the plugin's option autoContext turns the reset on. The engine hands a
# plugin's hook each option that a person has set, as CLAUDE_PLUGIN_OPTION_<KEY> with the key in
# capitals, and none that stands at its default, which for this one is off.
# usage: after-compaction.sh < the hook's JSON ({"transcript_path": "...", "auto_context_kept_row": "..."})
#        after-compaction.sh --hand-over TRANSCRIPT.jsonl   (prints the latest hand-over, whole)
set -euo pipefail
export LC_ALL=C   # sizes below are bytes, never fewer than the characters the engine counts
scripts=$(cd "$(dirname "$0")" && pwd)
room=9800

# Prints a hand-over from a transcript: a message the session itself wrote whose last line is the
# review's. With `any`, the latest in the transcript. With `after-compaction`, the latest the session
# wrote in the stretch the compaction replaced, unless a mod kept it (a mod that did names its row in
# KEPT_ROW), after a first line that says whether the session said more after it: `followed` or
# `last`. The engine writes a compaction's own rows (its boundary, then its summary or what a mod
# kept) only once this hook has run, so that stretch is all that follows the last boundary in the
# transcript. A mod that kept the previous stretch's hand-over wrote it again after that boundary,
# stamped with the time it was first written: only a row stamped later than the boundary was written
# in the stretch. -R with fromjson? skips a half-written last line; reduce keeps one hand-over in
# memory, whatever the transcript's size.
hand_over() {  # hand_over WHEN TRANSCRIPT [KEPT_ROW]
  jq -R -n -r --arg when "$1" --arg kept "${3:-}" '
    def text: if type == "string" then . else [.[]? | select(.type == "text") | .text] | join("\n") end;
    def reviewed: test("(^|\\n)Record reviewed at [0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}(:[0-9]{2})?Z[ \\t]*(\\n|$)");
    reduce (inputs | fromjson? | select(.isSidechain | not)) as $r ({since: null, handover: null, row: null, followed: false};
      if $when == "after-compaction" and $r.subtype == "compact_boundary" then
        {since: ($r.timestamp // ""), handover: null, row: null, followed: false}
      elif $r.type == "assistant" and (.since == null or ($r.timestamp // "") > .since) then
        (($r.message.content | text) as $t
         | if $t == "" then .
           elif ($t | reviewed) then .handover = $t | .row = $r.uuid | .followed = false
           elif .handover != null then .followed = true
           else . end)
      else . end)
    | select(.handover != null)
    | if $when == "after-compaction" then
        select(.row != $kept) | (if .followed then "followed" else "last" end), .handover
      else .handover end' "$2"
}

if [ "${1:-}" = --hand-over ]; then
  hand_over any "${2:?usage: after-compaction.sh --hand-over TRANSCRIPT.jsonl}"
  exit
fi

[ "${CLAUDE_PLUGIN_OPTION_AUTOCONTEXT:-}" = true ] || exit 0

input=$(cat)
transcript=$(jq -r '.transcript_path // empty' <<< "$input" 2>/dev/null || true)
kept=$(jq -r '.auto_context_kept_row // empty' <<< "$input" 2>/dev/null || true)
[ -n "$transcript" ] && [ -f "$transcript" ] || exit 0

where=$(printf 'This session was just compacted: what is above replaced the conversation, but the full transcript, with everything said before the compaction, is still at %s. When you need the user’s exact words from before it, print them with: %s/user-messages.sh %q' \
  "$transcript" "$scripts" "$transcript")
printf '%s\n' "$where"

# A mod that kept the hand-over as the session's own message says so in what this hook is handed:
# `auto_context_kept_row` is the id of the row it kept. The transcript cannot tell, since the engine
# writes the kept copy only after this hook has run. Printing that hand-over would say it twice.
# Where a mod kept it and no such word arrived, it is printed below a second time, so what this
# script prints says "what is above" and names neither a summary nor a kept hand-over. It is
# worded no longer than it has to be: every byte of it comes out of the room for the hand-over.
found=$(hand_over after-compaction "$transcript" "$kept")
[ -n "$found" ] || exit 0
handover=${found#*$'\n'}

# What is above covers what the session said after the hand-over, and the hand-over does not: the
# first line then says which of the two stands on what.
if [ "${found%%$'\n'*}" = followed ]; then
  intro='The hand-over this session wrote, exactly as written; more was said after it. Where what is above differs, this stands on the intentions and the record, and what is above on what came after it.'
else
  intro='The hand-over this session wrote just before the compaction, exactly as written. It opens with the intentions the work operates under. Where what is above differs from it, this stands.'
fi
rest=$(printf 'The hand-over is longer than a hook may add to the context, and stops here at the end of a paragraph. Print all of it with: %s/after-compaction.sh --hand-over %q' "$scripts" "$transcript")
if [ $(( ${#where} + ${#intro} + ${#handover} + 4 )) -le "$room" ]; then
  printf '\n%s\n\n%s\n' "$intro" "$handover"
else
  printf '\n%s\n\n' "$intro"
  printf '%s\n' "$handover" | awk -v max=$(( room - ${#where} - ${#intro} - ${#rest} - 8 )) '
    BEGIN { RS = ""; ORS = "\n\n" }
    { used += length($0) + 2; if (used > max) full = 1; if (!full) print }'   # reads to the end: an early exit would break the pipe
  printf '%s\n' "$rest"
fi
