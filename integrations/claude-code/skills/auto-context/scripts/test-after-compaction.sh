#!/usr/bin/env bash
# Tests after-compaction.sh, and hand-over.sh as it calls it, against made-up transcripts in a
# throwaway folder; nothing under ~/.claude is read or written. Each transcript stands as the hook
# finds it: the compaction that just ran has written none of its rows yet.
# usage: test-after-compaction.sh   (prints one line per check, exits 1 if any fails)
set -uo pipefail
scripts=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d) || exit 1
trap 'rm -rf "$work"' EXIT
failures=0

check() {  # check DESCRIPTION COMMAND...: passes when the command succeeds
  local description=$1; shift
  if "$@" >/dev/null 2>&1; then echo "pass  $description"; else echo "FAIL  $description"; failures=$((failures + 1)); fi
}

# Appends one transcript row to FILE; the JSON is built by jq so the text needs no escaping by hand.
# A third word is the row's id, a fourth the time it is stamped with.
assistant() { jq -cn --arg text "$2" --arg row "${3:-}" --arg time "${4:-}" '{type: "assistant", message: {role: "assistant", content: [{type: "thinking", thinking: "x"}, {type: "text", text: $text}]}} | if $row == "" then . else .uuid = $row end | if $time == "" then . else .timestamp = $time end' >> "$1"; }
side_agent() { jq -cn --arg text "$2" '{type: "assistant", isSidechain: true, message: {role: "assistant", content: [{type: "text", text: $text}]}}' >> "$1"; }
user() { jq -cn --arg text "$2" '{type: "user", message: {role: "user", content: $text}}' >> "$1"; }
summary() { jq -cn --arg text "$2" '{type: "user", isCompactSummary: true, message: {role: "user", content: $text}}' >> "$1"; }
# The row an earlier compaction began the next stretch with, stamped with the time it ran.
boundary() { jq -cn --arg time "$2" '{type: "system", subtype: "compact_boundary", content: "Conversation compacted", timestamp: $time}' >> "$1"; }
# What the engine hands the hook after a compaction of the transcript FILE; a second word is the row
# a mod says it kept.
hook_input() { jq -cn --arg p "$1" --arg kept "${2:-}" '{transcript_path: $p, source: "compact"} | if $kept == "" then . else .auto_context_kept_row = $kept end'; }
# Runs the script as the hook does, on the same words, with the reset turned on
# unless `switch` says otherwise.
after() { hook_input "$@" | CLAUDE_PLUGIN_OPTION_AUTOCONTEXT=${switch-true} "$scripts/after-compaction.sh"; }

# A hand-over with what a shell would mangle: quotes, backticks, a dollar sign, a blank line.
handover=$'**Intentions**\n1. Land parity on main. "we DO need to get it live soon" (11 Nov, `D223`). Clear; aligned.\n\nCost so far: $40.\n\nRecord reviewed at 2026-11-13T02:06Z'

t=$work/last.jsonl
assistant "$t" 'work of an earlier stretch' '' 2026-11-12T20:00:00.000Z
boundary "$t" 2026-11-12T21:00:00.000Z
summary "$t" 'This session is being continued. Intentions: land parity (D223).'
assistant "$t" 'earlier work' '' 2026-11-13T01:00:00.000Z
assistant "$t" "$handover" '' 2026-11-13T02:06:00.000Z
out=$(after "$t")
check 'it says where the transcript is' grep -qF "is still at $t." <<< "$out"
check 'a hand-over the session wrote last in the stretch is printed exactly as written' test "${out#*this stands.$'\n\n'}" = "$handover"
check 'with the reset turned off, the script that runs after a compaction prints nothing for the same transcript' test -z "$(switch=false after "$t")"
check 'nor where nobody has set the switch' test -z "$(unset CLAUDE_PLUGIN_OPTION_AUTOCONTEXT; hook_input "$t" | "$scripts/after-compaction.sh")"

t=$work/no-review.jsonl
assistant "$t" "$handover" '' 2026-11-13T02:06:00.000Z
boundary "$t" 2026-11-13T02:08:00.000Z
summary "$t" 'This session is being continued.'
assistant "$t" 'Then more work was done, with no review after it.' '' 2026-11-13T03:00:00.000Z
check 'a compaction whose stretch holds no hand-over prints only where the transcript is, whatever an earlier stretch wrote' test "$(after "$t" | wc -l | tr -d ' ')" = 1

t=$work/side-agent.jsonl
assistant "$t" "$handover"
side_agent "$t" 'A subagent reported after the hand-over.'
out=$(after "$t")
check 'what a subagent said after the hand-over does not count as the session’s' test "${out#*this stands.$'\n\n'}" = "$handover"

t=$work/local-command.jsonl
assistant "$t" "$handover"
user "$t" '<command-name>/model</command-name>'
out=$(after "$t")
check 'a command the person ran after it, which the session did not answer, leaves it printed as the last thing said' test "${out#*this stands.$'\n\n'}" = "$handover"
user "$t" '<command-name>/model</command-name><command-args>opus</command-args>'
out=$(after "$t")
check 'and so does one with words of its own' test "${out#*this stands.$'\n\n'}" = "$handover"

