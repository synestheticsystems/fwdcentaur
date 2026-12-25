#!/usr/bin/env bash
# Prints the user's own messages from one Claude Code transcript, oldest first, as TSV rows:
# timestamp, kind, text (tabs and newlines escaped, images shown as "[image]"). transcript.jq says
# which rows are the user's words, and which kind each is: "turn", "mid-turn" or "command". A
# transcript can hold a row twice, with one time and one text, and such a row is printed once; the
# same words said at another time are another message, and are printed again.
# With SINCE, a UTC time to the minute or second (2026-10-27T06:13Z), only messages at or after it
# are printed. With SINCE "last-review", they are printed from the time on the last line of this
# session's previous review ("Record reviewed at <time>"), or all of them when there was none.
# The transcript is named by its path, or by `--session ID`: then it is the copy of that session's
# transcript written to last. A session whose folder was renamed has several copies under one id,
# and only the newest holds what was said since.
set -euo pipefail
export LC_ALL=C   # times are compared as text, byte by byte
scripts=$(cd "$(dirname "$0")" && pwd)
usage='usage: user-messages.sh TRANSCRIPT.jsonl|--session ID [SINCE|last-review]'
if [ "${1:-}" = --session ]; then
  id=${2:?$usage}
  transcript=$(ls -t "${CLAUDE_CONFIG_DIR:-$HOME/.claude}"/projects/*/"$id".jsonl 2>/dev/null | head -1) || true   # with no copy ls fails, and the next line says so
  [ -n "$transcript" ] || { echo "user-messages.sh: no transcript for session $id" >&2; exit 2; }
  shift 2
else
  transcript=${1:?$usage}
  shift
fi
since=${1:-}
utc_time='^[0-9]{4}-(0[1-9]|1[0-2])-(0[1-9]|[12][0-9]|3[01])T([01][0-9]|2[0-3]):[0-5][0-9](:[0-5][0-9](\.[0-9]+)?)?Z$'
if [ -n "$since" ] && [ "$since" != last-review ] && ! [[ $since =~ $utc_time ]]; then
  echo "user-messages.sh: SINCE must be a UTC time such as 2026-10-27T06:13Z, not '$since'" >&2
  exit 2
fi

# One pass answers both questions, when the last review was and what the user said: a transcript is
# too long to be read twice. The session's reviews go out as rows of their own among the messages,
# and awk holds the messages back until it has seen the last. What the user typed while a review ran
# stands before that review's row, and after the time on its last line. Times are compared without
# their Z, so that one to the minute stands before every time within that minute.
jq -R -r -L "$scripts" 'include "transcript";
  if could_be_persons or could_be_hand_over then row else empty end
  | select(.timestamp != null)
  | if .type == "assistant" then
      select(.isSidechain | not) | .message.content | text | reviewed_at | [., "review"]
    else [.timestamp] + persons_message end
  | @tsv' "$transcript" | awk -F'\t' -v since="$since" '
    function without_z(time) { sub(/Z$/, "", time); return time }
    BEGIN { from = since == "last-review" ? "" : without_z(since) }
    $2 == "review" { if (since == "last-review") from = without_z($1); next }
    !seen[$1 FS $3]++ { said[++rows] = $0; at[rows] = without_z($1) }
    END { for (row = 1; row <= rows; row++) if (at[row] >= from) print said[row] }'
