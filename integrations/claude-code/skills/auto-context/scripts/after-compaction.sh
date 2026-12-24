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
set -euo pipefail
export LC_ALL=C   # sizes below are bytes, never fewer than the characters the engine counts
scripts=$(cd "$(dirname "$0")" && pwd)
room=9800

[ "${CLAUDE_PLUGIN_OPTION_AUTOCONTEXT:-}" = true ] || exit 0

# Says why the session is not given what this script brings, and ends the script. It exits 0, since a
# hook that fails has nothing of what it printed added to the context.
unread() {  # unread WHY
  printf 'Whether this session wrote a hand-over before it was compacted just now could not be read: %s\n' "$1"
  exit 0
}

command -v jq >/dev/null 2>&1 || unread 'jq, which reads the transcript, is not on the PATH.'
input=$(cat)
transcript=$(jq -r '.transcript_path // empty' <<< "$input" 2>&1) || unread "what Claude Code handed this hook is not the JSON it should be ($transcript)."
kept=$(jq -r '.auto_context_kept_row // empty' <<< "$input")
[ -n "$transcript" ] || exit 0
[ -f "$transcript" ] || unread "there is no transcript at $transcript."

where=$(printf 'This session was just compacted: what is above replaced the conversation, but the full transcript, with everything said before the compaction, is still at %s. When you need the user’s exact words from before it, print them with: %q %q' \
  "$transcript" "$scripts/user-messages.sh" "$transcript")
printf '%s\n' "$where"

# A mod that kept the hand-over as the session's own message says so in what this hook is handed:
# `auto_context_kept_row` is the id of the row it kept. The transcript cannot tell, since the engine
# writes the kept copy only after this hook has run. Printing that hand-over would say it twice.
# Where a mod kept it and no such word arrived, it is printed below a second time, so what this
# script prints says "what is above" and names neither a summary nor a kept hand-over. It is
# worded no longer than it has to be: every byte of it comes out of the room for the hand-over.
found=$("$scripts/hand-over.sh" --before-compaction "$transcript" "$kept" 2>&1) || { echo; unread "$found"; }
[ -n "$found" ] || exit 0
handover=${found#*$'\n'}

# What is above covers what was said after the hand-over, and the hand-over does not: the first line
# then says which of the two stands on what, and that the user's later words stand over both.
if [ "${found%%$'\n'*}" = followed ]; then
  intro='The hand-over this session wrote, exactly as written; more was said after it. What the user said after it comes first. Beyond that, where what is above differs, this stands on the intentions and the record, and what is above on what came after it.'
else
  intro='The hand-over this session wrote just before the compaction, exactly as written. It opens with the intentions the work operates under. Where what is above differs from it, this stands.'
fi
reviewed_at=${handover##*Record reviewed at }
reviewed_at=${reviewed_at%%Z*}Z
rest=$(printf 'The hand-over is longer than a hook may add to the context, and stops here at the end of a paragraph. Print all of it with: %q %q %s' "$scripts/hand-over.sh" "$transcript" "$reviewed_at")
if [ $(( ${#where} + ${#intro} + ${#handover} + 4 )) -le "$room" ]; then
  printf '\n%s\n\n%s\n' "$intro" "$handover"
else
  printf '\n%s\n\n' "$intro"
  printf '%s\n' "$handover" | awk -v max=$(( room - ${#where} - ${#intro} - ${#rest} - 8 )) '
    BEGIN { RS = ""; ORS = "\n\n" }
    { used += length($0) + 2; if (used > max) full = 1; if (!full) print }'   # reads to the end: an early exit would break the pipe
  printf '%s\n' "$rest"
fi
