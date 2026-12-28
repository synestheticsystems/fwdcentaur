import { expect, test } from 'claude-code/testing'

import type { EngineBehavior } from './testing/engine'
import { HAND_OVER, OPTIONS, session } from './testing/session'

// A turn is cut off while the mod waits for the review it asked for, as input that arrives in the
// review's turn can do. The review stays asked for, and the next turns' ends decide what comes of it.

/** The review the mod asked for at 512,000 tokens has begun, and its turn is cut off. */
async function reviewCutOff(...[$, on, engine]: Parameters<typeof session>) {
  const held = await session($, on, engine)
  await held.end('ok')
  await held.beginReview()
  await held.end('', 'aborted')
  return held
}

test('a turn that goes on with a review that was cut off and ends with its hand-over is followed by one compaction and one new start, with no second review', OPTIONS, async ($, on) => {
  const { seen, end } = await reviewCutOff($, on, { tokens: 512_000 })
  expect(seen).toEqual({ reviews: [expect.any(String)], compactions: [], prompts: [] })
  await end(HAND_OVER)
  expect(seen).toEqual({ reviews: [expect.any(String)], compactions: [expect.any(String)], prompts: [expect.any(String)] })
})

test('so is one that wrote the hand-over and then went on with other input', OPTIONS, async ($, on) => {
  const engine: EngineBehavior = { tokens: 512_000 }
  const { seen, end } = await reviewCutOff($, on, engine)
  engine.since = [{ role: 'assistant', text: HAND_OVER, toolUses: [] }]
  await end('An answer to what the person wrote meanwhile.')
  expect(seen).toEqual({ reviews: [expect.any(String)], compactions: [expect.any(String)], prompts: [expect.any(String)] })
})

test('a review that is cut off once its hand-over is written is followed by nothing then, and by the compaction and the new start at the next turn’s end', OPTIONS, async ($, on) => {
  const engine: EngineBehavior = { tokens: 512_000, since: [{ role: 'assistant', text: HAND_OVER, toolUses: [] }] }
  const { seen, end } = await reviewCutOff($, on, engine)
  expect(seen).toEqual({ reviews: [expect.any(String)], compactions: [], prompts: [] })
  await end('An answer to the person.')
  expect(seen).toEqual({ reviews: [expect.any(String)], compactions: [expect.any(String)], prompts: [expect.any(String)] })
})

test('a turn after a review that was cut off that ends with an answer and no hand-over is followed by the review again at once, with no notice of a dropped reset', OPTIONS, async ($, on) => {
  const engine: EngineBehavior = { tokens: 512_000 }
  const { seen, toasts, end, beginReview } = await reviewCutOff($, on, engine)
  engine.tokens = 513_000
  await end('An answer to the person.')
  expect(seen).toEqual({ reviews: [expect.any(String), expect.any(String)], compactions: [], prompts: [] })
  expect(toasts.at(-1)).toEqual(expect.stringContaining('no hand-over came of the review asked for; running /fwd:auto-context once more'))
  expect(toasts.some(t => t.includes('dropped'))).toBe(false)
  await beginReview()
  await end(HAND_OVER)
  expect(seen.compactions.length).toBe(1)
})

test('a turn after a review that was cut off that fails brings no review, and the next one that ends with an answer does', OPTIONS, async ($, on) => {
  const { seen, end } = await reviewCutOff($, on, { tokens: 512_000 })
  await end('', 'error')
  expect(seen.reviews.length).toBe(1)
  await end('An answer to the person.')
  expect(seen.reviews.length).toBe(2)
})

test('a hand-over the person asked for after a turn that was cut off, with no review of the mod’s before it, is left alone', OPTIONS, async ($, on) => {
  const engine: EngineBehavior = { tokens: 490_000 }
  const { seen, end } = await session($, on, engine)
  await end('', 'aborted')
  engine.tokens = 512_000
  await end(HAND_OVER)
  await end('ok')
  expect(seen).toEqual({ reviews: [], compactions: [], prompts: [] })
})

test('reviews that are cut off time after time, the context growing by 100,000 tokens and more, are no failed ones: none of them leads to a compaction without a hand-over', OPTIONS, async ($, on) => {
  const engine: EngineBehavior = { tokens: 512_000 }
  const { seen, end, beginReview } = await reviewCutOff($, on, engine)
  for (const tokens of [620_000, 730_000, 840_000]) {
    engine.tokens = tokens
    await end('An answer to the person.')
    await beginReview()
    await end('', 'aborted')
  }
  expect(seen.reviews.length).toBe(4)
  expect(seen.compactions).toEqual([])
})

test('a review that is cut off leaves the count of those that failed as it was: the reset runs without a hand-over after the second that did', OPTIONS, async ($, on) => {
  const { seen, toasts, end, beginReview } = await session($, on, { tokens: 512_000 })
  await end('ok')
  await beginReview()
  await end('NOT NOW')
  await beginReview()
  await end('', 'aborted')
  await end('An answer to the person.')
  expect(seen).toEqual(expect.objectContaining({ reviews: [expect.any(String), expect.any(String), expect.any(String)], compactions: [] }))
  await beginReview()
  await end('NOT NOW')
  expect(toasts.some(t => t.includes('2 reviews ended without a hand-over; compacting without one'))).toBe(true)
  expect(seen.compactions.length).toBe(1)
})

