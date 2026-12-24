import type { EngineInterface, SessionCompactInput, SessionCompactResult } from 'claude-code'

import type { AutoContextState } from '../../../types'
import { isLeftToThePerson, keepingReview } from '../review/starter'
import { changeStored, moveTo, stored, waitingForGrowth, watchingAfterDrop, watchingFrom } from '../state'
import type { Phase } from '../state'
import { notice, RESET_DROPPED, RESET_NOTE, SUMMARY_SHAPE, summaryInstructions, thousands } from '../words'
import { keptFromHandOver } from './kept'
import { compactionBegan, dropNewStart, startAfter, startIsOwed, startIsToCome } from './new-start'
import type { NewStart } from './new-start'

/** Compactions that left the context as large as before, before the mod gives up on this reset. */
const COMPACTION_ATTEMPTS = 2

/** A reset as its /compact is queued: whether a review came before it, and which attempt this is. */
type Reset = Pick<Phase<'compacting'>, 'reviewed' | 'attempt'>

/** A /compact of the mod's that has yet to settle: the reset it is to make, the start that comes after it, and the context's size as it was called for. */
type QueuedCompaction = { reset: Reset; start: NewStart; tokens: number }

/**
 * The /compact this mod has queued and that has yet to settle. One waits at a time: the turn a
 * queued notification starts can end before that /compact runs, and its end must not queue a second
 * one. Where a reset was dropped and the next one is due before the dropped one's /compact has had
 * its turn, that /compact makes the next reset in its place. Held here and not in the session's
 * state, since a reload can drop the call that would clear it, and a mark left in the state would
 * stop every later attempt. A reload that loses it while the /compact is still to run costs a second
 * /compact, queued at the next turn's end if the context is still at the threshold then; of the two,
 * only one that the state still waits for compacts, moves the reset on and starts the session.
 */
let queued: QueuedCompaction | undefined

/**
 * The transcript row of the hand-over the compaction just answered kept, until the hooks that
 * follow that compaction have been told of it or another compaction starts. It is needed for the
 * moment between two hooks of one /compact, so it is held here and not in the session's state: a
 * reload that loses it costs the hand-over printed a second time, no more.
 */
let keptRow: string | undefined

/** Whether a /compact of the mod's is queued or runs, and what it came to is still to be settled. */
export function isCompactionQueued(): boolean {
  return queued !== undefined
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
 * runs, and a turn is still running when its `turn.complete` hooks fire). Where one of the mod's
 * still waits, queued for a reset that has been dropped since, it is left to make this one.
 */
export async function compactAfterThisHook($: EngineInterface, reset: Reset, tokens: number, threshold: number): Promise<void> {
  // The start is this reset's own, in place of any that an earlier one still owes.
  const called: QueuedCompaction = { reset, start: startAfter(reset.reviewed), tokens }
  await moveTo($, { phase: 'compacting', reviewed: reset.reviewed, attempt: reset.attempt })
  startIsToCome(called.start)
  if (queued !== undefined) {
    Object.assign(queued, called)
    return
  }
  queued = called
  $.clock.after(0, async () => {
    try {
      await runCompaction($, called, threshold)
    } finally {
      // Settled only once the state says what comes next, so a turn's end in between reads both.
      queued = undefined
    }
  })
}

/**
 * Runs a /compact of the mod's and settles the reset it was to make, which is read only once the
 * /compact has come back: another may have taken the place of the one it was queued for.
 *
 * The size a compaction left is absent until the next response: the reset is then measuring, and
 * the session is started, which the person's own /compact does not do, unless a prompt of the
 * person's has entered since the compaction began. A /compact that left the context as large as
 * before, or was refused, brings no start: the mod says so, with the outcome, and tries once more
 * at the next turn's end. After the last attempt it waits before acting again.
 *
 * What the /compact came to moves the reset on only while the state still waits for one. It no
 * longer does once a turn has been cut off or the person has run a review of their own meanwhile,
 * or another hand has settled the reset: the compaction itself is then left out where it is raised,
 * and nothing is stored, said or started here.
 */
async function runCompaction($: EngineInterface, compaction: QueuedCompaction, threshold: number): Promise<void> {
  let failed: { outcome: string; tokens: number }
  try {
    const { text } = await $.command.run({ command: 'compact', args: summaryInstructions(compaction.reset.reviewed) })
    const after = (await $.session.usage()).context.tokens
    if (after === undefined || after < threshold) {
      const { reset, start } = compaction
      if (await settleCompaction($, after === undefined ? { phase: 'measuring', reviewed: reset.reviewed, attempt: reset.attempt } : watchingFrom(threshold))) {
        startIsOwed(start)
      }
      return
    }
    failed = { outcome: `the context is still at ${thousands(after)} tokens${text ? ` (${text})` : ''}`, tokens: after }
  } catch (error) {
    failed = { outcome: String(error), tokens: compaction.tokens }
  }
  const { reset } = compaction
  if (await settleCompaction($, afterFailedCompaction(reset, failed.tokens, threshold))) {
    // No start follows either way, so the session stands idle, and nothing else says why.
    await notice(
      $,
      isLastAttempt(reset)
        ? givenUp(reset, failed.outcome)
        : `no reset came of this mod's /compact (${failed.outcome}), so the session is not started again. The /compact is tried once more at the end of the next turn, unless the context is below ${thousands(threshold)} tokens by then`,
    )
  }
}

