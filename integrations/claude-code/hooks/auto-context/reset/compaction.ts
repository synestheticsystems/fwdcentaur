import type { EngineInterface, SessionCompactInput, SessionCompactResult } from 'claude-code'

import type { AutoContextState } from '../../../types'
import { changeStored, moveTo, stored, waitingForGrowth, watchingFrom } from '../state'
import type { Phase } from '../state'
import { notice, RESET_DROPPED, RESET_NOTE, SUMMARY_SHAPE, summaryInstructions, thousands } from '../words'
import { keptFromHandOver } from './kept'
import { compactionBegan, startAfter, startIsOwed, startIsToCome } from './new-start'

/** Compactions that left the context as large as before, before the mod gives up on this reset. */
const COMPACTION_ATTEMPTS = 2

/** A reset as its /compact is queued: whether a review came before it, and which attempt this is. */
type Reset = Pick<Phase<'compacting'>, 'reviewed' | 'attempt'>

/**
 * Whether a /compact this mod queued has yet to settle: the turn a queued notification starts can
 * end before that /compact runs, and its end must not queue a second one; and a compaction raised
 * meanwhile with the mod's own words is known by it for the one the mod queued. Held here and not
 * in the session's state, since a reload can drop the call that would clear it, and a mark left in
 * the state would stop every later attempt. A reload that loses it while the /compact is still to
 * run costs a second /compact, queued at the next turn's end if the context is still at the
 * threshold then, and the first is no longer left out where a turn that was cut off or a review of
 * the person's own has dropped the reset; of the two, only one that the state still waits for moves
 * the reset on and starts the session. A turn cut off after such a reload drops the reset with no
 * notice, and the mod waits for the context to grow.
 */
let compactionQueued = false

/**
 * The transcript row of the hand-over the compaction just answered kept, until the hooks that
 * follow that compaction have been told of it or another compaction starts. It is needed for the
 * moment between two hooks of one /compact, so it is held here and not in the session's state: a
 * reload that loses it costs the hand-over printed a second time, no more.
 */
let keptRow: string | undefined

/** Whether a /compact of the mod's is queued or runs, and what it came to is still to be settled. */
export function isCompactionQueued(): boolean {
  return compactionQueued
}

/** Answers the row the latest compaction kept its hand-over from, once: a later compaction's hooks are told nothing of it. */
export function takeKeptRow(): string | undefined {
  const kept = keptRow
  keptRow = undefined
  return kept
}

/**
 * Stores that the reset is compacting and runs its /compact once this hook has returned, through
 * `$.command.run`, which waits for the session to go idle (`$.session.compact` rejects while a turn
 * runs, and a turn is still running when its `turn.complete` hooks fire).
 *
 * The size a compaction left is absent until the next response: the reset is then measuring, and
 * the session is started, which the person's own /compact does not do, unless a prompt of the
 * person's has entered since the compaction began. A /compact that left the context as large as
 * before, or was refused, is tried once more at the next turn's end; after the last attempt the mod
 * says so and waits before acting again.
 *
 * What the /compact came to moves the reset on only while the state still waits for this attempt.
 * It no longer does once a turn has been cut off or the person has run a review of their own
 * meanwhile, or another hand has settled the reset: the compaction itself is then left out where it
 * is raised, and nothing is stored, said or started here.
 */
