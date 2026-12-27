# How the scripts beside this file read a Claude Code transcript: one JSON object a line, its rows in
# the order they were written. A long session's transcript runs to hundreds of megabytes, nearly all
# of it tool calls and their results, and parsing a line costs many times what looking through it
# does. So a script looks at the line first, by one of the `could_be_` tests, and parses only a line
# that passes. A test can let through a line that the parsed row then turns out not to be, and never
# the other way round: a quote inside a message's text stands escaped in the line, so a name between
# plain quotes is a key or a value of the row's own.

# A row that holds a tool's result holds nothing else, so none of those, the longest of all, is parsed.
def could_be_persons: (contains("\"user\"") and (contains("\"tool_result\"") | not)) or contains("\"queued_command\"");
def could_be_hand_over: contains("Record reviewed at ") and contains("\"assistant\"");
def could_be_boundary: contains("\"compact_boundary\"");

# The row a line holds. The last line can be half written, since the transcript may still be being
# written: it is a row that says nothing.
def row: fromjson? // {};

def text: if type == "string" then . else [.[]? | select(.type == "text") | .text] | join("\n") end;

# The time on the last line of a hand-over from a record review, and nothing for any other text. The
# line must be the last that is not blank: one quoted in a sentence, or shown in an example, makes no
# hand-over. The auto-context mod reads it by the same rule (hooks/auto-context/review/hand-over.ts),
# and hand-over.cases.ts beside that file holds both to it. The blanks are written out, since \s is not
# the same set in the two languages.
def reviewed_at: capture("(^|\\n)Record reviewed at (?<time>[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}(:[0-9]{2})?Z)[ \\t\\r\\n]*\\z").time;

# What a row holds in the person's own words, as [kind, text], and nothing where it holds none. kind
# is "turn" for an ordinary message, "mid-turn" for one typed while a turn was running, and "command"
# for a slash command typed with arguments. Images are shown as "[image]", and what Claude Code adds
# to a message (system reminders) is cut out of it. Messages from other sessions and subagents, task
# notifications, skill bodies and compaction summaries are not the person's words. Claude Code
# records each message's origin; for a row that names none, as in transcripts written before it did,
# the tests on how a text begins do that job alone.
def persons_message:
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
  def own_text($origin): map(select($origin != null or (machine_text | not))) | join("\n") | select(. != "");
  if .type == "attachment" and .attachment.type == "queued_command" then
    select((.attachment.origin.kind | human) and (.attachment.commandMode // "prompt") == "prompt")
    | .attachment.origin.kind as $origin
    | .attachment.prompt | blocks | own_text($origin) | ["mid-turn", .]
  elif .type == "user" and (.isSidechain | not) and (.isCompactSummary | not) and (.isMeta | not)
       and (.origin.kind | human) then
    .origin.kind as $origin
    | (.message.content | blocks) as $blocks
    | ($blocks | map(select(test("^<command-(name|message)>"))) | first) as $command
    | if $command != null then
        ($command | capture("<command-name>(?<n>[^<]*)</command-name>").n) as $n
        | (($command | capture("<command-args>(?<a>[\\s\\S]*?)</command-args>").a) // "") as $a
        | select($a != "")
        | ["command", "\($n) \($a)"]
      else
        $blocks | own_text($origin) | ["turn", .]
      end
  else empty end;
