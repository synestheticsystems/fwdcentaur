#!/usr/bin/env bash
# Tests review-inputs.sh against made-up transcripts in a throwaway folder and a made-up fwd;
# nothing under ~/.claude is read or written, and no fwd daemon is reached.
# usage: test-review-inputs.sh   (prints one line per check, exits 1 if any fails)
set -uo pipefail
scripts=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d) || exit 1
trap 'rm -rf "$work"' EXIT
failures=0
export CLAUDE_CONFIG_DIR=$work/config
mkdir -p "$CLAUDE_CONFIG_DIR/projects/p" "$work/plain"
# No fwd of this machine's stays on the PATH, since the script would read its daemon: a case that
# wants one puts a made-up fwd first.
PATH=$(tr ':' '\n' <<< "$PATH" | while read -r dir; do [ -x "$dir/fwd" ] || printf '%s:' "$dir"; done)
export PATH=${PATH%:}

check() {  # check DESCRIPTION COMMAND...: passes when the command succeeds
  local description=$1; shift
  if "$@" >/dev/null 2>&1; then echo "pass  $description"; else echo "FAIL  $description"; failures=$((failures + 1)); fi
}
said() { jq -cn --arg t "$2" --arg text "$3" '{type: "user", timestamp: $t, origin: {kind: "human"}, message: {role: "user", content: $text}}' >> "$CLAUDE_CONFIG_DIR/projects/p/$1.jsonl"; }
fake_fwd() { mkdir -p "$work/$1" && printf '#!/bin/sh\n%s\n' "$2" > "$work/$1/fwd" && chmod +x "$work/$1/fwd"; }   # fake_fwd NAME BODY
with() { local fwd=$1; shift; (cd "$work/plain" && PATH="$work/$fwd:$PATH" "$scripts/review-inputs.sh" "$@"); }   # with FAKE SESSION
messages() { awk '/^The user.s own messages since the last review/ {on = 1; next} on && /^$/ {exit} on'; }   # that part of the output
intentions() { awk '/^This session.s Active Intentions, as fwd holds them:$/ {on = 1; next} on && /^$/ {exit} on'; }   # that part of the output

reviewed() { jq -cn --arg t "$2" --arg at "$3" '{type: "assistant", timestamp: $t, message: {role: "assistant", content: [{type: "text", text: "Next: land parity.\n\nRecord reviewed at \($at)"}]}}' >> "$CLAUDE_CONFIG_DIR/projects/p/$1.jsonl"; }

said short 2026-11-13T05:00:00.000Z 'Land parity first.'
reviewed short 2026-11-13T05:06:00.000Z 2026-11-13T05:05Z
said short 2026-11-13T05:10:00.000Z 'And keep the core small.'
out=$(cd "$work/plain" && "$scripts/review-inputs.sh" short)
check 'it gives the time for the hand-over’s last line' grep -qE '^Time now: [0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}Z$' <<< "$out"
check 'it prints the user’s messages since the last review, and no earlier one' test "$(messages <<< "$out")" = $'2026-11-13T05:10:00.000Z\tturn\tAnd keep the core small.'
said quiet 2026-11-13T05:00:00.000Z 'Land parity first.'
reviewed quiet 2026-11-13T05:06:00.000Z 2026-11-13T05:05Z
check 'where the user has said nothing since then it says (none)' test "$(cd "$work/plain" && "$scripts/review-inputs.sh" quiet | messages)" = '(none)'
check 'outside a repository it says so' grep -qx '(not a git repository)' <<< "$out"
check 'without fwd it says this work keeps no intentions in fwd' test "$(intentions <<< "$out")" = '(fwd is not installed here, so this work keeps no intentions in fwd)'

minute() { printf '2026-11-13T05:%02d:00.000Z' "$1"; }   # sixty messages, a minute apart
for i in $(seq 0 59); do said long "$(minute "$i")" "message $i $(printf 'padding %.0s' $(seq 1 80))"; done
out=$(cd "$work/plain" && "$scripts/review-inputs.sh" long)
check 'more messages than fit are cut at a whole message, under what the engine keeps whole' test "$(printf '%s' "$out" | wc -c | tr -d ' ')" -lt 28000
shown=$(grep -c $'\tturn\tmessage ' <<< "$out")
check 'and the rest are counted, with the command that prints them from the first one left out' grep -qF "$((60 - shown)) more did not fit here, from $(minute "$shown") on. Print them with: $scripts/user-messages.sh --session long $(minute "$shown")" <<< "$out"
printed_command() { sed -n "s/.*$1: //p" | sed 's/)$//'; }   # the command that stands after these words at the end of a line
check 'that command prints exactly the messages left out' test "$(bash -c "$(printed_command 'Print them with' <<< "$out")" | wc -l | tr -d ' ')" = "$((60 - shown))"