test('a review whose turn ahead of it was cut off before it began runs when its command has its turn, and its hand-over is followed by the reset', OPTIONS, async ($, on) => {
  const { seen, end, beginReview } = await session($, on, { tokens: 512_000 })
  await end('ok')
  await end('', 'aborted')
  expect((await beginReview()).text).toEqual(expect.stringContaining("the skill's text"))
  await end(HAND_OVER)
  expect(seen).toEqual({ reviews: [expect.any(String)], compactions: [expect.any(String)], prompts: [expect.any(String)] })
})

test('such a review that runs after the cut-off and ends without its hand-over has failed as any other: after the second the reset runs without one', OPTIONS, async ($, on) => {
  const { seen, end, beginReview } = await session($, on, { tokens: 512_000 })
  await end('ok')
  await end('', 'aborted')
  await beginReview()
  await end('NOT NOW')
  await beginReview()
  await end('NOT NOW')
  expect(seen).toEqual(expect.objectContaining({ reviews: [expect.any(String), expect.any(String)], compactions: [expect.any(String)] }))
})

test('a turn that runs on after a review that was cut off is told to end once, 100,000 tokens past the size of the cut-off and not before, and is ended 50,000 further', OPTIONS, async ($, on) => {
  const { seen, batch, end } = await reviewCutOff($, on, { tokens: 512_000 })
  expect(await batch(611_999)).toEqual({})
  const told = await batch(612_000)
  expect(told.preventContinuation).toBeUndefined()
  expect(told.additionalContext).toEqual([expect.stringContaining('At 662k tokens the turn is ended where it stands.')])
  expect(await batch(661_999)).toEqual({})
  expect((await batch(662_000)).preventContinuation).toBe(true)
  await end('Where the work stands.')
  expect(seen.reviews.length).toBe(2)
})

test('where that turn is cut off too, or fails, the one after it is told to end again: from the size of the last cut-off', OPTIONS, async ($, on) => {
  const { batch, end } = await reviewCutOff($, on, { tokens: 512_000 })
  expect((await batch(612_000)).additionalContext?.length).toBe(1)
  await end('', 'error')
  expect((await batch(613_000)).additionalContext?.length).toBe(1)
  await end('', 'aborted')
  expect(await batch(712_999)).toEqual({})
  expect((await batch(713_000)).additionalContext?.length).toBe(1)
})

test('a review the agent begins again by itself after the mod’s was cut off is neither told to end nor ended, and its hand-over is followed by the reset', OPTIONS, async ($, on) => {
  const { seen, batch, end, agentBeginsReview } = await reviewCutOff($, on, { tokens: 512_000 })
  await agentBeginsReview(520_000)
  expect(await batch(670_000)).toEqual({})
  await end(HAND_OVER)
  expect(seen).toEqual({ reviews: [expect.any(String)], compactions: [expect.any(String)], prompts: [expect.any(String)] })
})

for (const [byHand, runs] of [
  ['a review the person types', 'typeReview'],
  ['a /handoff', 'typeHandoff'],
] as const) {
  for (const reason of ['answer', 'aborted'] as const) {
    test(`${byHand} after the mod’s review was cut off drops the reset with its notice, where its own turn ends with ${reason === 'answer' ? 'an answer' : 'a cut-off'}: no compaction and no review follow`, OPTIONS, async ($, on) => {
      const cutOff = await reviewCutOff($, on, { tokens: 512_000 })
      await cutOff[runs]()
      await cutOff.end(HAND_OVER, reason)
      expect(cutOff.toasts.at(-1)).toEqual(expect.stringContaining('a record review was run by hand, so the reset this mod had under way is dropped'))
      await cutOff.end('ok')
      expect(cutOff.seen).toEqual({ reviews: [expect.any(String)], compactions: [], prompts: [] })
      expect(cutOff.stored()).toEqual({ phase: 'watching', steppedBackAt: 512_000 })
    })
  }
}

test('once the context has shrunk below the threshold after a review was cut off, the review is due at the threshold again, for a running turn too', OPTIONS, async ($, on) => {
  const { seen, batch, end } = await reviewCutOff($, on, { tokens: 560_000 })
  expect(await batch(40_000)).toEqual({})
  expect((await batch(500_000)).additionalContext?.length).toBe(1)
  await end('ok')
  expect(seen.reviews.length).toBe(2)
})

test('where the context has shrunk below the threshold as the review is cut off, another hand has made the reset, and the mod watches from the threshold again', OPTIONS, async ($, on) => {
  const engine: EngineBehavior = { tokens: 512_000 }
  const { seen, end, beginReview, stored } = await session($, on, engine)
  await end('ok')
  await beginReview()
  engine.tokens = 40_000
  await end('', 'aborted')
  expect(stored()).toEqual({ phase: 'watching' })
  await end('ok')
  expect(seen).toEqual({ reviews: [expect.any(String)], compactions: [], prompts: [] })
})
