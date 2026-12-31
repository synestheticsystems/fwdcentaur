import { expect, test } from 'claude-code/testing'

import { HAND_OVER, OPTIONS, session } from './testing/session'
import type { EngineBehavior } from './testing/engine'

test('while the size a compaction left is awaited, a batch of tool calls neither tells the turn to end nor ends it, and one that shows the context still as large leads to one more /compact at that turn’s end', OPTIONS, async ($, on) => {
  const { seen, end, batch, stored } = await session($, on, { tokens: 512_000 })
  await end('ok')
  await end(HAND_OVER)
  expect(await batch(560_000)).toEqual({})
  expect(stored()).toEqual({ phase: 'compacting', reviewed: true, attempt: 2 })
  expect(await batch(570_000)).toEqual({})
  expect(seen.compactions.length).toBe(1)
  await end('went on from the hand-over')
  expect(seen.compactions.length).toBe(2)
  expect(seen.reviews.length).toBe(1)
})

test('a review the person raises while the mod is still saying what a batch’s size decided stays theirs', OPTIONS, async ($, on) => {
  let holds = false
  let taken = () => {}
  const untilTaken = new Promise<void>(resolve => {
    taken = resolve
  })
  // A notice the mod writes is taken by the session only once the test says so.
  on('session.append', async (_, e, next) => {
    if (holds) {
      await untilTaken
    }
    return next(e)
  })
  const engine: EngineBehavior = { tokens: 512_000 }
  const { end, turnEnds, batch, reviewCommand, stored, clock } = await session($, on, engine)
  await end('ok')
  await end(HAND_OVER)
  engine.tokens = 512_000
  await turnEnds('went on from the hand-over')
  holds = true
  const answered = batch(512_000)
  await clock.settle()
  await reviewCommand({ kind: 'sdk' })
  taken()
  await answered
  expect(stored()).toEqual({ phase: 'watching', steppedBackAt: 512_000, review: 'raised' })
})

test('a running turn that passes the threshold is told to end, once, and runs on', OPTIONS, async ($, on) => {
  const { seen, batch } = await session($, on, { tokens: 400_000 })
  expect(await batch(499_000)).toEqual({})
  const told = await batch(503_000)
  expect(told.preventContinuation).toBeUndefined()
  expect(told.additionalContext?.length).toBe(1)
  expect(told.additionalContext?.[0]?.startsWith("auto-context: this session's context is at 503k tokens, so its record review and reset are due.")).toBe(true)
  expect(told.additionalContext?.[0]).toEqual(expect.stringContaining('At 550k tokens the turn is ended where it stands.'))
  expect(await batch(549_000)).toEqual({})
  expect(seen).toEqual({ reviews: [], compactions: [], prompts: [] })
})

test('a review the person raises while a running turn is being told to end stays theirs: its hand-over is followed by no compaction', OPTIONS, async ($, on) => {
  const engine: EngineBehavior = { tokens: 512_000 }
  const { seen, end, batch, beginReview, reviewCommand, loadSkill, stored } = await session($, on, engine)
  await end('ok')
  await beginReview()
  await end('', 'aborted')
  engine.beforeNextReadIsAnswered = () => reviewCommand({ kind: 'sdk' })
  expect((await batch(612_000)).additionalContext?.length).toBe(1)
  expect(stored()).toEqual(expect.objectContaining({ review: 'raised', told: true }))
  await loadSkill()
  await end(HAND_OVER)
  expect(seen.compactions).toEqual([])
})

test('a running turn 50,000 tokens past the threshold is ended, told to end before or not, and its review follows; after the reset the next turn that runs as far is ended too', OPTIONS, async ($, on) => {
  const { seen, end, batch } = await session($, on, { tokens: 400_000 })
  await batch(503_000)
  expect((await batch(550_000)).preventContinuation).toBe(true)
  await end('')
  expect(seen.reviews.length).toBe(1)
  await end(HAND_OVER)
  expect(await batch(41_000)).toEqual({})
  const ended = await batch(561_000)
  expect(ended.preventContinuation).toBe(true)
  expect(ended.stopReason).toEqual(expect.stringContaining('The review comes next, in a turn of its own that nothing cuts short'))
})