# fwd's answer for the session: its Active Intentions, then what else its agent holds, which the
# review reads on its own; guidance for agents goes to standard error. It is asked for them with no
# daemon started for it, within thirty seconds, up to 8,000 characters, and as text. The arguments are
# counted too, since a flag quoted together with its value reads the same once they are joined.
fake_fwd held '[ $# -eq 10 ] && [ "$*" = "context --session short --no-autostart --timeout 30 --max-chars 8000 --format text" ] || exit 3
echo "fwd: This command works in no scope." >&2
cat <<EOF
Active Intentions (1):
Ab12Cd34 Readers keep their place
  @dana, 2026-11-13:
    The list stays where I left it.
fwdcentaur context for lead-demo (lead) in demo.
Assigned to you (1):
Ef56Gh78 Retry on disconnect [in_progress]
EOF'
out=$(with held short)
check 'it prints the session’s intentions as fwd holds them, up to the line that opens the rest, without fwd’s guidance' \
  test "$(intentions <<< "$out")" = $'Active Intentions (1):\nAb12Cd34 Readers keep their place\n  @dana, 2026-11-13:\n    The list stays where I left it.'
check 'the intentions come before the user’s messages' test "$(grep -m1 -oE 'Readers keep their place|And keep the core small' <<< "$out")" = 'Readers keep their place'

fake_fwd none 'printf "fwdcentaur context for lead-demo (lead) in demo.\nUse \`fwd inbox pop\` to read notifications.\n"'
check 'with no intentions recorded for the session it says (none)' test "$(intentions <<< "$(with none short)")" = '(none)'

fake_fwd unbound 'echo "fwd: nothing to show: no principal is bound to the own thread of the session short in any project. Its agent names itself with \`fwd principal add <name> --role <role>\`, or a principal that exists already is bound to it (\`fwd principal bind\`)."'
check 'a session with no principal in fwd is said not to use it, with no hint to join a project' \
  test "$(intentions <<< "$(with unbound short)")" = '(none: this session has no principal in fwd)'

fake_fwd down 'echo "fwd: the daemon is not running" >&2; echo "Usage: fwd daemon start" >&2; exit 1'
out=$(with down short); status=$?
check 'when fwd fails, it still exits 0 and says the intentions could not be read, why, and what to run' \
  test "$status $(intentions <<< "$out")" = '0 (could not be read: fwd: the daemon is not running. Run it yourself: fwd context --session short)'
fake_fwd late 'echo "fwd: nothing to show: it did not finish within 30s"'
out=$(with late short); status=$?
check 'when fwd runs out of time, it still exits 0 and says so the same way' \
  test "$status $(intentions <<< "$out")" = '0 (could not be read: it did not finish within 30s. Run it yourself: fwd context --session short)'

# Past its bound fwd keeps every title but leaves out the last intentions' words, and its answer's
# last line, after the rest of what the agent holds, says how many kept theirs.
fake_fwd wordless 'cat <<EOF
Active Intentions (2):
Ab12Cd34 Readers keep their place
  @dana, 2026-11-13:
    The list stays where I left it.
