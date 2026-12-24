import type { EngineInterface, SessionCompactInput, SessionCompactResult } from 'claude-code'

import { keepingReview } from '../review/starter'
import { changeStored, stored, WATCHING } from '../state'
import { RESET_DROPPED, RESET_NOTE, SUMMARY_SHAPE, summaryInstructions } from '../words'
import { isQueuedResetReviewed } from './compaction'
import { keptFromHandOver } from './kept'
import { compactionBegan, dropNewStart } from './new-start'

/**
 * The transcript row of the hand-over the compaction just answered kept, until the hooks that
 * follow that compaction have been told of it or another compaction starts. It is needed for the
 * moment between two hooks of one /compact, so it is held here and not in the session's state: a
 * reload that loses it costs the hand-over printed a second time, no more.
 */
let keptRow: string | undefined

/** Answers the row the latest compaction kept its hand-over from, once: a later compaction's hooks are told nothing of it. */
export function takeKeptRow(): string | undefined {
  const kept = keptRow
  keptRow = undefined
  return kept
}

/**
 * Answers a compaction that needs no summarizer, whoever started it, or leaves it to one by
 * answering nothing. One that follows a hand-over written to be all the session knows is answered
 * here: a note, the hand-over and what was said after it stand in the conversation's place, each
 * message as the engine handed it in, so they stay the session's own, whole.
 */
export async function answerCompaction($: EngineInterface, compaction: SessionCompactInput): Promise<SessionCompactResult | undefined> {
  if (isTheModsCompaction(compaction)) {
    compactionBegan()
    // The /compact this mod queued is for a reset the state still waits for. It no longer does
    // once a turn has been cut off, the person has run a review of their own or another hand has
    // compacted since it was queued, and the command cannot be taken back out of the queue: the
    // conversation is left as it is here.
    if ((await stored($))?.phase !== 'compacting') {
      return { skip: RESET_DROPPED }
    }
  }
  const kept = compaction.agentId === undefined ? keptFromHandOver(compaction.messages) : undefined
  // A message's handle is the id of its transcript row. The engine's types call it an opaque
  // token: should it stop being the row's id, the script matches no row and prints the hand-over.
  keptRow = kept?.[0]?.handle
  return kept === undefined ? undefined : { messages: [{ role: 'user', text: RESET_NOTE, toolUses: [] }, ...kept] }
}

/**
 * Ends the mod's reset, wherever it stood, where another hand has compacted the main conversation:
 * the person's /compact or the engine's own compaction. The mod watches from the threshold again,
 * a /compact of its own that still waits is left out when its turn comes, and no new start comes:
 * what follows is not the mod's to begin. The mark of a review that runs meanwhile stays until its
 * turn ends. One that was left out changes nothing, and neither does one computed ahead of time,
 * which installs nothing.
 */
export async function conversationCompacted($: EngineInterface, compaction: SessionCompactInput, result: SessionCompactResult): Promise<void> {
  if (compaction.agentId !== undefined || compaction.trigger === 'precompute' || result.skip !== undefined || isTheModsCompaction(compaction)) {
    return
  }
  dropNewStart()
  await changeStored($, held => (held === null ? held : keepingReview(WATCHING, held)))
}

/** Whether a compaction is one that a /compact of this mod's raised: the main conversation's, started with the words the mod runs /compact with, which nobody types. */
function isTheModsCompaction({ agentId, instructions }: SessionCompactInput): boolean {
  return agentId === undefined && (instructions === summaryInstructions(true) || instructions === summaryInstructions(false))
}

/**
 * What a compaction tells its summarizer: the words it was started with, and after them what every
 * summary opens with, unless they say it already. The mod's own is told the words of the reset it
 * makes, which say whether a review came before it: it may have been queued for another.
 */
export function summarizerInstructions(compaction: SessionCompactInput): string {
  const reviewed = isTheModsCompaction(compaction) ? isQueuedResetReviewed() : undefined
  if (reviewed !== undefined) {
    return summaryInstructions(reviewed)
  }
  const given = compaction.instructions
  return given?.includes(SUMMARY_SHAPE) ? given : [given, summaryInstructions(true)].filter(Boolean).join('\n\n')
}
