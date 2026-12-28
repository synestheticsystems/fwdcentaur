import { expect, test } from 'claude-code/testing'

import type { EngineBehavior } from './testing/engine'
import { HAND_OVER, OPTIONS, session } from './testing/session'

// A turn is cut off while the mod waits for the review it asked for, as input that arrives in the
// review's turn can do. The review stays asked for, and the next turns' ends decide what comes of it.
// The same holds for a review that the agent ran in a turn that was told to end: the last part.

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

test('a hand-over that was the last answer of a turn cut off is followed by the compaction at the next turn’s end, though another cut-off comes between and what the session wrote cannot be read', OPTIONS, async ($, on) => {
  const { seen, end, beginReview } = await session($, on, { tokens: 512_000, rowsSince: 'refused' })
  await end('ok')
  await beginReview()
  await end(HAND_OVER, 'aborted')
  await end('', 'aborted')
  expect(seen.compactions).toEqual([])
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

test('a second cut-off that has no size to read leaves the size of the first: a running turn is told to end 100,000 tokens past it', OPTIONS, async ($, on) => {
  const engine: EngineBehavior = { tokens: 512_000 }
  const { end, batch, beginReview } = await session($, on, engine)
  await end('ok')
  await beginReview()
  engine.tokens = 650_000
  await end('', 'aborted')
  engine.tokens = undefined
  await end('', 'aborted')
  expect(await batch(749_999)).toEqual({})
  expect((await batch(750_000)).additionalContext?.length).toBe(1)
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

test('once the context has shrunk far below the size of the cut-off, a running turn has its room from there and never under the threshold, and the review is asked for at its end', OPTIONS, async ($, on) => {
  const { seen, batch, end } = await reviewCutOff($, on, { tokens: 900_000 })
  expect(await batch(40_000)).toEqual({})
  expect(await batch(499_999)).toEqual({})
  expect((await batch(500_000)).additionalContext).toEqual([expect.stringContaining('At 550k tokens the turn is ended where it stands.')])
  expect((await batch(550_000)).preventContinuation).toBe(true)
  await end('Where the work stands.')
  expect(seen.reviews.length).toBe(2)
})

test('a small rewind after the cut-off, still past the threshold, leaves the review asked for: a running turn has its room from the smaller size, and the review follows at its end', OPTIONS, async ($, on) => {
  const { seen, batch, end } = await reviewCutOff($, on, { tokens: 560_000 })
  expect(await batch(555_000)).toEqual({})
  expect(await batch(654_999)).toEqual({})
  expect((await batch(655_000)).additionalContext).toEqual([expect.stringContaining('At 705k tokens the turn is ended where it stands.')])
  await end('Where the work stands.')
  expect(seen.reviews.length).toBe(2)
})

for (const reads of ['at its end alone', 'in a batch of its tool calls too'] as const) {
  test(`where a turn after the cut-off ends below the threshold with a hand-over, that size read ${reads}, nothing follows it, and the review is due at the threshold again`, OPTIONS, async ($, on) => {
    const engine: EngineBehavior = { tokens: 560_000 }
    const { seen, batch, end, stored } = await reviewCutOff($, on, engine)
    engine.tokens = 480_000
    if (reads === 'in a batch of its tool calls too') {
      await batch(480_000)
    }
    await end(HAND_OVER)
    expect(stored()).toEqual({ phase: 'watching' })
    engine.tokens = 500_000
    await end('ok')
    expect(seen).toEqual({ reviews: [expect.any(String), expect.any(String)], compactions: [], prompts: [] })
  })
}

test('a compaction by another hand after the cut-off ends the wait for the review, though the agent begins it again: its hand-over is followed by no second compaction', OPTIONS, async ($, on) => {
  const { seen, batch, end, typeCompact, agentBeginsReview, stored } = await reviewCutOff($, on, { tokens: 560_000 })
  await typeCompact()
  expect(stored()).toEqual({ phase: 'watching' })
  await agentBeginsReview(480_000)
  await batch(510_000)
  await end(HAND_OVER)
  expect(seen).toEqual({ reviews: [expect.any(String)], compactions: [], prompts: [] })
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

// The agent's own review, in the place of the one the mod was about to ask for.

/** A turn is told to end, the agent runs the review itself in it, and it is cut off at 520,000 tokens. */
async function agentsReviewCutOff(...[$, on, engine]: Parameters<typeof session>) {
  const held = await session($, on, engine)
  await held.batch(503_000)
  await held.agentBeginsReview(520_000)
  await held.end('', 'aborted')
  return held
}

test('a turn that goes on with the agent’s own review, cut off in a turn that was told to end, and ends with its hand-over is followed by one compaction and one new start, and by no review of the mod’s', OPTIONS, async ($, on) => {
  const { seen, end } = await agentsReviewCutOff($, on, { tokens: 400_000 })
  expect(seen).toEqual({ reviews: [], compactions: [], prompts: [] })
  await end(HAND_OVER)
  expect(seen).toEqual({ reviews: [], compactions: [expect.any(String)], prompts: [expect.any(String)] })
})

test('so is one that ends in other words, where the agent had written the hand-over since its review began', OPTIONS, async ($, on) => {
  const { seen, rowReads, end } = await agentsReviewCutOff($, on, { tokens: 400_000, since: [{ role: 'assistant', text: HAND_OVER, toolUses: [] }] })
  expect(seen).toEqual({ reviews: [], compactions: [], prompts: [] })
  await end('An answer to the person.')
  expect(seen).toEqual({ reviews: [], compactions: [expect.any(String)], prompts: [expect.any(String)] })
  expect(rowReads.at(-1)).toBe(JSON.stringify({ after: 'the-newest-row' }))
})

test('a turn after the agent’s own review was cut off so that ends with an answer and no hand-over is followed at once by the first review the mod asks for, whose request names none before it', OPTIONS, async ($, on) => {
  const { seen, toasts, end } = await agentsReviewCutOff($, on, { tokens: 400_000 })
  await end('An answer to the person.')
  expect(seen).toEqual({ reviews: [expect.any(String)], compactions: [], prompts: [] })
  expect(seen.reviews[0]).not.toEqual(expect.stringContaining('ended without its hand-over'))
  expect(toasts).toEqual([expect.stringContaining('the context is at 520k tokens; running /fwd:auto-context to review the record')])
})

test('where what the agent wrote since its review began cannot be read then, the mod says so as it asks', OPTIONS, async ($, on) => {
  const { seen, toasts, end } = await agentsReviewCutOff($, on, { tokens: 400_000, rowsSince: 'refused' })
  await end('An answer to the person.')
  expect(seen.reviews.length).toBe(1)
  expect(toasts).toEqual([expect.stringContaining('could not be read (no row the-newest-row); running /fwd:auto-context once more')])
})

test('the agent’s own review cut off so is no failed one: the reset runs without a hand-over only after two that the mod asked for', OPTIONS, async ($, on) => {
  const { seen, end, agentBeginsReview, beginReview } = await agentsReviewCutOff($, on, { tokens: 400_000 })
  await agentBeginsReview(530_000)
  await end('', 'aborted')
  await end('An answer to the person.')
  await beginReview()
  await end('NOT NOW')
  expect(seen).toEqual({ reviews: [expect.any(String), expect.any(String)], compactions: [], prompts: [] })
  await beginReview()
  await end('NOT NOW')
  expect(seen.reviews.length).toBe(2)
  expect(seen.compactions.length).toBe(1)
})

for (const reason of ['answer', 'aborted'] as const) {
  test(`a review the agent ran in a turn that was not told to end is left alone with its hand-over, where that turn ends with ${reason === 'answer' ? 'an answer' : 'a cut-off'}: nothing follows the next turn, and the mod asks once the context has grown`, OPTIONS, async ($, on) => {
    const engine: EngineBehavior = { tokens: 490_000, since: [{ role: 'assistant', text: HAND_OVER, toolUses: [] }] }
    const { seen, end, agentBeginsReview, stored } = await session($, on, engine)
    await agentBeginsReview(505_000)
    await end(HAND_OVER, reason)
    expect(stored()).toEqual({ phase: 'watching', steppedBackAt: 505_000 })
    await end('ok')
    expect(seen).toEqual({ reviews: [], compactions: [], prompts: [] })
    engine.tokens = 605_000
    await end('ok')
    expect(seen.reviews.length).toBe(1)
  })
}

test('a turn that runs on after the agent’s own review was cut off so is told to end once, 100,000 tokens past the size of the cut-off, and is ended 50,000 further', OPTIONS, async ($, on) => {
  const { batch } = await agentsReviewCutOff($, on, { tokens: 400_000 })
  expect(await batch(619_999)).toEqual({})
  expect((await batch(620_000)).additionalContext).toEqual([expect.stringContaining('At 670k tokens the turn is ended where it stands.')])
  expect(await batch(669_999)).toEqual({})
  expect((await batch(670_000)).preventContinuation).toBe(true)
})

for (const [byHand, runs] of [
  ['a review the person types', 'typeReview'],
  ['a /handoff', 'typeHandoff'],
] as const) {
  test(`${byHand} after the agent’s own review was cut off so leaves all to the person: no compaction and no review follow`, OPTIONS, async ($, on) => {
    const cutOff = await agentsReviewCutOff($, on, { tokens: 400_000 })
    await cutOff[runs]()
    await cutOff.end(HAND_OVER)
    await cutOff.end('ok')
    expect(cutOff.seen).toEqual({ reviews: [], compactions: [], prompts: [] })
    expect(cutOff.stored()).toEqual({ phase: 'watching', steppedBackAt: 520_000 })
  })
}

test('a review the person raised in the turn of the agent’s own takes it over, though that turn is cut off: nothing follows the next one', OPTIONS, async ($, on) => {
  const { seen, end, batch, agentBeginsReview, typeReview } = await session($, on, { tokens: 400_000 })
  await batch(503_000)
  await agentBeginsReview(520_000)
  await typeReview()
  await end('', 'aborted')
  await end(HAND_OVER)
  expect(seen).toEqual({ reviews: [], compactions: [], prompts: [] })
})

test('where the agent’s own review is cut off with no size to read, in a turn told to end far past the threshold, the next running turn has its room from where that telling was counted', OPTIONS, async ($, on) => {
  const engine: EngineBehavior = { tokens: 700_000, stored: { phase: 'watching', roomFrom: 700_000 } }
  const { end, batch, agentBeginsReview } = await session($, on, engine)
  expect((await batch(701_000)).additionalContext?.length).toBe(1)
  await agentBeginsReview(702_000)
  engine.tokens = undefined
  await end('', 'aborted')
  expect(await batch(799_999)).toEqual({})
  expect((await batch(800_000)).additionalContext?.length).toBe(1)
})
