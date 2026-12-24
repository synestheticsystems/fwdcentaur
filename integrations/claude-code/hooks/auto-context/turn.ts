import type { EngineInterface, EventResult, SessionContextUsage, TurnCompleteReason } from 'claude-code'

import type { AutoContextState } from '../../types'
import { afterFailedCompaction, compactAfterThisHook, isCompactionQueued, sayIfGivenUp } from './reset/compaction'
import { dropNewStart, mainTurnEnded } from './reset/new-start'
import { handOverSince, isReviewedHandOver } from './review/hand-over'
import { askForReview } from './review/request'
import { forgetReview, isLeftToThePerson, keepingReview, reviewRuns, withAgentsReview } from './review/starter'
import type { ToolCall } from './review/starter'
import { ASK_AGAIN_AFTER, changeStored, moveTo, standing, stored, waitingForGrowth, watchingAfterDrop, watchingFrom } from './state'
import type { Phase } from './state'
import { endedHere, endSoon, notice, thousands } from './words'

/**
 * How far past the size where a review is due, or where a reset was dropped, a running turn may go
 * before the mod ends it, in tokens: the room an agent told to end has to reach a point where its
 * work can be left. One step, a response and its tools' results, adds 2,000 at the median, and
 * 34,000 at most in all but one of a thousand (49,000 steps from 2026-11-15 to 2026-12-16).
 */
const ENDED_AFTER = 50_000

/** Reviews that ended without a hand-over before the mod compacts without one, rather than leave the session standing or let it reach its window. */
const REVIEWS_BEFORE_COMPACTING_ANYWAY = 2

/** What the hooks beneath the mod answered to a batch of tool calls, and what the mod makes of it. */
type BatchResult = EventResult<'classic.PostToolBatch'>

/** A turn of the main conversation as it ended. */
type EndedTurn = { readonly answer: string; readonly reason: TurnCompleteReason }

/**
 * Looks at the context's size once a batch of the main loop's tool calls is in. One turn can run
 * for hours, far past the size where the reset is due, to where the review no longer fits in the
 * window. So a running turn that passes that size is told, once, to bring its work to a point where
 * it can be left and end; one that runs on is ended.
 */
export async function sizeControlled($: EngineInterface, calls: readonly ToolCall[], result: BatchResult, threshold: number): Promise<BatchResult> {
  const { context } = await $.session.usage()
  const current = standing(await stored($), threshold)
  const moved = afterBatch(current, calls, context.tokens, threshold)
  if (moved !== current) {
    // The agent has started a review, or the size a compaction left has been read: where the
    // mod stands has moved, and no such batch is one to tell a turn to end at, or to end it at.
    if (current.phase === 'measuring' && context.tokens !== undefined) {
      await sayIfGivenUp($, current, context.tokens, threshold)
    }
    await changeStored($, held => afterBatch(standing(held, threshold), calls, context.tokens, threshold))
    return result
  }
  // The size is watched for a review still to be asked for, and never under a running one.
  const tokens = context.tokens ?? 0
  if (current.phase !== 'watching' || reviewRuns(current) || context.window <= threshold || tokens < current.nextAskAt) {
    return result
  }
  const endedAt = (current.roomFrom ?? current.nextAskAt) + ENDED_AFTER
  if (tokens >= endedAt) {
    return { ...result, preventContinuation: true, stopReason: endedHere(tokens) }
  }
  if (current.told) {
    return result
  }
  await moveTo($, { ...current, told: true })
  return { ...result, additionalContext: [...(result.additionalContext ?? []), endSoon(tokens, endedAt)] }
}

/**
 * Where the mod stands once a batch of the main loop's tool calls is in: with the review the
 * agent started in it, and with what the first size read after a compaction says of the reset.
 * The same state when the batch changes neither.
 */
function afterBatch(current: AutoContextState, calls: readonly ToolCall[], size: number | undefined, threshold: number): AutoContextState {
  const marked = withAgentsReview(current, calls)
  return marked.phase === 'measuring' && size !== undefined ? measured(marked, size, threshold) : marked
}

/**
 * What the first size read after a compaction makes of the reset that awaited it. Below the
 * threshold the reset is done. At the threshold still, that compaction left the context as large
 * as before: it is tried once more at the turn's end, or after the last attempt given up on. A
 * review that runs meanwhile goes on running.
 */