t=$work/told.jsonl
assistant "$t" 'earlier work' row-1
assistant "$t" "$handover" row-2
check 'a hand-over a mod says it kept, naming its row, is not printed a second time' test "$(after "$t" row-2 | wc -l | tr -d ' ')" = 1
out=$(after "$t")
check 'with no word from a mod it is printed exactly as written' test "${out#*this stands.$'\n\n'}" = "$handover"
out=$(after "$t" row-1)
check 'a mod that names another row leaves it printed' test "${out#*this stands.$'\n\n'}" = "$handover"

# A turn a background task's notification started after the hand-over, before the compaction ran.
t=$work/followed.jsonl
assistant "$t" "$handover" row-2
user "$t" '<task-notification>done</task-notification>'
assistant "$t" 'The check printed its token.' row-3
out=$(after "$t")
check 'a hand-over followed by a turn, with no word from a mod, is printed exactly as written' test "${out#*came after it.$'\n\n'}" = "$handover"
check 'under a first line that says more was said after it' grep -qF 'exactly as written; more was said after it.' <<< "$out"
check 'and that what is above stands on what came after it' grep -qF 'this stands on the intentions and the record, and what is above on what came after it.' <<< "$out"
check 'but after what the user said there' grep -qF 'What the user said after it comes first.' <<< "$out"
check 'a hand-over a mod kept with the turn after it prints only where the transcript is' test "$(after "$t" row-2 | wc -l | tr -d ' ')" = 1

t=$work/reviewed-again.jsonl
assistant "$t" $'**Intentions**\n1. Land parity.\n\nRecord reviewed at 2026-11-13T01:00Z'
user "$t" 'Look again.'
assistant "$t" "$handover"
out=$(after "$t")
check 'of two hand-overs in the stretch the later is printed, as the last thing said' test "${out#*this stands.$'\n\n'}" = "$handover"

# What else shows that the conversation went on after the hand-over, with nothing said by the session.
went_on() { local t=$work/$1.jsonl; assistant "$t" "$handover"; cat >> "$t"; local out; out=$(after "$t"); test "${out#*came after it.$'\n\n'}" = "$handover"; }
check 'a correction of the user’s that the session did not answer counts as said after it' went_on corrected \
  <<< '{"type": "user", "origin": {"kind": "human"}, "message": {"role": "user", "content": "No: drop parity, ship search first."}}'
check 'and so does one typed while a turn ran' went_on corrected-mid-turn \
  <<< '{"type": "attachment", "attachment": {"type": "queued_command", "commandMode": "prompt", "origin": {"kind": "human"}, "prompt": "No: drop parity."}}'
check 'and so does a tool that the session called with no word' went_on tool-call \
  <<< '{"type": "assistant", "message": {"role": "assistant", "content": [{"type": "tool_use", "id": "tu1", "name": "Bash", "input": {"command": "ls"}}]}}'

# What a mod that kept the hand-over leaves: the compaction's boundary, its note, and the
# hand-over again under a row of its own, stamped with the time it was first written.
t=$work/kept.jsonl
assistant "$t" "$handover" row-2 2026-11-13T02:06:00.000Z
boundary "$t" 2026-11-13T02:06:00.150Z
user "$t" 'auto-context: this session was reset.'
assistant "$t" "$handover" row-5 2026-11-13T02:06:00.000Z
check 'a hand-over a mod kept at the last compaction is not printed again at the next, though its copy was the last thing said' test "$(after "$t" | wc -l | tr -d ' ')" = 1
assistant "$t" 'Work went on in the new stretch, with no review.' row-6 2026-11-13T03:00:00.000Z
check 'nor once the new stretch has gone on with no review' test "$(after "$t" | wc -l | tr -d ' ')" = 1
next=$'**Intentions**\n1. Land parity on main. Clear; aligned.\n\nRecord reviewed at 2026-11-13T05:10Z'
assistant "$t" "$next" row-7 2026-11-13T05:10:00.000Z
user "$t" 'A message typed during the review.'
assistant "$t" 'Answered it.' row-8 2026-11-13T05:12:00.000Z
out=$(after "$t")
check 'the hand-over the new stretch wrote is the one printed, though a turn followed it' test "${out#*came after it.$'\n\n'}" = "$next"

t=$work/half-written.jsonl
assistant "$t" "$handover"
printf '{"type": "user", "isCompactSummary": true, "message": {"con' >> "$t"
check 'a half-written last line, as in a live transcript, is skipped' grep -qF 'Record reviewed at 2026-11-13T02:06Z' <<< "$(after "$t")"

