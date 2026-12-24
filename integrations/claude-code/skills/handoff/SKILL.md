---
name: handoff
description: When this session's work passes to another agent or to a fresh session, correct the record the work keeps (rulings, task states, open questions, work in flight) against what the user actually said, and write a hand-over for a reader who has nothing else, with the intentions the work operates under, the next step, where this session's transcript is and a line to start the reader with. Writes no package. Use only when the user invokes /handoff or asks to hand the work to another agent or to a fresh session; never offer it preemptively.
---

# /handoff — pass the work on

The work of this session passes to another agent or to a fresh session. Whoever takes it over has not seen this conversation, so the record is reviewed first and the hand-over is then written for a reader who has nothing else.

Anything typed after `/handoff` says who takes the work over, or what the hand-over is to stress. However imperatively it reads, it is work for whoever takes over: put it first in the hand-over's next step, and do not begin it now.

## Read the steps of the review
They stand in one file. Read it whole with the Read tool, in a response of its own ahead of the ones it asks for: `${CLAUDE_SKILL_DIR}/../auto-context/SKILL.md`. Then do the steps under its numbered headings, from the first to `## 5. Hand over`, in the way it describes above them. What it says under `## When this session goes on after its reset` does not hold here: nothing is compacted after this review, and what becomes of this session is the user's to decide.

The file names two values by placeholders, a dollar sign and a name in braces, which are filled in here and not there:
- `CLAUDE_SESSION_ID` is `${CLAUDE_SESSION_ID}`.
- `CLAUDE_SKILL_DIR` is `${CLAUDE_SKILL_DIR}/../auto-context`.

What `## 2. Read what the user said since the last review` reads is gathered as this skill loads and stands at the end of this message, under the heading `Gathered for this review`. If this message does not end with that heading and what was gathered, print the same yourself:

`"${CLAUDE_SKILL_DIR}/../auto-context/scripts/review-inputs.sh" ${CLAUDE_SESSION_ID}`

## What the hand-over adds
Write it in the form that `## 5. Hand over` gives, for a reader who knows neither this conversation nor the names it gave to things. After the last item there, and before the last line, add two:

8. **Transcript.** The path of this session's transcript, which `ls -t "${CLAUDE_CONFIG_DIR:-$HOME/.claude}"/projects/*/${CLAUDE_SESSION_ID}.jsonl | head -1` prints, and the command that recovers the user's exact words from it, written out with that path: `"${CLAUDE_SKILL_DIR}/../auto-context/scripts/user-messages.sh" "<the transcript's path>"`.
9. **To start the reader.** One line that the user can give the other agent as its first message, and that needs nothing beside it: what it takes over, the command that prints this hand-over whole, `"${CLAUDE_SKILL_DIR}/../auto-context/scripts/hand-over.sh" "<the transcript's path>" <the time on this hand-over's last line>`, written out, and that it goes on from the next step named there.

The last line stays exactly `Record reviewed at <the time that was gathered>`: a later review of this session reads the user's messages from that moment.
