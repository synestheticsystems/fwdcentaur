#!/usr/bin/env bash
# Tests user-messages.sh against a made-up transcript in a throwaway folder; nothing under
# ~/.claude is read or written.
# usage: test-user-messages.sh   (prints one line per check, exits 1 if any fails)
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

# Appends one transcript row; the JSON is built by jq so the text needs no escaping by hand.
row() { jq -cn "$@" >> "$transcript"; }
user() { row --arg t "$1" --arg kind "$2" --arg text "$3" '{type: "user", timestamp: $t, origin: {kind: $kind}, message: {role: "user", content: [{type: "text", text: $text}]}}'; }
assistant() { row --arg t "$1" --arg text "$2" '{type: "assistant", timestamp: $t, message: {id: $t, role: "assistant", content: [{type: "text", text: $text}]}}'; }
skill_body() { row --arg t "$1" --arg text "$2" '{type: "user", timestamp: $t, isMeta: true, message: {role: "user", content: [{type: "text", text: $text}]}}'; }

row --arg t 2026-10-27T10:00:00.000Z '{type: "user", timestamp: $t, origin: {kind: "human"}, message: {role: "user", content: [
  {type: "text", text: "<system-reminder>\napp context\n</system-reminder>"},
  {type: "text", text: "Make the parser strict about trailing commas."},
  {type: "image", source: {type: "base64", data: "AAAA"}}]}}'
row --arg t 2026-10-27T10:04:00.000Z '{type: "user", timestamp: $t, origin: {kind: "human"}, message: {role: "user", content: "<system-reminder>\nctx\n</system-reminder>\nShip the array fix first."}}'
user 2026-10-27T10:05:00.000Z peer 'Another Claude session sent a message: a subagent report'
row --arg t 2026-10-27T10:06:00.000Z '{type: "attachment", timestamp: $t, attachment: {type: "queued_command", commandMode: "task-notification", origin: {kind: "task-notification"}, prompt: "<task-notification>done</task-notification>"}}'
row --arg t 2026-10-27T10:07:30.000Z '{type: "attachment", timestamp: $t, attachment: {type: "queued_command", commandMode: "prompt", origin: {kind: "human"}, prompt: "Never auto-fix user input; report it."}}'
user 2026-10-27T10:09:00.000Z human '<command-name>/fwd:auto-context</command-name><command-args>next: the array case</command-args>'
assistant 2026-10-27T10:20:00.000Z $'Recorded the trailing-comma ruling.\n\nRecord reviewed at 2026-10-27T10:20Z'
skill_body 2026-10-27T10:22:00.000Z 'Base directory for this skill: /x. The last line is exactly Record reviewed at 2026-10-28T09:00Z, for example.'
user 2026-10-27T10:25:00.000Z human 'Allow trailing commas in arrays only.'

messages=$("$scripts/user-messages.sh" "$transcript")
check 'user words in a block beside a system reminder are kept' grep -qxF $'2026-10-27T10:00:00.000Z\tturn\tMake the parser strict about trailing commas.\\n[image]' <<< "$messages"
check 'user words in the same text as a system reminder are kept, the reminder is cut' grep -qxF $'2026-10-27T10:04:00.000Z\tturn\tShip the array fix first.' <<< "$messages"
check 'a message typed mid-turn is kept' grep -q $'mid-turn\tNever auto-fix' <<< "$messages"
check 'slash-command arguments are kept' grep -q $'command\t/fwd:auto-context next: the array case' <<< "$messages"
check 'peer reports, task notifications and skill bodies are left out' test "$(wc -l <<< "$messages" | tr -d ' ')" = 5

check 'SINCE to the minute keeps a message within that minute' grep -q 'Never auto-fix' <<< "$("$scripts/user-messages.sh" "$transcript" 2026-10-27T10:07Z)"
check 'SINCE drops earlier messages' test "$("$scripts/user-messages.sh" "$transcript" 2026-10-27T10:07Z | wc -l | tr -d ' ')" = 3
check 'a SINCE that is not a time is refused' bash -c '! "$0" "$1" yesterday' "$scripts/user-messages.sh" "$transcript"

check 'last-review starts after the last line of the previous review, not at the example in a later skill body' \
  test "$("$scripts/user-messages.sh" "$transcript" last-review)" = $'2026-10-27T10:25:00.000Z\tturn\tAllow trailing commas in arrays only.'
grep -v 'Recorded the trailing-comma ruling' "$transcript" > "$work/no-review.jsonl"
check 'last-review with no previous review prints every message' test "$("$scripts/user-messages.sh" "$work/no-review.jsonl" last-review | wc -l | tr -d ' ')" = 5


# Two reviews of a session's own, the second with its time to the second and a message typed while it
# ran, and after it what is no review of its own.
again=$work/two-reviews.jsonl
cp "$transcript" "$again"
transcript=$again
user 2026-10-27T10:40:07.200Z human 'And name the row.'
assistant 2026-10-27T10:41:00.000Z $'Recorded the arrays ruling.\n\nRecord reviewed at 2026-10-27T10:40:07Z\n'
user 2026-10-27T10:45:00.000Z human 'Report the position too.'
since_the_last=$'2026-10-27T10:40:07.200Z\tturn\tAnd name the row.\n2026-10-27T10:45:00.000Z\tturn\tReport the position too.'
check 'last-review starts at the time on the last line of the latest of two reviews, given to the second, with what was typed while that review ran' test "$("$scripts/user-messages.sh" "$again" last-review)" = "$since_the_last"
assistant 2026-10-27T10:50:00.000Z 'The other session ended with: Record reviewed at 2026-10-27T10:49Z'
assistant 2026-10-27T10:51:00.000Z $'The next one ends so:\n```\nRecord reviewed at 2026-10-28T09:00Z\n```\nShall I write it?'
check 'neither a sentence that quotes the last line of a review nor an example of one is taken for a review' test "$("$scripts/user-messages.sh" "$again" last-review)" = "$since_the_last"
row --arg t 2026-10-27T10:52:00.000Z '{type: "assistant", isSidechain: true, timestamp: $t, message: {role: "assistant", content: [{type: "text", text: "Record reviewed at 2026-10-27T10:52Z"}]}}'
check 'nor is a review that a subagent ran' test "$("$scripts/user-messages.sh" "$again" last-review)" = "$since_the_last"
transcript=$work/session.jsonl