test('the review the mod asked for is neither told to end nor ended', OPTIONS, async ($, on) => {
  const { end, batch, beginReview, stored } = await session($, on, { tokens: 512_000 })
  await end('ok')
  await beginReview()
  expect(stored()).toEqual(expect.objectContaining({ phase: 'reviewing', review: 'mod' }))
  expect(await batch(530_000)).toEqual({})
  expect(await batch(700_000)).toEqual({})
})

test('a review typed by hand is neither told to end nor ended, and the turn after it is told once the context has grown', OPTIONS, async ($, on) => {
  const { seen, end, batch, typeReview } = await session($, on, { tokens: 490_000 })
  await typeReview()
  expect(await batch(505_000)).toEqual({})
  expect(await batch(560_000)).toEqual({})
  await end('The review ended without its last line.')
  expect(seen).toEqual({ reviews: [], compactions: [], prompts: [] })
  expect(await batch(659_000)).toEqual({})
  expect((await batch(661_000)).additionalContext?.length).toBe(1)
})

test("a subagent's batch is left alone, whatever the size of the session's context", OPTIONS, async ($, on) => {
  const { batch } = await session($, on, { tokens: 400_000 })
  expect(await batch(560_000, 'a1')).toEqual({})
  expect((await batch(560_000)).preventContinuation).toBe(true)
})

test('what the hooks beneath hand the model after a batch is kept', OPTIONS, async ($, on) => {
  const { batch } = await session($, on, { tokens: 400_000, afterBatch: 'from a settings hook' })
  const told = await batch(503_000)
  expect(told.additionalContext?.length).toBe(2)
  expect(told.additionalContext?.[0]).toBe('from a settings hook')
})

test('what the hooks beneath hand the model is kept where the turn is ended, and where a review begins', OPTIONS, async ($, on) => {
  const { batch, agentBeginsReview } = await session($, on, { tokens: 400_000, afterBatch: 'from a settings hook' })
  expect(await batch(560_000)).toEqual({ additionalContext: ['from a settings hook'], preventContinuation: true, stopReason: expect.any(String) })
  expect(await agentBeginsReview(561_000)).toEqual({ additionalContext: ['from a settings hook'] })
})

test('a turn cut off after it was told to end starts no review, and the next turn is told again', OPTIONS, async ($, on) => {
  const { seen, end, batch } = await session($, on, { tokens: 400_000 })
  await batch(503_000)
  await end('', 'aborted')
  expect(seen.reviews).toEqual([])
  expect((await batch(506_000)).additionalContext?.length).toBe(1)
})

test('where a batch gives the first size after a turn that was cut off, and it is below the threshold, the review is due at the threshold again, not after a wait for growth', OPTIONS, async ($, on) => {
  const engine: EngineBehavior = { tokens: 512_000 }
  const { end, batch, stored } = await session($, on, engine)
  await end('ok')
  await end(HAND_OVER)
  await end('', 'aborted')
  expect(stored()).toEqual({ phase: 'measuring', reviewed: true, attempt: 1, dropped: 'cutOff' })
  await batch(450_000)
  expect(stored()).toEqual({ phase: 'watching' })
})

test('while the mod waits after a /fwd:auto-context typed by hand, a running turn is not told to end', OPTIONS, async ($, on) => {
  const { end, batch, typeReview } = await session($, on, { tokens: 520_000 })
  await typeReview()
  await end(HAND_OVER)
  expect(await batch(619_000)).toEqual({})
  expect((await batch(621_000)).additionalContext?.length).toBe(1)
})

test('a running turn in a session whose window is no larger than the threshold is left alone, even at the threshold', { options: { autoContext: true, autoContextThreshold: 200_000 } }, async ($, on) => {
  const engine: EngineBehavior = { tokens: 100_000, window: 200_000 }
  const { batch } = await session($, on, engine)
  expect(await batch(200_000)).toEqual({})
  engine.window = 1_000_000
  expect((await batch(200_000)).additionalContext?.length).toBe(1)
})

test('a turn that was told to end before a reload is not told a second time after it, and its end forgets the telling', OPTIONS, async ($, on) => {
  const { end, batch } = await session($, on, { tokens: 520_000, stored: { phase: 'watching', told: true } })
  expect(await batch(530_000)).toEqual({})
  await end('', 'aborted')
  expect((await batch(531_000)).additionalContext?.length).toBe(1)
})