/**
 * Moves the reset on from its /compact, and answers whether it did: when the state no longer waits
 * for a /compact, it is left alone. Decided on the state as it stands when the write lands: one
 * reset is moved on once, however many copies of its /compact a reload left behind. A review that
 * has been raised or runs by then goes on being whose it is.
 */
async function settleCompaction($: EngineInterface, next: AutoContextState): Promise<boolean> {
  let waited = false
  await changeStored($, held => {
    if (held?.phase !== 'compacting') {
      return held
    }
    waited = true
    return keepingReview(next, held)
  })
  return waited
}

/** Where a reset stands once its /compact has left the context as large as before: one more attempt to come, or after the last, the wait before the mod acts again. */
function afterFailedCompaction(reset: Reset, tokens: number, threshold: number): AutoContextState {
  return isLastAttempt(reset) ? waitingForGrowth(tokens, threshold) : { phase: 'compacting', reviewed: reset.reviewed, attempt: reset.attempt + 1 }
}

/**
 * Settles the reset that awaited the first size read after its compaction, and answers where the mod
 * then stands, for the caller to store. Below the threshold the reset is done. At the threshold
 * still, that compaction left the context as large as before: it is tried once more at the turn's
 * end, or after the last attempt given up on. That is said, since nothing else tells the person that
 * the context was left as large as before, and the start that the last attempt still owes is
 * dropped: it would say that the reset is done.
 *
 * A reset that was dropped before the size was known is tried no more. Where a review by hand
 * dropped it, that was said, and the context grows from here before the mod asks again. Where a turn
 * that was cut off did, it is said now, unless this turn's review leaves all to the person: then its
 * end drops the reset. A review that runs meanwhile goes on running.
 */
export async function settleByFirstSize($: EngineInterface, awaited: Phase<'measuring'>, size: number, threshold: number): Promise<AutoContextState> {
  if (size < threshold) {
    return keepingReview(watchingFrom(threshold), awaited)
  }
  if (awaited.dropped === 'byHand') {
    return keepingReview(waitingForGrowth(size, threshold), awaited)
  }
  if (isLastAttempt(awaited)) {
    dropNewStart()
    await notice($, givenUp(awaited, `the context is still at ${thousands(size)} tokens`))
  } else if (awaited.dropped === 'cutOff' && !isLeftToThePerson(awaited)) {
    return keepingReview(await dropCutOffReset($, size, threshold), awaited)
  }
  return keepingReview(afterFailedCompaction(awaited, size, threshold), awaited)
}

/**
 * Drops a reset that is still to be made because a turn was cut off, says so, and answers where the
 * mod then stands, for the caller to store. Its /compact may wait in the queue, and is then left out
 * when its turn comes, or be still to be tried again. The notice does not say that the person
 * stopped the turn: the engine names no cause, and input that arrives while a turn runs may end it
 * so too.
 */
export async function dropCutOffReset($: EngineInterface, tokens: number, threshold: number): Promise<AutoContextState> {
  await notice(
    $,
    "a turn was cut off before this mod's /compact had reset the session, so the reset is dropped. " +
      `The record review is asked for again at the end of the first turn after it that ends with an answer, unless the context is below ${thousands(threshold)} tokens by then`,
  )
  return watchingAfterDrop(tokens, threshold)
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
  if (isTheModsCompaction(compaction)) {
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

/**
 * Ends the mod's reset, wherever it stood, where another hand has compacted the main conversation:
 * the person's /compact or the engine's own compaction. The mod watches from the threshold again,
 * a /compact of its own that still waits is left out when its turn comes, and no new start comes:
 * what follows is not the mod's to begin. The mark of a review that runs meanwhile stays until its
 * turn ends. One that was left out changes nothing, and neither does one computed ahead of time,
 * which installs nothing.
 */
export async function conversationCompacted($: EngineInterface, compaction: SessionCompactInput, result: SessionCompactResult, threshold: number): Promise<void> {
  if (compaction.agentId !== undefined || compaction.trigger === 'precompute' || result.skip !== undefined || isTheModsCompaction(compaction)) {
    return
  }
  dropNewStart()
  await changeStored($, held => (held === null ? held : keepingReview(watchingFrom(threshold), held)))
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
  if (queued !== undefined && isTheModsCompaction(compaction)) {
    return summaryInstructions(queued.reset.reviewed)
  }
  const given = compaction.instructions
  return given?.includes(SUMMARY_SHAPE) ? given : [given, summaryInstructions(true)].filter(Boolean).join('\n\n')
}
