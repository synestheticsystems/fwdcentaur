import type { SessionMessage } from 'claude-code'

import { carriesHandOver } from '../review/hand-over'
import { RESET_NOTE } from '../words'

/** The heading of the hand-over's working-knowledge item: a hand-over that has it was written to be all the session knows. */
const WORKING_KNOWLEDGE = /^[\s\d.#*]*Working knowledge/im

/**
 * How much of what was said after a hand-over its compaction keeps after it, in characters of
 * text, tool input and tool output. What lands there is the turn that input queued during the
 * review (a message typed meanwhile, a background task's notification, a subagent's report,
 * another session's message) starts before the compaction runs: one ordinary turn, sometimes two,
 * which came to 41,000 to 130,000 characters in the four longest seen. Past the bound the session
 * went on well after its hand-over, and keeping all of it would leave the context large: the
 * compaction goes to the summarizer, and the script that runs after it prints the hand-over after
 * the summary.
 */
const KEPT_AFTER_HAND_OVER = 160_000

/**
 * What a compaction keeps in the conversation's place, the hand-over first: the session's last
 * reviewed hand-over, when it has a working-knowledge section, and every message after it, while
 * those come to no more than the bound. One whose message also calls a tool is not kept, since the
 * call would be left without its result. Nor is one that an earlier reset kept, which stands behind
 * that reset's note: the session has gone on from it since, and a compaction that kept it again
 * would leave the conversation as it is.
 */
export function keptFromHandOver(messages: readonly SessionMessage[]): readonly SessionMessage[] | undefined {
  const at = messages.findLastIndex(carriesHandOver)
  const handOver = messages[at]
  if (handOver === undefined || handOver.toolUses.length > 0 || !WORKING_KNOWLEDGE.test(handOver.text)) {
    return undefined
  }
  if (messages[at - 1]?.text.includes(RESET_NOTE)) {
    return undefined
  }
  const after = messages.slice(at + 1)
  return after.reduce((sum, message) => sum + size(message), 0) <= KEPT_AFTER_HAND_OVER ? [handOver, ...after] : undefined
}

/** A message's length in characters: its text, the input of each tool it calls, and the text of each tool result it carries. */
function size(message: SessionMessage): number {
  const inputs = message.toolUses.reduce((sum, use) => sum + JSON.stringify(use.input).length, 0)
  const results = (message.toolResults ?? []).reduce((sum, result) => sum + result.text.length, 0)
  return message.text.length + inputs + results
}
