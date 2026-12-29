import type { EngineInterface, EventResult, SessionContextUsage, TurnCompleteReason } from 'claude-code'

import type { AutoContextState } from '../../types'
import { compactAfterThisHook, dropCutOffReset, isCompactionQueued, settleByFirstSize } from './reset/compaction'
import { dropNewStart, mainTurnEnded } from './reset/new-start'
import { handOverSince, isReviewedHandOver } from './review/hand-over'
import { askForReview } from './review/request'
import { forgetReview, isLeftToThePerson, keepingReview, reviewRuns, reviewStartedIn, withAgentsReview } from './review/starter'
import type { ToolCall } from './review/starter'
import { afterReviewCutOff, ASK_AGAIN_AFTER, changeStored, cutOffReviewAt, isSizeWatched, moveTo, nextAskAt, roomCountedFrom, standing, standsAs, stored, toldToEndAt, waitingForGrowth, WATCHING, watchingAt } from './state'
import type { Phase } from './state'
import { endedHere, endSoon, notice } from './words'

/**
 * How far past the size where it is told to end, or where a reset was dropped or a wait for growth
 * ended, a running turn may go before the mod ends it, in tokens: the room an agent told to end has
 * to reach a point where its work can be left. One step, a response and its tools' results, adds
 * 2,000 at the median, and 34,000 at most in all but one of a thousand (49,000 steps from
 * 2026-11-15 to 2026-12-16).
 */
const ENDED_AFTER = 50_000

/** Reviews that ended without a hand-over before the mod compacts without one, rather than leave the session standing or let it reach its window. */
const REVIEWS_BEFORE_COMPACTING_ANYWAY = 2

/** What the hooks beneath the mod answered to a batch of tool calls, and what the mod makes of it. */
type BatchResult = EventResult<'classic.PostToolBatch'>

/** A turn of the main conversation as it ended. */
type EndedTurn = { readonly answer: string; readonly reason: TurnCompleteReason }

/**
 * Answers a batch of the main loop's tool calls, once its results are in. A review that the agent
 * started in it is recorded, and the size read here settles a reset that awaited one, or ends a wait.
 * Where neither moves the state, the size is watched. One turn can run for hours, far past the size
 * where the reset is due, to where the review no longer fits in the window. So a running turn that
 * passes that size is told, once, to bring its work to a point where it can be left and end; one that
 * runs on is ended.
 */
export async function batchCompleted($: EngineInterface, calls: readonly ToolCall[], result: BatchResult, threshold: number): Promise<BatchResult> {
  const { context } = await $.session.usage()
  const current = standing(await stored($))
  const settled = await settledBySize($, current, context.tokens, threshold)
  const started = await reviewStartedIn($, calls)
  if (withAgentsReview(settled, started) !== current) {
    // The agent has started a review, or the size has settled a reset or ended a wait: where the
    // mod stands has moved, and no such batch is one to tell a turn to end at, or to end it at.
    // The person can raise a review of their own meanwhile, whose mark then stands.
    await changeStored($, held => {
      const now = standing(held)
      return withAgentsReview(standsAs(current, now) ? keepingReview(settled, now) : now, started)
    })
    return result
  }
  // The size is never watched under a running review.
  const tokens = context.tokens ?? 0
  if (!isSizeWatched(current) || reviewRuns(current) || context.window <= threshold || tokens < toldToEndAt(current, threshold)) {
    return result
  }
  const endedAt = roomCountedFrom(current, threshold) + ENDED_AFTER
  if (tokens >= endedAt) {
    return { ...result, preventContinuation: true, stopReason: endedHere(tokens) }
  }
  if (current.told) {
    return result
  }
  let told = false
  await changeStored($, held => {
    const now = standing(held)
    told = standsAs(current, now) && !reviewRuns(now)
    return told ? { ...now, told: true } : held
  })
  return told ? { ...result, additionalContext: [...(result.additionalContext ?? []), endSoon(tokens, endedAt)] } : result
}

