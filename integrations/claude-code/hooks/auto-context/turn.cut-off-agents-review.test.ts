import { expect, test } from 'claude-code/testing'

import type { EngineBehavior } from './testing/engine'
import { HAND_OVER, OPTIONS, session } from './testing/session'

// A turn that was told to end runs the review itself, in the place of the one the mod was about to
// ask for, and is cut off in it. The review is waited for as one of the mod's own is, which
// turn.cut-off-review.test.ts holds.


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

test('a turn that ends in other words after the agent’s own review was cut off, in a turn that was told to end, is followed by the compaction and the new start where the agent has written the hand-over since its review began', OPTIONS, async ($, on) => {
  const { seen, rowReads, end } = await agentsReviewCutOff($, on, { tokens: 400_000, since: [{ role: 'assistant', text: HAND_OVER, toolUses: [] }] })
  expect(seen).toEqual({ reviews: [], compactions: [], prompts: [] })
  await end('An answer to the person.')
  expect(seen).toEqual({ reviews: [], compactions: [expect.any(String)], prompts: [expect.any(String)] })
  expect(rowReads.at(-1)).toBe(JSON.stringify({ after: 'the-newest-row' }))
})

test('a turn after the agent’s own review was cut off, in a turn that was told to end, that ends with an answer and no hand-over is followed at once by the first review the mod asks for, whose request names none before it', OPTIONS, async ($, on) => {
  const { seen, toasts, end } = await agentsReviewCutOff($, on, { tokens: 400_000 })
  await end('An answer to the person.')
  expect(seen).toEqual({ reviews: [expect.any(String)], compactions: [], prompts: [] })
  expect(seen.reviews[0]).not.toEqual(expect.stringContaining('ended without its hand-over'))
  expect(toasts).toEqual([expect.stringContaining('the context is at 520k tokens; running /fwd:auto-context to review the record')])
})

test('where what the agent wrote since its own review began cannot be read at the end of the turn after the cut-off, the mod says so as it asks for one', OPTIONS, async ($, on) => {
  const { seen, toasts, end } = await agentsReviewCutOff($, on, { tokens: 400_000, rowsSince: 'refused' })
  await end('An answer to the person.')
  expect(seen.reviews.length).toBe(1)
  expect(toasts).toEqual([expect.stringContaining('could not be read (no row the-newest-row); running /fwd:auto-context once more')])
})

test('the agent’s own review, cut off in a turn that was told to end, is no failed one: the reset runs without a hand-over only after two that the mod asked for', OPTIONS, async ($, on) => {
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

test('a turn that runs on after the agent’s own review was cut off, in a turn that was told to end, is told to end once, 100,000 tokens past the size of the cut-off, and is ended 50,000 further', OPTIONS, async ($, on) => {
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
  test(`${byHand} after the agent’s own review was cut off, in a turn that was told to end, leaves all to the person: no compaction and no review follow`, OPTIONS, async ($, on) => {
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
