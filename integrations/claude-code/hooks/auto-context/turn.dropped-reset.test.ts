import { expect, test } from 'claude-code/testing'

import { compact, say } from './testing/conversation'
import { A_MOMENT, HAND_OVER, OPTIONS, session } from './testing/session'
import type { Engine } from './testing/session'
import { summaryInstructions } from './words'

/** What the mod says as a turn that is cut off drops the reset. */
const DROPPED =
  "auto-context: the turn was cut off while this mod's /compact waited to run, so the reset is dropped. " +
  'The record review is asked for again at the end of the next turn that ends with an answer, unless the context is below 500k tokens by then'

test("a turn cut off while the mod's /compact waits its turn leaves one notice that says the reset was dropped and when the review is asked for again", OPTIONS, async ($, on) => {
  const appended: string[] = []
  on('session.append', (_, e, next) => {
    appended.push(JSON.stringify(e))
    return next(e)
  })
  const { toasts, end, turnEnds, clock } = await session($, on, { tokens: 512_000, compactWaits: 1_000 })
  await end('ok')
  await turnEnds(HAND_OVER)
  const before = { toasts: toasts.length, appended: appended.length }
  await turnEnds('', 'aborted')
  await turnEnds('', 'aborted')
  await clock.advance(1_000 + 2 * A_MOMENT)
  expect(toasts.slice(before.toasts)).toEqual([expect.stringContaining(DROPPED)])
  expect(appended.slice(before.appended)).toEqual([expect.stringContaining(DROPPED)])
})

test("after such a drop the review is asked for at the next turn's end", OPTIONS, async ($, on) => {
  const { seen, end, turnEnds } = await session($, on, { tokens: 512_000, compactWaits: 1_000 })
  await end('ok')
  await turnEnds(HAND_OVER)
  await end('', 'aborted')
  expect(seen.reviews.length).toBe(1)
  await end('ok')
  expect(seen.reviews.length).toBe(2)
})

test('after such a drop a turn that fails brings no review, and the next one that ends with an answer does, though the context is smaller than at the drop', OPTIONS, async ($, on) => {
  const engine: Engine = { tokens: 540_000, compactWaits: 1_000 }
  const { seen, end, turnEnds } = await session($, on, engine)
  await end('ok')
  await turnEnds(HAND_OVER)
  await end('', 'aborted')
  engine.tokens = 520_000
  await end('', 'error')
  expect(seen.reviews.length).toBe(1)
  await end('ok')
  expect(seen.reviews.length).toBe(2)
})

test('a review asked for again before the dropped /compact has had its turn does not bring that /compact back: only its own hand-over is followed by a reset', OPTIONS, async ($, on) => {
  const { seen, end, turnEnds, clock } = await session($, on, { tokens: 512_000, compactWaits: 1_000 })
  await end('ok')
  await turnEnds(HAND_OVER)
  await turnEnds('', 'aborted')
  await turnEnds('ok')
  expect(seen.reviews.length).toBe(2)
  await clock.advance(1_000 + 2 * A_MOMENT)
  expect(seen).toEqual(expect.objectContaining({ compactions: [], prompts: [] }))
  await turnEnds(HAND_OVER)
  await clock.advance(1_000 + 2 * A_MOMENT)
  expect(seen.compactions.length).toBe(1)
  expect(seen.prompts.length).toBe(1)
})

test('where the agent, told to end after such a drop, runs the review itself before the dropped /compact has had its turn, that /compact makes the new reset: one compaction and one new start', OPTIONS, async ($, on) => {
  const { seen, end, turnStarts, turnEnds, batch, agentBeginsReview, clock } = await session($, on, { tokens: 512_000, compactWaits: 5_000 })
  await end('ok')
  await turnEnds(HAND_OVER)
  await turnEnds('', 'aborted')
  await turnStarts()
  expect((await batch(530_000)).additionalContext?.length).toBe(1)
  await agentBeginsReview(531_000)
  await turnEnds(HAND_OVER)
  await clock.advance(10_000 + 2 * A_MOMENT)
  expect(seen).toEqual({ reviews: [expect.any(String)], compactions: [expect.any(String)], prompts: [expect.any(String)] })
})