export async function compactAfterThisHook($: EngineInterface, reset: Reset, tokens: number, threshold: number): Promise<void> {
  // The start is this reset's own, in place of any that an earlier one still owes.
  const toCome = startAfter(reset.reviewed)
  await moveTo($, { phase: 'compacting', reviewed: reset.reviewed, attempt: reset.attempt })
  compactionQueued = true
  startIsToCome(toCome)
  $.clock.after(0, async () => {
    try {
      let failed: { outcome: string; tokens: number }
      try {
        const { text } = await $.command.run({ command: 'compact', args: summaryInstructions(reset.reviewed) })
        const after = (await $.session.usage()).context.tokens
        if (after === undefined || after < threshold) {
          const settled = await settleCompaction($, reset, after === undefined ? { phase: 'measuring', reviewed: reset.reviewed, attempt: reset.attempt } : watchingFrom(threshold))
          if (settled) {
            startIsOwed(toCome)
          }
          return
        }
        failed = { outcome: `the context is still at ${thousands(after)} tokens${text ? ` (${text})` : ''}`, tokens: after }
      } catch (error) {
        failed = { outcome: String(error), tokens }
      }
      const settled = await settleCompaction($, reset, afterFailedCompaction(reset, failed.tokens, threshold))
      if (settled && isLastAttempt(reset)) {
        await notice($, givenUp(reset, failed.outcome))
      }
    } finally {
      // Settled only once the state says what comes next, so a turn's end in between reads both.
      compactionQueued = false
    }
  })
}

/**
 * Moves the reset on from the /compact that was queued for `reset`, and answers whether it did:
 * when the state no longer waits for that /compact, it is left alone. Decided on the state as it
 * stands when the write lands: one reset is moved on once, however many copies of its /compact a
 * reload left behind.
 */
async function settleCompaction($: EngineInterface, reset: Reset, next: AutoContextState): Promise<boolean> {
  let waited = false
  await changeStored($, held => {
    waited = held?.phase === 'compacting' && held.attempt === reset.attempt
    return waited ? next : held
  })
  return waited
}

/** Where a reset stands once its /compact has left the context as large as before: one more attempt to come, or after the last, the wait before the mod acts again. */
export function afterFailedCompaction(reset: Reset, tokens: number, threshold: number): AutoContextState {
  return isLastAttempt(reset) ? waitingForGrowth(tokens, threshold) : { phase: 'compacting', reviewed: reset.reviewed, attempt: reset.attempt + 1 }
}

/** Says so when the first size read after a compaction gives its reset up: nothing else tells the person that the context was left as large as before. */
export async function sayIfGivenUp($: EngineInterface, awaited: Phase<'measuring'>, tokens: number, threshold: number): Promise<void> {
  if (tokens >= threshold && isLastAttempt(awaited)) {
    await notice($, givenUp(awaited, `the context is still at ${thousands(tokens)} tokens`))
  }
}

/** Whether a reset has no /compact left to try once this one has left the context as large as before. */
function isLastAttempt(reset: Reset): boolean {
  return reset.attempt >= COMPACTION_ATTEMPTS
}

/** What the mod says of a reset it gives up. */
function givenUp(reset: Reset, outcome: string): string {
  return `/compact did not compact after ${reset.attempt} attempts: ${outcome}`
}

/**
 * Answers a compaction that needs no summarizer, whoever started it, or leaves it to one by
 * answering nothing. One that follows a hand-over written to be all the session knows is answered
 * here: a note, the hand-over and what was said after it stand in the conversation's place, each
 * message as the engine handed it in, so they stay the session's own, whole.
 */
export async function answerCompaction($: EngineInterface, compaction: SessionCompactInput): Promise<SessionCompactResult | undefined> {
  if (isQueuedCompaction(compaction)) {
    compactionBegan()
    // The /compact this mod queued is for a reset the state still waits for. It no longer does
    // once a turn has been cut off or the person has run a review of their own since it was queued,
    // and the command cannot be taken back out of the queue: the conversation is left as it is here.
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

/** Whether a compaction is the /compact this mod has queued: one is still to settle, and this is the main conversation's, started with the words the mod runs /compact with, which nobody types. */
function isQueuedCompaction({ agentId, instructions }: SessionCompactInput): boolean {
  return compactionQueued && agentId === undefined && (instructions === summaryInstructions(true) || instructions === summaryInstructions(false))
}

/** What a compaction tells its summarizer: the words it was started with, and after them what every summary opens with, unless they say it already. */
export function summarizerInstructions(given: string | undefined): string {
  return given?.includes(SUMMARY_SHAPE) ? given : [given, summaryInstructions(true)].filter(Boolean).join('\n\n')
}
