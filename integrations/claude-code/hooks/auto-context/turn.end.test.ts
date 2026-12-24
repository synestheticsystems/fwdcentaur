import { expect, test } from 'claude-code/testing'

import { HAND_OVER, OPTIONS, session } from './testing/session'
import type { Engine } from './testing/session'

test('below the threshold the mod does nothing, and at it the review is asked for', OPTIONS, async ($, on) => {
  const engine: Engine = { tokens: 499_999 }
  const { seen, end } = await session($, on, engine)
  await end('ok')
  expect(seen).toEqual({ reviews: [], compactions: [], prompts: [] })
  engine.tokens = 500_000
  await end('ok')
  expect(seen.reviews.length).toBe(1)
})

test('past the threshold it runs /fwd:auto-context once, not again on the next turn', OPTIONS, async ($, on) => {
  const { seen, end } = await session($, on, { tokens: 512_000 })
  await end('ok')
  await end('a background agent reported')
  expect(seen.reviews.length).toBe(1)
  expect(seen.reviews[0]).toEqual(expect.stringContaining('fwd:auto-context auto-context: this session'))
  expect(seen.reviews[0]).toEqual(expect.stringContaining('write no restart prompt'))
})

test('a session whose window is no larger than the threshold is left alone, even at the threshold', { options: { autoContext: true, autoContextThreshold: 200_000 } }, async ($, on) => {
  const engine: Engine = { tokens: 200_000, window: 200_000 }
  const { seen, end } = await session($, on, engine)
  await end('ok')
  expect(seen.reviews).toEqual([])
  engine.window = 1_000_000
  await end('ok')
  expect(seen.reviews.length).toBe(1)
})

test("a subagent's turn does not count as the session's", OPTIONS, async ($, on) => {
  const { seen, end } = await session($, on, { tokens: 600_000 })
  await end('ok', 'answer', 'a1')
  expect(seen.reviews).toEqual([])
  await end('ok')
  expect(seen.reviews.length).toBe(1)
})

test('after the compaction the threshold applies again', OPTIONS, async ($, on) => {
  const engine: Engine = { tokens: 512_000 }
  const { seen, end } = await session($, on, engine)
  await end('ok')
  await end(HAND_OVER)
  engine.tokens = 40_000
  await end('carried on')
  engine.tokens = 505_000
  await end('ok')
  expect(seen.reviews.length).toBe(2)
  expect(seen.compactions.length).toBe(1)
})

test('a hand-over that no review is known to have written is left alone as one typed by hand is', OPTIONS, async ($, on) => {
  const engine: Engine = { tokens: 520_000 }
  const { seen, end } = await session($, on, engine)
  await end(HAND_OVER)
  engine.tokens = 560_000
  await end('ok')
  expect(seen).toEqual({ reviews: [], compactions: [], prompts: [] })
  engine.tokens = 625_000
  await end('ok')
  expect(seen.reviews.length).toBe(1)
})

test('a review that is cut off leaves no notice of a dropped reset, and is asked for again once the context has grown', OPTIONS, async ($, on) => {
  const engine: Engine = { tokens: 512_000 }
  const { seen, toasts, end, beginReview } = await session($, on, engine)
  await end('ok')
  await beginReview()
  await end('', 'aborted')
  expect(toasts.some(t => t.includes('dropped'))).toBe(false)
  expect(seen.reviews.length).toBe(1)
  engine.tokens = 530_000
  await end('ok')
  expect(seen.reviews.length).toBe(1)
  engine.tokens = 615_000
  await end('ok')
  expect(seen.reviews.length).toBe(2)
})

test('a review the agent starts in the batch that gives the first size after a compaction is kept with what that size says', OPTIONS, async ($, on) => {
  const { end, agentBeginsReview, stored } = await session($, on, { tokens: 512_000 })
  await end('ok')
  await end(HAND_OVER)
  expect(await agentBeginsReview(45_000)).toEqual({})
  expect(stored()).toEqual({ phase: 'watching', nextAskAt: 500_000, review: 'agent' })
})

test('a turn that was told to end and ran the review itself is followed by the reset, with no second review', OPTIONS, async ($, on) => {
  const { seen, end, batch, agentBeginsReview } = await session($, on, { tokens: 400_000 })
  await batch(503_000)
  expect(await agentBeginsReview(520_000)).toEqual({})
  expect(await batch(552_000)).toEqual({})
  await end(HAND_OVER)
  expect(seen.reviews).toEqual([])
  expect(seen.compactions.length).toBe(1)
  expect(seen.prompts.length).toBe(1)
})

test('a hand-over printed in a turn that was told to end, with no review that the agent is known to have started, is left alone as one typed by hand is', OPTIONS, async ($, on) => {
  const { seen, end, batch, stored } = await session($, on, { tokens: 400_000 })
  await batch(503_000)
  await end(HAND_OVER)
  expect(seen).toEqual({ reviews: [], compactions: [], prompts: [] })
  expect(stored()).toEqual({ phase: 'watching', nextAskAt: 603_000 })
})

test('a turn the person stops after it was told to end, ran the review itself and printed its hand-over is followed by no compaction and no new start', OPTIONS, async ($, on) => {
  const engine: Engine = { tokens: 400_000 }
  const { seen, end, batch, agentBeginsReview } = await session($, on, engine)
  await batch(503_000)
  await agentBeginsReview(520_000)
  await end(HAND_OVER, 'aborted')
  engine.tokens = 560_000
  await end('ok')
  expect(seen).toEqual({ reviews: [], compactions: [], prompts: [] })
  engine.tokens = 625_000
  await end('ok')
  expect(seen.reviews.length).toBe(1)
})

test('a turn the person stops while the size a compaction left is awaited leads to no further /compact, though it shows the context still as large', OPTIONS, async ($, on) => {
  const engine: Engine = { tokens: 512_000 }
  const { seen, end, stored } = await session($, on, engine)
  await end('ok')
  await end(HAND_OVER)
  engine.tokens = 512_000
  await end('', 'aborted')
  expect(seen.compactions.length).toBe(1)
  expect(stored()).toEqual({ phase: 'watching', nextAskAt: 612_000 })
})

test('a turn the person stops before any response has given the size a compaction left is kept in mind: a context found as large as before then brings no further /compact, and the mod waits for it to grow', OPTIONS, async ($, on) => {
  const engine: Engine = { tokens: 512_000 }
  const { seen, end, stored } = await session($, on, engine)
  await end('ok')
  await end(HAND_OVER)
  await end('', 'aborted')
  expect(stored()).toEqual({ phase: 'measuring', reviewed: true, attempt: 1, stopped: true })
  engine.tokens = 512_000
  await end('ok')
  expect(seen.compactions.length).toBe(1)
  expect(stored()).toEqual({ phase: 'watching', nextAskAt: 612_000 })
})

test('a turn the person stops before the size a compaction left is known changes nothing where the context is then found small', OPTIONS, async ($, on) => {
  const engine: Engine = { tokens: 512_000 }
  const { end, stored } = await session($, on, engine)
  await end('ok')
  await end(HAND_OVER)
  await end('', 'aborted')
  engine.tokens = 30_000
  await end('ok')
  expect(stored()).toEqual({ phase: 'watching', nextAskAt: 500_000 })
})