test('a /compact queued for a reset with no review that makes one with a review tells the summarizer the words of the reset it makes, and so does the new start', OPTIONS, async ($, on) => {
  const { seen, summarized, end, turnEnds, batch, beginReview, agentBeginsReview, clock } = await session($, on, { tokens: 512_000, compactWaits: 5_000 })
  await end('ok')
  await beginReview()
  await end('Where the work stands: fourteen of twenty.')
  await beginReview()
  await turnEnds('Still where it stood.')
  await turnEnds('', 'aborted')
  await batch(530_000)
  await agentBeginsReview(531_000)
  await turnEnds(HAND_OVER)
  await clock.advance(5_000 + 2 * A_MOMENT)
  expect(summarized).toEqual([summaryInstructions(true)])
  expect(seen.prompts.length).toBe(1)
  expect(seen.prompts[0]).not.toEqual(expect.stringContaining('without a record review'))
})

test('after a reload that lost the dropped /compact, that /compact is still left out when its turn comes', OPTIONS, async ($, on) => {
  const { summarized } = await session($, on, { tokens: 512_000, stored: { phase: 'watching', nextAskAt: 500_000, roomFrom: 512_000 } })
  await compact($, [say('user', 'earlier talk')], { instructions: summaryInstructions(true) })
  expect(summarized).toEqual([])
})

test('after a reset dropped far above the threshold, the next running turn is told to end at its first look, goes on just below the size of the drop plus 50,000, and is ended just at it', OPTIONS, async ($, on) => {
  const { end, turnEnds, batch } = await session($, on, { tokens: 700_000, compactWaits: 1_000 })
  await end('ok')
  await turnEnds(HAND_OVER)
  await end('', 'aborted')
  const told = await batch(701_000)
  expect(told.preventContinuation).toBeUndefined()
  expect(told.additionalContext).toEqual([expect.stringContaining('At 750k tokens the turn is ended where it stands.')])
  expect(await batch(749_999)).toEqual({})
  expect((await batch(750_000)).preventContinuation).toBe(true)
})

test('the room counted from the size of a dropped reset stands for the turn after one that was cut off too, and is gone once a turn has ended below the threshold', OPTIONS, async ($, on) => {
  const engine: Engine = { tokens: 700_000, compactWaits: 1_000 }
  const { end, turnEnds, batch } = await session($, on, engine)
  await end('ok')
  await turnEnds(HAND_OVER)
  await end('', 'aborted')
  await batch(701_000)
  await end('', 'aborted')
  const toldAgain = await batch(702_000)
  expect(toldAgain.preventContinuation).toBeUndefined()
  expect(toldAgain.additionalContext?.length).toBe(1)
  await end('', 'aborted')
  engine.tokens = 40_000
  await end('ok')
  expect(await batch(499_999)).toEqual({})
  expect((await batch(549_999)).additionalContext?.length).toBe(1)
  expect((await batch(550_000)).preventContinuation).toBe(true)
})

test('where the context had no size to read as its reset was dropped, a running turn has its room from the threshold', OPTIONS, async ($, on) => {
  const engine: Engine = { tokens: 512_000, compactWaits: 1_000 }
  const { end, turnEnds, batch } = await session($, on, engine)
  await end('ok')
  await turnEnds(HAND_OVER)
  engine.tokens = undefined
  await end('', 'aborted')
  expect((await batch(549_999)).additionalContext?.length).toBe(1)
  expect((await batch(550_000)).preventContinuation).toBe(true)
})

test('a review the person typed that is cut off ahead of the queued /compact, begun or still to begin, drops the reset with the notice of a review run by hand, and the mod asks again once the context has grown', OPTIONS, async ($, on) => {
  const engine: Engine = { tokens: 512_000, compactWaits: 1_000 }
  const { seen, toasts, end, turnEnds, typeReview, reviewCommand } = await session($, on, engine)
  const byHand = () => toasts.filter(t => t.includes('a record review was run by hand, so the reset this mod had under way is dropped')).length
  await end('ok')
  await turnEnds(HAND_OVER)
  await typeReview()
  await end('', 'aborted')
  expect(byHand()).toBe(1)
  engine.tokens = 611_000
  await end('ok')
  expect(seen.reviews.length).toBe(1)
  engine.tokens = 612_000
  await end('ok')
  expect(seen.reviews.length).toBe(2)
  await turnEnds(HAND_OVER)
  await reviewCommand({ kind: 'sdk' })
  await end('', 'aborted')
  expect(byHand()).toBe(2)
  await end('ok')
  expect(seen.reviews.length).toBe(2)
  expect(toasts.some(t => t.includes(DROPPED))).toBe(false)
  expect(seen).toEqual(expect.objectContaining({ compactions: [], prompts: [] }))
})
