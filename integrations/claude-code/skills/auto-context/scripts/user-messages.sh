#!/usr/bin/env bash
# Prints the user's own messages from one Claude Code transcript, oldest first, as TSV rows:
# timestamp, kind, text (tabs and newlines escaped, images shown as "[image]"). kind is "turn"
# for an ordinary message, "mid-turn" for one typed while a turn was running, and "command" for
# a slash command typed with arguments. What Claude Code adds to a message (system reminders) is
# cut out of it, and messages from other sessions and subagents, task notifications, skill bodies
# and compaction summaries are left out: none of them are the user's words. Claude Code records
# each message's origin; for transcripts written before it did, the text tests below do that job
# alone. With SINCE, a UTC time to the minute or second (2026-10-27T06:13Z), only messages at or
# after it are printed. With SINCE "last-review", they are printed from the time on the last line
# of this session's previous review ("Record reviewed at <time>"), or all of them when there was
# none. A transcript can hold a row twice, with one time and one text, and such a row is printed
# once; the same words said at another time are another message, and are printed again.
# The transcript is named by its path, or by `--session ID`: then it is the copy of that session's
# transcript written to last. A session whose folder was renamed has several copies under one id,
# and only the newest holds what was said since.
set -euo pipefail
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

if [ "$since" = last-review ]; then
  # Only the assistant's own text counts, and there the line only where it is the last that is not
  # blank: a skill's body that gives it as an example is a user-role record, and the session can
  # quote it. Neither is a review that happened.
  since=$(jq -R -r 'fromjson? | select(.type == "assistant" and (.isSidechain | not))
    | .message.content[]? | select(.type == "text") | .text
    | capture("(^|\\n)Record reviewed at (?<t>[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}(:[0-9]{2})?Z)\\s*\\z").t' "$transcript" | tail -1)
fi

# Transcripts time each row to the millisecond; SINCE may stop at the minute.
epoch='def epoch: sub("\\.[0-9]+Z$"; "Z") | if test("T[0-9]{2}:[0-9]{2}Z$") then sub("Z$"; ":00Z") else . end | fromdateiso8601;'
from=0
if [ -n "$since" ]; then
  from=$(jq -n --arg t "$since" "$epoch"' $t | epoch' 2>/dev/null) || {
    echo "user-messages.sh: SINCE must be a UTC time such as 2026-10-27T06:13Z, not '$since'" >&2
    exit 2
  }
fi

# -R with fromjson? skips a half-written last line: the transcript may still be being written.
jq -R -r --argjson from "$from" "$epoch"'
  def human: (. // "human") == "human";
  # A message content as its text blocks, images as "[image]", with system reminders cut out.
  def blocks:
    (if type == "string" then [.]
     elif type == "array" then [.[] | if .type == "text" then .text elif .type == "image" then "[image]" else empty end]
     else [tostring] end)
    | map(gsub("(?s)<system-reminder>.*?</system-reminder>\\s*"; "")) | map(select(. != ""));
  # What the auto-context mod writes begins with its name. The mod had another name before,
  # auto-handoff, and transcripts keep what it wrote then: without that prefix here those rows
  # would be printed as the user said them.
  def machine_text:
    test("^<(local-command|command-|task-notification|system-reminder|agent-message|cross-session-message|side-sessions-event|ci-monitor-event)")
    or startswith("Base directory for this skill")
    or startswith("Another Claude session sent a message")
    or test("^(## Context Usage|\\[Request interrupted|auto-(context|handoff): )");
  # A row that names its origin is told by that alone: what the user typed is theirs, however it begins.
  def own_text($origin): map(select($origin != null or (machine_text | not))) | join("\n");
  fromjson?
  | select(.timestamp != null and ($from == 0 or (.timestamp | try epoch catch 0) >= $from))
  | if .type == "attachment" and .attachment.type == "queued_command" then
      select((.attachment.origin.kind | human) and (.attachment.commandMode // "prompt") == "prompt")
      | .attachment.origin.kind as $origin
      | (.attachment.prompt | blocks | own_text($origin)) as $t
      | select($t != "")
      | [.timestamp, "mid-turn", $t]
    elif .type == "user" and (.isSidechain | not) and (.isCompactSummary | not) and (.isMeta | not)
         and (.origin.kind | human) then
      .origin.kind as $origin
      | (.message.content | blocks) as $blocks
      | ($blocks | map(select(test("^<command-(name|message)>"))) | first) as $command
      | if $command != null then
          ($command | capture("<command-name>(?<n>[^<]*)</command-name>").n) as $n
          | (($command | capture("<command-args>(?<a>[\\s\\S]*?)</command-args>").a) // "") as $a
          | select($a != "")
          | [.timestamp, "command", "\($n) \($a)"]
        else
          ($blocks | own_text($origin)) as $t
          | select($t != "")
          | [.timestamp, "turn", $t]
        end
    else empty end
  | @tsv' "$transcript" | awk -F'\t' '!seen[$1 FS $3]++'
