#!/usr/bin/env bash
# Prints what a record review reads first, so the review spends no request of its own on it: the
# time now, this session's Active Intentions as fwd holds them, the user's own messages since this
# session's last review, and the state of the repository in the working directory. The intentions
# are printed from fwd because a review that states them from memory rewords them a little at
# every reset and loses some; the review states them as recorded. The auto-context mod runs it as
# the auto-context or the handoff skill loads and puts what it prints at the end of the skill's
# text; a review that finds nothing gathered runs it itself. One input that cannot be read must not
# cost the review the others, so it always exits 0 and says in its output what it could not do.
# The engine keeps about 28,000 characters of a command's output whole and replaces anything longer
# with a short preview. So the intentions take what they need, up to the bound fwd is given, the
# repository's state has a bound of its own, and the messages are cut to fit what those two leave.
# Each cut falls at a whole message or line, and says how many are left out and what prints them.
# usage: review-inputs.sh SESSION_ID
set -uo pipefail
export LC_ALL=C   # sizes below are bytes, never fewer than the characters the engine counts
scripts=$(cd "$(dirname "$0")" && pwd)
id=${1:-}
messages=$(printf '%q --session %q' "$scripts/user-messages.sh" "$id")   # as the review can run it, whatever stands in the path
room=24000
# How many seconds fwd may take to answer. On a loaded machine this read took 8 to 15, and one that
# gives up costs the review one more request at a full context. The mod gives the whole script two
# minutes.
fwd_answers_within=30

# Prints the lines it reads up to a number of them and of bytes, and then how many it left out and the
# command that prints them all.
first_lines() {  # first_lines LINES BYTES COMMAND
  awk -v lines="$1" -v bytes="$2" -v all="$3" '
    { used += length($0) + 1; if (NR > lines || used > bytes) left++; else print }
    END { if (left) printf "(%d more left out. Print them all with: %s)\n", left, all }'
}

repository_state() {
  if ! git rev-parse --is-inside-work-tree >/dev/null 2>&1; then
    echo "(not a git repository)"
    return
  fi
  git status --short --branch 2>&1 | first_lines 40 3000 'git status --short --branch'
  echo "Commits not yet pushed:"
  local commits
  if commits=$(git log --oneline '@{u}..' 2>/dev/null); then
    printf '%s\n' "${commits:-(none)}" | first_lines 20 2000 "git log --oneline '@{u}..'"
  else
    echo "(no upstream branch)"
  fi
}
repository=$(repository_state)
room=$((room - ${#repository}))

echo "Time now: $(date -u +%Y-%m-%dT%H:%MZ)"
echo

# fwd context prints the session's Active Intentions ahead of the rest of what its agent holds, which
# the review reads on its own, so its answer is cut at the line that opens that rest. Given
# --timeout it ends within that time and exits 0 whatever happens, and when it has nothing to show
# its answer is one line that says why. It writes guidance for agents to standard error, in no
# fixed order with its answer, so standard error is shown only when fwd fails.
echo "This session's Active Intentions, as fwd holds them:"
if ! command -v fwd >/dev/null 2>&1; then
  echo "(fwd is not installed here, so this work keeps no intentions in fwd)"
else
  errors=$(mktemp)
  trap 'rm -f "$errors"' EXIT
  intentions=$(fwd context --session "$id" --no-autostart --timeout "$fwd_answers_within" --max-chars 8000 --format text 2>"$errors")
  status=$?
  if [ "$status" -ne 0 ]; then
    why=$(head -1 "$errors")
    echo "(could not be read: ${why:-fwd context exited with status $status}. Run it yourself: fwd context --session $id)"
  elif [[ $intentions == "fwd: nothing to show: no principal is bound to "* ]]; then
    # The session does not use fwd. fwd's answer goes on to tell the agent to name itself, which a
    # review must never pass on: joining a project is the user's choice, not a reset's.
    echo "(none: this session has no principal in fwd)"
  elif [[ $intentions == "fwd: nothing to show: "* ]]; then
    echo "(could not be read: ${intentions#fwd: nothing to show: }. Run it yourself: fwd context --session $id)"
  else
    # Past its bound fwd leaves out the words of the last intentions, never a title, and says so in
    # its answer's last line, which the cut drops: the review must still see that words are missing.
    last=${intentions##*$'\n'}
    words_left='^fwd: ([0-9]+) of ([0-9]+) active intentions with their words'
    intentions=$(printf '%s\n' "$intentions" | awk '/^fwdcentaur context /{rest = 1} !rest')   # reads to the end: an early exit would break the pipe
    if [[ $last =~ $words_left ]]; then
      intentions+=$'\n'"(${BASH_REMATCH[1]} of these ${BASH_REMATCH[2]} intentions are shown with their words; fwd left out the others' words to keep within its bound. Print all of them with: fwd context --session $id --format text)"
    fi
    printf '%s\n' "${intentions:-(none)}"
    room=$((room - ${#intentions}))
  fi
fi

echo
echo "The user's own messages since the last review, oldest first (time, kind, text):"
if rows=$("$scripts/user-messages.sh" --session "$id" last-review 2>&1); then
  if [ -z "$rows" ]; then
    echo "(none)"
  else
    printf '%s\n' "$rows" | again=$messages awk -F'\t' -v max="$room" '
      { used += length($0) + 1; if (used > max) { if (!left) from = $1; left++ } else print }
      END { if (left) printf "\n%d more did not fit here, from %s on. Print them with: %s %s\n", left, from, ENVIRON["again"], from }'   # through the environment, since -v takes the backslashes out
  fi
else
  echo "(could not be read: $rows. Run it yourself: $messages last-review)"
fi

echo
echo "Repository in the working directory:"
printf '%s\n' "$repository"
exit 0
