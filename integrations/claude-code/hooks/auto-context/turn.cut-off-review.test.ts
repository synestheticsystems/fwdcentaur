import { expect, test } from 'claude-code/testing'

import type { EngineBehavior } from './testing/engine'
import { HAND_OVER, OPTIONS, session } from './testing/session'

// A turn is cut off while the mod waits for the review it asked for, as input that arrives in the
// review's turn can do. The review stays asked for, and the next turns' ends decide what comes of it.
// The same holds for a review that the agent ran in a turn that was told to end:
// turn.cut-off-agents-review.test.ts.

/** The review the mod asked for has begun, and its turn is cut off at the same size. */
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

test('a turn that writes the hand-over of a review that was cut off and then goes on with other input is followed by one compaction and one new start', OPTIONS, async ($, on) => {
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

for (const [rewind, isLeft, follows] of [
  ['past that answer', false, 'the review again'],
  ['to a place after that answer', true, 'the compaction'],
] as const) {
  test(`where the last answer of a turn cut off was the hand-over and the person then rewinds ${rewind}, what the session holds decides: the next turn is followed by ${follows}`, OPTIONS, async ($, on) => {
    const engine: EngineBehavior = { tokens: 560_000 }
    const { seen, end, batch, beginReview } = await session($, on, engine)
    await end('ok')
    await beginReview()
    await end(HAND_OVER, 'aborted')
    engine.since = isLeft ? [{ role: 'assistant', text: HAND_OVER, toolUses: [] }] : []
    await batch(555_000)
    await end('An answer to the person.')
    expect(seen.compactions.length).toBe(isLeft ? 1 : 0)
    expect(seen.reviews.length).toBe(isLeft ? 1 : 2)
  })
}

test('where the last answer of a turn cut off was the hand-over, and the person rewinds past it in a session whose next turn has grown larger again by the first size read, the review is asked for again', OPTIONS, async ($, on) => {
  const engine: EngineBehavior = { tokens: 560_000, since: [] }
  const { seen, end, beginReview } = await session($, on, engine)
  await end('ok')
  await beginReview()
  await end(HAND_OVER, 'aborted')
  engine.tokens = 565_000
  await end('An answer to the person.')
  expect(seen).toEqual({ reviews: [expect.any(String), expect.any(String)], compactions: [], prompts: [] })
})

test('where the last answer of a turn cut off was the hand-over, the context has shrunk since and what the session wrote cannot be read, the review is asked for again', OPTIONS, async ($, on) => {
  const engine: EngineBehavior = { tokens: 560_000, rowsSince: 'refused' }
  const { seen, end, beginReview } = await session($, on, engine)
  await end('ok')
  await beginReview()
  await end(HAND_OVER, 'aborted')
  engine.tokens = 540_000
  await end('An answer to the person.')
  expect(seen).toEqual({ reviews: [expect.any(String), expect.any(String)], compactions: [], prompts: [] })
})

test('a hand-over that was the last answer of a turn cut off, and that a later turn that failed found gone from what the session holds, is not believed again where the next turn’s end cannot read it: the review is asked for again', OPTIONS, async ($, on) => {
  const engine: EngineBehavior = { tokens: 560_000, since: [] }
  const { seen, end, beginReview } = await session($, on, engine)
  await end('ok')
  await beginReview()
  await end(HAND_OVER, 'aborted')
  engine.tokens = 565_000
  await end('', 'error')
  engine.rowsSince = 'refused'
  await end('An answer to the person.')
  expect(seen).toEqual({ reviews: [expect.any(String), expect.any(String)], compactions: [], prompts: [] })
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

test('a review that begins only after the turn ahead of it was cut off, and ends without its hand-over, has failed as any other: after the second the reset runs without one', OPTIONS, async ($, on) => {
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

test('where a turn that was told to end after a review was cut off fails, or is cut off too, the one after it is told to end again: from the size of the last cut-off', OPTIONS, async ($, on) => {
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

test('a second review that is cut off, and asked for again at a turn’s end that has no size to read, is still to come after a turn that ran ahead of it: no compaction without a hand-over follows', OPTIONS, async ($, on) => {
  const engine: EngineBehavior = { tokens: 512_000 }
  const { seen, end, beginReview } = await session($, on, engine)
  await end('ok')
  await beginReview()
  await end('NOT NOW')
  await beginReview()
  engine.tokens = 650_000
  await end('', 'aborted')
  engine.tokens = undefined
  await end('An answer to the person.')
  engine.tokens = 650_000
  await end('A turn that ran ahead of the review.')
  expect(seen).toEqual({ reviews: [expect.any(String), expect.any(String), expect.any(String)], compactions: [], prompts: [] })
})

test('a rewind after the cut-off that is seen only at the end of a turn that fails gives the next running turn its room from the smaller size', OPTIONS, async ($, on) => {
  const engine: EngineBehavior = { tokens: 900_000 }
  const { end, batch } = await reviewCutOff($, on, engine)
  engine.tokens = 555_000
  await end('', 'error')
  expect((await batch(655_000)).additionalContext).toEqual([expect.stringContaining('At 705k tokens the turn is ended where it stands.')])
})

test('a review the person raises while the cut-off of the mod’s is being stored stays theirs: its hand-over is followed by no compaction', OPTIONS, async ($, on) => {
  const engine: EngineBehavior = { tokens: 512_000 }
  const { seen, end, turnEnds, beginReview, reviewCommand, loadSkill, stored } = await session($, on, engine)
  await end('ok')
  await beginReview()
  engine.beforeNextReadIsAnswered = () => reviewCommand({ kind: 'sdk' })
  await turnEnds('', 'aborted')
  expect(stored()).toEqual(expect.objectContaining({ review: 'raised', cutOffAt: 512_000 }))
  await loadSkill()
  await end(HAND_OVER)
  expect(seen.compactions).toEqual([])
})

for (const [sizeRead, tokens] of [
  ['at which the running turn is due to be told to end', 612_000],
  ['smaller than the cut-off’s', 505_000],
] as const) {
  test(`a compaction by another hand while a batch is taking in a size ${sizeRead} stands: the batch tells the turn nothing and brings no wait back`, OPTIONS, async ($, on) => {
    const engine: EngineBehavior = { tokens: 512_000 }
    const { batch, typeCompact, stored } = await reviewCutOff($, on, engine)
    engine.beforeNextReadIsAnswered = () => typeCompact()
    expect(await batch(tokens)).toEqual({})
    expect(stored()).toEqual({ phase: 'watching' })
  })
}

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

// What the session's state holds after the cut-off, which a reload of the module leaves as it was.

for (const [whose, attempt, asksWith] of [
  ['the mod’s second review', 2, 2],
  ['the agent’s own review', 0, 1],
] as const) {
  test(`after a reload that follows the cut-off of ${whose}, the hand-over is looked for from the row it began after, and with none the review asked for has the number ${asksWith}`, OPTIONS, async ($, on) => {
    const cutOff = { phase: 'reviewing', askedAt: 512_000, attempt, askedAfter: 'the-row-before-the-review', cutOffAt: 512_000 } as const
    const { seen, rowReads, end, stored } = await session($, on, { tokens: 512_000, stored: cutOff })
    await end('', 'aborted')
    await end('', 'aborted')
    expect(stored()).toEqual(cutOff)
    await end('An answer to the person.')
    expect(rowReads[0]).toBe(JSON.stringify({ after: 'the-row-before-the-review' }))
    expect(seen).toEqual({ reviews: [expect.any(String)], compactions: [], prompts: [] })
    expect(stored()).toEqual(expect.objectContaining({ phase: 'reviewing', attempt: asksWith }))
  })
}

test('a review of the mod’s that begins only after the turn ahead of it was cut off is neither told to end nor ended, however far it runs', OPTIONS, async ($, on) => {
  const { end, batch, beginReview } = await session($, on, { tokens: 512_000 })
  await end('ok')
  await end('', 'aborted')
  await beginReview()
  expect(await batch(612_000)).toEqual({})
  expect(await batch(700_000)).toEqual({})
})

test('a review the agent begins again after a cut-off and that fails is over with its turn: the next running turn is told to end', OPTIONS, async ($, on) => {
  const { end, batch, agentBeginsReview } = await reviewCutOff($, on, { tokens: 512_000 })
  await agentBeginsReview(520_000)
  await end('', 'error')
  expect((await batch(612_000)).additionalContext?.length).toBe(1)
})