row --arg t 2026-10-27T10:30:00.000Z '{type: "user", timestamp: $t, message: {role: "user", content: "auto-context: this session was reset; what follows was kept."}}'
check 'what the mod writes is not taken for the user’s words' test "$("$scripts/user-messages.sh" "$transcript")" = "$messages"
row --arg t 2026-10-27T10:31:00.000Z '{type: "user", timestamp: $t, message: {role: "user", content: "auto-handoff: this session was reset; what follows was kept."}}'
check 'what the mod wrote before it was renamed is not taken for the user’s words' test "$("$scripts/user-messages.sh" "$transcript")" = "$messages"

named=$work/named.jsonl
jq -cn '{type: "user", timestamp: "2026-10-27T11:00:00.000Z", origin: {kind: "human"}, message: {role: "user", content: "auto-context: turn it off for this session."}},
  {type: "attachment", timestamp: "2026-10-27T11:01:00.000Z", attachment: {type: "queued_command", commandMode: "prompt", origin: {kind: "human"}, prompt: "auto-context: and leave it off."}}' > "$named"
check 'a message that names the user as its origin is theirs, though it begins as what the mod writes does' \
  test "$("$scripts/user-messages.sh" "$named" | cut -f 2,3)" = $'turn\tauto-context: turn it off for this session.\nmid-turn\tauto-context: and leave it off.'

# For each rule on what is not the user's, a row that this rule alone catches: its words are ordinary,
# or it names no origin.
others=$work/others.jsonl
check 'the words of another session, of a subagent, of a compaction’s summary and of a skill’s body are not the user’s, nor is what others have queued' test -z "$(
  jq -cn '{type: "user", timestamp: "2026-10-27T11:20:00.000Z", message: {role: "user", content: "Land the parser first."}} as $row
    | {type: "attachment", timestamp: "2026-10-27T11:21:00.000Z", attachment: {type: "queued_command", commandMode: "prompt", prompt: "Land the parser first."}} as $queued
    | $row + {origin: {kind: "peer"}},
      $row + {isSidechain: true},
      $row + {isCompactSummary: true},
      $row + {isMeta: true},
      ($row | .message.content = "Base directory for this skill: /x. Land the parser first."),
      ($queued | .attachment.origin = {kind: "peer"}),
      ($queued | .attachment.commandMode = "task-notification")' > "$others"
  "$scripts/user-messages.sh" "$others")"

quoting=$work/quoting.jsonl
jq -cn '{type: "user", timestamp: "2026-10-27T11:10:00.000Z", origin: {kind: "human"}, message: {role: "user", content: "Leave rows with \"type\": \"tool_result\" out."}},
  {type: "user", timestamp: "2026-10-27T11:11:00.000Z", message: {role: "user", content: [{type: "tool_result", tool_use_id: "tu1", content: [{type: "text", text: "12 rows"}]}]}}' > "$quoting"
check 'a message that names a kind of row in quotes is printed, and a tool’s result is not' \
  test "$("$scripts/user-messages.sh" "$quoting" | cut -f 3)" = 'Leave rows with "type": "tool_result" out.'

answers=$work/answers.jsonl
for time in 06:10 06:10 06:12; do jq -cn --arg t "2026-10-27T$time:00.000Z" '{type: "user", timestamp: $t, origin: {kind: "human"}, message: {role: "user", content: "yes"}}'; done > "$answers"
check 'a row that the transcript holds twice is printed once, and the same words said at another time are printed again' \
  test "$("$scripts/user-messages.sh" "$answers")" = $'2026-10-27T06:10:00.000Z\tturn\tyes\n2026-10-27T06:12:00.000Z\tturn\tyes'

printf '{"type": "user", "timestamp": "2026-10-27T10:59:59.000Z", "message": {"con' >> "$transcript"
check 'a half-written last line, as in a live transcript, is skipped' test "$("$scripts/user-messages.sh" "$transcript")" = "$messages"

# A session whose folder was renamed: an old copy of its transcript, in
# the folder that is listed first, and the live one.
config=$work/config; mkdir -p "$config/projects/a-folder" "$config/projects/its-new-name"
grep -v 'Allow trailing commas in arrays only' "$transcript" > "$config/projects/a-folder/abc.jsonl"
touch -t 202611030000 "$config/projects/a-folder/abc.jsonl"
cp "$transcript" "$config/projects/its-new-name/abc.jsonl"
check 'a session named by its id is read from the copy written to last' grep -q 'Allow trailing commas in arrays only' <<< "$(CLAUDE_CONFIG_DIR=$config "$scripts/user-messages.sh" --session abc last-review)"
check 'a session with no transcript is refused' bash -c '! CLAUDE_CONFIG_DIR=$1 "$0" --session nosuch' "$scripts/user-messages.sh" "$config"
check 'and the refusal says why' bash -c 'CLAUDE_CONFIG_DIR=$1 "$0" --session nosuch 2>&1 | grep -qx "user-messages.sh: no transcript for session nosuch"' "$scripts/user-messages.sh" "$config"

[ "$failures" -eq 0 ] && echo 'all checks pass' || { echo "$failures failing"; exit 1; }