Ij90Kl12 Pages open without a wait
fwdcentaur context for lead-demo (lead) in demo.
fwd: 1 of 2 active intentions with their words fit, since this session holds more than the 8000 characters of this text can give: \`fwd context --session short --format text\` prints every intention whole, \`fwd inbox --unread\` every unread notification
EOF'
check 'when fwd left out some intentions’ words, it says how many kept theirs and what prints them all' \
  test "$(intentions <<< "$(with wordless short)")" = $'Active Intentions (2):\nAb12Cd34 Readers keep their place\n  @dana, 2026-11-13:\n    The list stays where I left it.\nIj90Kl12 Pages open without a wait\n(1 of these 2 intentions are shown with their words; fwd left out the others\' words to keep within its bound. Print all of them with: fwd context --session short --format text)'

# Intentions at the bound fwd is given, 8,000 bytes in eighty lines, before the sixty long messages.
for i in $(seq -w 1 80); do printf '  intention %s %084d\n' "$i" 0; done > "$work/many"
fake_fwd bound "cat '$work/many'; echo 'fwdcentaur context for lead-demo (lead) in demo.'"
out=$(with bound long)
alone=$shown
shown=$(grep -c $'\tturn\tmessage ' <<< "$out")
whole_and_under() { [ "$(intentions <<< "$out")" = "$(cat "$work/many")" ] && [ "$(printf '%s' "$out" | wc -c | tr -d ' ')" -lt 28000 ]; }
check 'intentions at their bound are printed whole, and the whole stays under what the engine keeps whole' whole_and_under
gave_way() { [ "$shown" -lt "$alone" ] && grep -qF "$((60 - shown)) more did not fit here, from $(minute "$shown") on. Print them with: $scripts/user-messages.sh --session long $(minute "$shown")" <<< "$out"; }
check 'the messages give them the room: fewer fit, cut at a whole message, and the rest are counted with the command that prints them' gave_way

check 'a session with no transcript still exits 0, and says what to run' bash -c 'cd "$1" && out=$("$0" nosuch) && grep -q "could not be read" <<< "$out"' "$scripts/review-inputs.sh" "$work/plain"
check 'and why it could not be read' grep -qF '(could not be read: user-messages.sh: no transcript for session nosuch. Run it yourself: ' <<< "$(cd "$work/plain" && "$scripts/review-inputs.sh" nosuch)"

# A checkout whose path holds what a shell would take apart.
odd="$work/a \"checkout\" with \$HOME in it"
mkdir -p "$odd" && cp "$scripts"/* "$odd"
out=$(cd "$work/plain" && "$odd/review-inputs.sh" long)
check 'from a checkout with a space in its path the command that prints the rest of the messages runs' \
  test "$(bash -c "$(printed_command 'Print them with' <<< "$out")" | wc -l | tr -d ' ')" = "$((60 - $(grep -c $'\tturn\tmessage ' <<< "$out")))"
out=$(cd "$work/plain" && "$odd/review-inputs.sh" nosuch)
check 'and so does the one that prints the messages where they could not be read' \
  grep -qx 'user-messages.sh: no transcript for session nosuch' <<< "$(bash -c "$(printed_command 'Run it yourself' <<< "$out")" 2>&1)"

export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1   # what this machine's git is set to changes neither the commits here nor the status
state() { awk 'on; /^Repository in the working directory:$/ {on = 1}'; }   # that part of the output
in_repo() { (cd "$work/repo" && "$scripts/review-inputs.sh" short); }
commit() { git -C "$work/repo" -c user.name=t -c user.email=t@example.com commit -q --allow-empty -m "$1"; }
git init -q --bare "$work/upstream" && git init -q -b main "$work/repo"
touch "$work/repo/new-file"
check 'inside a repository it prints its status, and says where its branch has no upstream' \
  test "$(in_repo | state)" = $'## No commits yet on main\n?? new-file\nCommits not yet pushed:\n(no upstream branch)'
commit 'Pushed already' && git -C "$work/repo" push -q "$work/upstream" main && git -C "$work/repo" remote add origin "$work/upstream" &&
  git -C "$work/repo" fetch -q origin && git -C "$work/repo" branch -q --set-upstream-to origin/main
check 'where every commit is pushed it says so' test "$(in_repo | state | tail -2)" = $'Commits not yet pushed:\n(none)'
commit 'Not pushed yet'
check 'and otherwise it lists the ones that are not' test "$(in_repo | state | tail -2 | sed 's/^[0-9a-f]* //')" = $'Commits not yet pushed:\nNot pushed yet'

for i in $(seq 1 24); do commit "Commit $i"; done
for i in $(seq 1 60); do touch "$work/repo/file-$i"; done
out=$(in_repo | state)
left_out() { [ "$(grep -c '^??' <<< "$out")" -eq 39 ] && grep -qxF '(22 more left out. Print them all with: git status --short --branch)' <<< "$out"; }
check 'a long status is cut, with how many lines are left out and the command that prints them' left_out
check 'and so are many commits' grep -qxF "(5 more left out. Print them all with: git log --oneline '@{u}..')" <<< "$out"

# Each part at its longest: forty paths of 700 bytes, twenty commits of 200, and the intentions and
# the messages of the cases above.
long_name=$(printf 'directory-%.0s' $(seq 1 23))
for i in $(seq 1 40); do mkdir -p "$work/repo/$long_name$i/$long_name/$long_name" && touch "$work/repo/$long_name$i/$long_name/$long_name/f"; done
git -C "$work/repo" add -A
for i in $(seq 1 20); do git -C "$work/repo" -c user.name=t -c user.email=t@example.com commit -q --allow-empty --only -m "Commit $(printf 'of many words %.0s' $(seq 1 14))"; done
out=$(cd "$work/repo" && PATH="$work/bound:$PATH" "$scripts/review-inputs.sh" long)
each_cut() { [ "$(intentions <<< "$out")" = "$(cat "$work/many")" ] && [ "$(grep -c 'more did not fit here\|more left out\. Print them all with: git' <<< "$out")" -eq 3 ]; }
check 'with long paths, long commits and many messages each of them is cut, and the intentions are whole' each_cut
check 'and the whole stays under what the engine keeps whole' test "$(printf '%s' "$out" | wc -c | tr -d ' ')" -lt 28000

[ "$failures" -eq 0 ] && echo 'all checks pass' || { echo "$failures failing"; exit 1; }