says() { local said status; said=$("${@:2}"); status=$?; [ "$status" -eq 0 ] && [ "$said" = "$1" ]; }   # says WORDS COMMAND...: it prints these words alone, and does not fail
unread='Whether this session wrote a hand-over before it was compacted just now could not be read:'
on_input() { printf '%s' "$1" | CLAUDE_PLUGIN_OPTION_AUTOCONTEXT=true "$scripts/after-compaction.sh"; }
check 'where the hook is handed no transcript it prints nothing and does not fail' says '' on_input '{"source": "compact"}'
check 'where the transcript it is handed is not there it says so in one line and does not fail' says "$unread there is no transcript at $work/missing.jsonl." after "$work/missing.jsonl"
said=$(on_input 'no JSON'); status=$?
check 'and so where what it is handed is no JSON' test "$status $(wc -l <<< "$said" | tr -d ' ') ${said%%(*}" = "0 1 $unread what Claude Code handed this hook is not the JSON it should be "
t=$work/no-rows.jsonl
printf '["assistant", "Record reviewed at "]\n' > "$t"
said=$(after "$t"); status=$?
check 'where the transcript cannot be read it says so after the line on where that is, and does not fail' test "$status $(grep -c "is still at $t\." <<< "$said") $(grep -c "^$unread jq: error" <<< "$said")" = '0 1 1'
mkdir -p "$work/no-jq" && ln -s "$(command -v bash)" "$(command -v dirname)" "$work/no-jq/"
without_jq() { hook_input "$1" | (PATH=$work/no-jq CLAUDE_PLUGIN_OPTION_AUTOCONTEXT=true "$BASH" "$scripts/after-compaction.sh"); }
check 'and so where jq is not on the PATH' says "$unread jq, which reads the transcript, is not on the PATH." without_jq "$work/last.jsonl"

t=$work/quoted.jsonl
assistant "$t" "$handover"
assistant "$t" $'The next one ends so:\n```\nRecord reviewed at 2026-11-13T09:00Z\n```\nShall I write it?'
assistant "$t" 'The last one ends with: Record reviewed at 2026-11-13T02:06Z'
out=$(after "$t")
check 'neither an example of a hand-over nor a sentence that quotes its last line is taken for the hand-over' test "${out#*came after it.$'\n\n'}" = "$handover"

t=$work/to-the-second.jsonl
assistant "$t" $'**Intentions**\n1. Land parity.\n\nRecord reviewed at 2026-11-13T02:06:07Z\n'
check 'a hand-over whose last line gives the time to the second is known, blank lines after it or not' grep -qx 'Record reviewed at 2026-11-13T02:06:07Z' <<< "$(after "$t")"

# A hand-over of some 14,000 characters: forty paragraphs, the review's line last.
long=$(for i in $(seq 1 40); do printf 'Intention %s. %s\n\n' "$i" "$(printf 'words of it %.0s' $(seq 1 28))"; done; printf 'Record reviewed at 2026-11-13T02:06Z')
t=$work/long.jsonl
assistant "$t" "$long"
out=$(after "$t")
check 'a hand-over too long for a hook is cut to fit what the engine adds to the context' test "$(printf '%s' "$out" | wc -c | tr -d ' ')" -le 10000
check 'the cut falls at the end of a paragraph, the first intention first' grep -qx 'Intention 1\. words of it .*' <<< "$out"
check 'and no paragraph is printed in part' test "$(grep -c '^Intention [0-9]*\. \(words of it \)\{28\}$' <<< "$out")" = "$(grep -c '^Intention ' <<< "$out")"
check 'and it ends with the command that prints all of it' grep -qF "hand-over.sh $t 2026-11-13T02:06Z" <<< "$(tail -1 <<< "$out")"
assistant "$t" 'Work went on after the hand-over.'
out=$(after "$t")
check 'one with more said after it is cut to fit as well, under its longer first line' test "$(printf '%s' "$out" | wc -c | tr -d ' ')" -le 10000
check 'and it too ends with the command that prints all of it' grep -qF "hand-over.sh $t 2026-11-13T02:06Z" <<< "$(tail -1 <<< "$out")"
check 'that command prints the whole hand-over exactly, even after more was said' test "$(tail -1 <<< "$out" | sed 's/.*Print all of it with: //' | bash)" = "$long"

# A checkout and a transcript whose paths hold what a shell would take apart.
odd="$work/a \"checkout\" with \$HOME in it"
mkdir -p "$odd" && cp "$scripts"/* "$odd"
t="$odd/long.jsonl"
assistant "$t" "$long"
out=$(hook_input "$t" | CLAUDE_PLUGIN_OPTION_AUTOCONTEXT=true "$odd/after-compaction.sh")
check 'from a checkout with a space in its path the command that prints the whole hand-over runs' test "$(bash -c "$(sed -n 's/.*Print all of it with: //p' <<< "$out")")" = "$long"
printf '%s' '{"type":"user","timestamp":"2026-11-13T01:00:00.000Z","message":{"role":"user","content":"Land parity first."}}' > "$t"
check 'and so does the one that prints the user’s words' test "$(bash -c "$(sed -n 's/.*print them with: //p' <<< "$out")" | cut -f 3)" = 'Land parity first.'

[ "$failures" -eq 0 ] && echo 'all checks pass' || { echo "$failures failing"; exit 1; }