function measured(awaited: Phase<'measuring'>, tokens: number, threshold: number): AutoContextState {
  const stillLarge = awaited.stopped ? waitingForGrowth(tokens, threshold) : afterFailedCompaction(awaited, tokens, threshold)
  const reset = tokens < threshold ? watchingFrom(threshold) : stillLarge
  return keepingReview(reset, awaited)
}

/**
 * Decides what a completed turn of the main conversation leads to. Only then does the session stand
 * idle, whether or not it could be decided: a new start sent in while it was still open could meet
 * the review or the /compact that the turn's end queues.
 */
export async function mainTurnCompleted($: EngineInterface, turn: EndedTurn, threshold: number): Promise<void> {
  try {
    await decideWhatFollows($, turn, threshold)
  } finally {
    mainTurnEnded(turn.reason)
  }
}

/**
 * What the end of a turn of the main conversation leads to: a review, a compaction, or nothing.
 * The review that ran in the turn is over with it, and the telling to end was that turn's: the
 * state this leaves holds neither. Each way through stores the state once at most.
 */
async function decideWhatFollows($: EngineInterface, turn: EndedTurn, threshold: number): Promise<void> {
  const { context } = await $.session.usage()
  const before = standing(await stored($), threshold)
  let current = before
  if (before.phase === 'measuring' && context.tokens !== undefined) {
    await sayIfGivenUp($, before, context.tokens, threshold)
    current = measured(before, context.tokens, threshold)
  }
  const tokens = context.tokens ?? 0
  const cutOff = turn.reason === 'aborted'
  const compactionWaits = current.phase === 'compacting' && isCompactionQueued()
  if (isLeftToThePerson(current)) {
    // Nor is a start brought that an earlier reset still owes.
    dropNewStart()
  }

  if (current.phase === 'measuring') {
    // No response has given the size a compaction left, so what the reset came to is not decided
    // here. A Stop of the person's is kept for when it is: no further /compact follows it.
    if (cutOff && !current.stopped) {
      await moveTo($, { phase: 'measuring', reviewed: current.reviewed, attempt: current.attempt, stopped: true })
    } else if (current.review !== undefined) {
      await forgetReview($)
    }
  } else if (cutOff && !compactionWaits && (current.phase !== 'watching' || current.review !== undefined)) {
    // The turn was cut off with a review running or asked for, or with a second /compact still to
    // be queued: none of it is run now, and the context grows before the mod asks again.
    await moveTo($, waitingForGrowth(tokens, threshold))
  } else if (isLeftToThePerson(current)) {
    // A review the person ran leaves the compaction to them, and so does a handoff, whoever ran it,
    // whatever its turn's last answer is: a hand-over that the turn wrote before it went on with
    // other input is not seen here. One that was raised and has not begun by the turn's end is
    // still to come behind this turn, or never loaded: neither way is a review of the mod's own due
    // on top of it.
    if (current.phase !== 'watching') {
      await notice(
        $,
        current.review === 'handoff'
          ? 'the session ran the handoff skill to pass its work on, so the reset this mod had under way is dropped: whether to compact is left to you'
          : 'a record review was run by hand, so the reset this mod had under way is dropped: whether to compact is left to whoever ran it',
      )
    }
    await moveTo($, waitingForGrowth(tokens, threshold))
  } else if (cutOff && compactionWaits) {
    // The reset is dropped, and its /compact is left out when its turn comes. The notice does not
    // say that the person stopped the turn: the engine names no cause, and input that arrives while
    // a turn runs may end it so too.
    await moveTo($, watchingAfterDrop(tokens, threshold))
    await notice(
      $,
      "the turn was cut off while this mod's /compact waited to run, so the reset is dropped. " +
        `The record review is asked for again at the end of the next turn that ends with an answer, unless the context is below ${thousands(threshold)} tokens by then`,
    )
  } else if (current.phase === 'compacting') {
    await turnEndedCompacting($, current, context.tokens, threshold)
  } else if (current.phase === 'reviewing') {
    await turnEndedReviewing($, current, turn.answer, context.tokens, threshold)
  } else {
    await turnEndedWatching($, current, current !== before, turn, context, threshold)
  }
}