/** Where the mod stands once a size has been read, or the same state where that decides nothing: the first one after a compaction settles the reset that awaited it, one below the size that the mod waits for growth from ends that wait, and one below the size of a review's cut-off takes its place. */
async function settledBySize($: EngineInterface, current: AutoContextState, size: number | undefined, threshold: number): Promise<AutoContextState> {
  if (size === undefined) {
    return current
  }
  if (current.phase === 'measuring') {
    return settleByFirstSize($, current, size, threshold)
  }
  if (current.phase === 'reviewing') {
    return cutOffReviewAt(current, size)
  }
  return current.phase === 'watching' ? watchingAt(current, size, threshold) : current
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
  const before = standing(await stored($))
  const size = context.tokens
  const current = await settledBySize($, before, size, threshold)
  const cutOff = turn.reason === 'aborted'

  if (isLeftToThePerson(current)) {
    await leaveToThePerson($, current, size)
  } else if (cutOff && current.phase === 'measuring') {
    // No response has given the size a compaction left, so what the reset came to is not known
    // here: the first size read decides, and tries no further /compact.
    await moveTo($, { phase: 'measuring', reviewed: current.reviewed, attempt: current.attempt, dropped: current.dropped ?? 'cutOff' })
  } else if (cutOff && current.phase === 'compacting') {
    await moveTo($, await dropCutOffReset($, size, threshold))
  } else if (cutOff && (current.phase === 'reviewing' || (current.phase === 'watching' && current.review !== undefined && current.told))) {
    const next = afterReviewCutOff(current, isReviewedHandOver(turn.answer), size, threshold)
    // The person can raise a review of their own between the read above and this write.
    await changeStored($, held => (held?.review === 'raised' ? { ...next, review: held.review } : next))
  } else if (current.phase === 'measuring') {
    if (current.review !== undefined) {
      await forgetReview($)
    }
  } else if (current.phase === 'compacting') {
    await turnEndedCompacting($, current, size, threshold)
  } else if (current.phase === 'reviewing') {
    await turnEndedReviewing($, current, current !== before, turn, size, threshold)
  } else if (cutOff && current.review !== undefined) {
    // The turn was cut off in a review that the agent ran and nobody had told it was due: its
    // hand-over is left alone, and the context grows before the mod asks for a review.
    await moveTo($, waitingForGrowth(size))
  } else {
    await turnEndedWatching($, current, current !== before, turn, context, threshold)
  }
}

/**
 * A turn's end after which all is the person's: they ran a review in it or raised one, or passed the
 * work on, whoever ran the handoff, and whether the turn was cut off or not. The mod's own reset is
 * dropped, which it says once, and no start is brought that an earlier reset still owes. The turn's
 * last answer decides nothing: a hand-over that the turn wrote before it went on with other input
 * is not seen here. A review that was raised and has not begun by the turn's end is still to come
 * behind this turn, or never loaded: neither way is a review of the mod's own due on top of it.
 */
async function leaveToThePerson($: EngineInterface, current: AutoContextState, size: number | undefined): Promise<void> {
  dropNewStart()
  const isMeasuring = current.phase === 'measuring'
  if (current.phase !== 'watching' && !(isMeasuring && current.dropped === 'byHand')) {
    await notice(
      $,
      current.review === 'agent-handoff'
        ? 'the session ran the handoff skill to pass its work on, so the reset this mod had under way is dropped: whether to compact is left to you'
        : 'a record review was run by hand, so the reset this mod had under way is dropped: whether to compact is left to whoever ran it',
    )
  }
  // With no size read since a compaction, the wait for growth is counted from the first one that is.
  await moveTo($, isMeasuring ? { phase: 'measuring', reviewed: current.reviewed, attempt: current.attempt, dropped: 'byHand' } : waitingForGrowth(size))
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
    await moveTo($, WATCHING)
  } else {
    await compactAfterThisHook($, { reviewed: pending.reviewed, attempt: pending.attempt }, size, threshold)
  }
}