/**
 * A turn's end with a reset's /compact pending. While one is queued, this turn ran ahead of it,
 * and it is still to come. With none, the last one left the context as it was, or was lost with a
 * reload: it is run now while the context is still at the threshold. Below it another hand has
 * made the reset, the person's own /compact or the one that was lost, and nothing is run or
 * started. With no size to read nothing is known, and the reset waits.
 */
async function turnEndedCompacting($: EngineInterface, pending: Phase<'compacting'>, size: number | undefined, threshold: number): Promise<void> {
  if (isCompactionQueued() || size === undefined) {
    if (pending.review !== undefined) {
      await forgetReview($)
    }
  } else if (size < threshold) {
    await moveTo($, watchingFrom(threshold))
  } else {
    await compactAfterThisHook($, { reviewed: pending.reviewed, attempt: pending.attempt }, size, threshold)
  }
}

/**
 * A turn's end while the mod waits for the review it asked for. A hand-over written since then is
 * followed by the reset, whether the mod's review wrote it or the agent did of its own accord.
 * With none, the mod's review has failed if it ran in this turn, and so has one that never began
 * once the context has grown: it is asked for once more, and after the last time the reset runs
 * without one. Any other turn ran ahead of the review, which is still to come. Below the threshold
 * another hand has made the reset, and nothing is run or started: the mod watches again.
 */
async function turnEndedReviewing($: EngineInterface, asked: Phase<'reviewing'>, answer: string, size: number | undefined, threshold: number): Promise<void> {
  if (size !== undefined && size < threshold) {
    await moveTo($, watchingFrom(threshold))
    return
  }
  // No size is known where no response has come since a compaction or a /clear.
  const tokens = size ?? 0
  const search = isReviewedHandOver(answer) ? 'found' : await handOverSince($, asked.askedAfter)
  if (search === 'found') {
    await compactAfterThisHook($, { reviewed: true, attempt: 1 }, tokens, threshold)
  } else if (asked.review === 'mod' || tokens >= asked.askedAt + ASK_AGAIN_AFTER) {
    if (asked.attempt < REVIEWS_BEFORE_COMPACTING_ANYWAY) {
      await askForReview($, tokens, threshold, asked.attempt + 1, search)
      return
    }
    await notice(
      $,
      search === 'none'
        ? `${asked.attempt} reviews ended without a hand-over; compacting without one`
        : `no hand-over was found after ${asked.attempt} reviews, and what the session wrote since the last was asked for could not be read (${search.unread}); compacting without one`,
    )
    await compactAfterThisHook($, { reviewed: false, attempt: 1 }, tokens, threshold)
  } else if (asked.review !== undefined) {
    await forgetReview($)
  }
}

/**
 * A turn's end while the mod watches the context, the person's own review and a turn cut off in
 * the middle of a review having been dealt with before. A hand-over is followed by the reset only
 * when the turn was told to end and the session's own agent is known to have started the review
 * that wrote it. Any other is left alone as one the person asked for: the mod lets the context
 * grow before it asks. With no hand-over, the review is asked for once the context has reached the
 * size it is due at. `unstored` says that the mod came to be watching at this very turn's end, by
 * the size it read: that is stored here too, where nothing else is.
 */
async function turnEndedWatching(
  $: EngineInterface,
  watching: Phase<'watching'>,
  unstored: boolean,
  turn: EndedTurn,
  context: SessionContextUsage,
  threshold: number,
): Promise<void> {
  const tokens = context.tokens ?? 0
  if (isReviewedHandOver(turn.answer)) {
    if (watching.review === 'agent' && watching.told) {
      await compactAfterThisHook($, { reviewed: true, attempt: 1 }, tokens, threshold)
    } else {
      await moveTo($, waitingForGrowth(tokens, threshold))
    }
    return
  }
  const { told, review, ...lasting } = watching
  // A compaction or /clear by hand shrinks the context; the threshold applies again from there.
  const next = tokens < threshold ? watchingFrom(threshold) : lasting
  if (turn.reason === 'answer' && context.window > threshold && tokens >= next.nextAskAt) {
    await askForReview($, tokens, threshold, 1)
  } else if (unstored || told || review !== undefined || next.nextAskAt !== lasting.nextAskAt || next.roomFrom !== lasting.roomFrom) {
    await moveTo($, next)
  }
}