/**
 * A turn's end while the mod waits for the review it asked for. A hand-over written since then is
 * followed by the reset, whether the mod's review wrote it or the agent did of its own accord.
 * With none, the mod's review has failed if it ran in this turn, and so has one that never began
 * once the context has grown: it is asked for once more, and after the last time the reset runs
 * without one. Any other turn ran ahead of the review, which is still to come while a request for it
 * stands: with none, no command would bring it, and it is asked for again as after a cut-off. Below the threshold
 * another hand has made the reset, and nothing is run or started: the mod watches again.
 *
 * After a turn that was cut off, the one that ends here may have gone on with the review and written
 * the hand-over. The first that ends with an answer and without one is followed by the review again,
 * with no wait for growth, in which a session past its threshold would stand still. That is no further
 * attempt, since a review that was cut off has not failed: however many are, the reset does not run
 * without a hand-over for it. Where the review was the agent's own, the one that follows is the first
 * the mod asks for, and its request says nothing of a review before it that could be looked through.
 * `unstored` says that the size read at this very turn's end has moved where the mod stands.
 */
async function turnEndedReviewing(
  $: EngineInterface,
  asked: Phase<'reviewing'>,
  unstored: boolean,
  turn: EndedTurn,
  size: number | undefined,
  threshold: number,
): Promise<void> {
  if (size !== undefined && size < threshold) {
    await moveTo($, WATCHING)
    return
  }
  // With no size to read, the last that is known is that of the cut-off, or the one the review was asked for at.
  const tokens = size ?? asked.cutOffAt ?? asked.askedAt
  const { told, review, reviewAfter, handedOver, ...lasting } = asked
  const written = isReviewedHandOver(turn.answer) ? 'found' : await handOverSince($, asked.askedAfter)
  // What the session holds decides. A hand-over seen at the cut-off speaks only where that cannot be
  // read, and is forgotten where it was read and holds none.
  const search = handedOver && written !== 'none' ? 'found' : written
  if (search === 'found') {
    await compactAfterThisHook($, { reviewed: true, attempt: 1 }, tokens, threshold)
  } else if (review !== 'mod' && (asked.cutOffAt !== undefined || asked.request === undefined)) {
    if (turn.reason === 'answer') {
      const isFirst = asked.attempt === 0
      await askForReview($, tokens, threshold, isFirst ? 1 : asked.attempt, isFirst && search === 'none' ? undefined : search)
    } else if (unstored || told || review !== undefined || handedOver) {
      await moveTo($, lasting)
    }
  } else if (review === 'mod' || tokens >= asked.askedAt + ASK_AGAIN_AFTER) {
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
  } else if (review !== undefined) {
    await forgetReview($)
  }
}

/**
 * A turn's end while the mod watches the context, the person's own review and a turn cut off in
 * a review of the agent's having been dealt with before. A hand-over is followed by the reset only
 * when the turn was told to end and the session's own agent is known to have started the review
 * that wrote it. Any other is left alone as one the person asked for: the mod lets the context
 * grow before it asks. The agent's review can have written its hand-over before the turn went on
 * with other input, so it is looked for from the review's start on. With no hand-over, the review is
 * asked for once the context has reached the size it is due at. `unstored` says that the size read at
 * this very turn's end has moved where the mod stands: that is stored here too, where nothing else is.
 */
async function turnEndedWatching(
  $: EngineInterface,
  watching: Phase<'watching'>,
  unstored: boolean,
  turn: EndedTurn,
  context: SessionContextUsage,
  threshold: number,
): Promise<void> {
  const size = context.tokens
  const { told, review, reviewAfter, ...lasting } = watching
  const search = isReviewedHandOver(turn.answer) ? 'found' : review === 'agent' ? await handOverSince($, reviewAfter) : 'none'
  if (search === 'found') {
    if (review === 'agent' && told) {
      await compactAfterThisHook($, { reviewed: true, attempt: 1 }, size, threshold)
    } else {
      await moveTo($, waitingForGrowth(size))
    }
    return
  }
  if (turn.reason === 'answer' && context.window > threshold && size !== undefined && size >= nextAskAt(lasting, threshold)) {
    // Where the agent's own review could not be looked through, the request says so.
    await askForReview($, size, threshold, 1, search === 'none' ? undefined : search)
  } else if (unstored || told || review !== undefined) {
    await moveTo($, lasting)
  }
}
