import { expect, test } from 'claude-code/testing'

import type { AutoContextState } from '../../../types'
import { A_WAITING_SESSION_ENDS_ITS_TURN, HAND_OVER, OPTIONS, session } from '../testing/session'
import type { EngineBehavior } from '../testing/engine'

test('a review that was asked for and never began is asked for again once the context has grown, and after the second the mod compacts without one', OPTIONS, async ($, on) => {
  const engine: EngineBehavior = { tokens: 512_000 }
  const { seen, toasts, end } = await session($, on, engine)
  await end('ok')
  engine.tokens = 560_000
  await end('a turn that ran ahead of the review')
  expect(seen.reviews.length).toBe(1)
  engine.tokens = 613_000
  await end('another, and still no review')
  expect(seen.reviews.length).toBe(2)
  expect(seen.compactions).toEqual([])
  engine.tokens = 714_000
  await end('and again')
  expect(seen.reviews.length).toBe(2)
  expect(seen.compactions.length).toBe(1)
  expect(seen.compactions[0]?.startsWith('A record review was asked for twice and no hand-over from either was found')).toBe(true)
  expect(seen.compactions[0]).toEqual(expect.stringContaining('Open the summary with what the work is for'))
  expect(toasts.some(t => t.includes('compacting without one'))).toBe(true)
  expect(seen.prompts.length).toBe(1)
})

test("a review whose own turn ends with no hand-over is asked for once more at once, and after the second the mod compacts without one and starts the session again", OPTIONS, async ($, on) => {
  const { seen, toasts, end, beginReview } = await session($, on, { tokens: 512_000 })
  await end('ok')
  await beginReview()
  await end('Where the work stands: fourteen of twenty.')
  expect(seen.reviews.length).toBe(2)
  expect(seen.reviews[1]).toEqual(expect.stringContaining('ended without its hand-over: do the review now'))
  expect(toasts.some(t => t.includes('no hand-over came of the review asked for; running /fwd:auto-context once more'))).toBe(true)
  expect(seen.compactions).toEqual([])
  await beginReview()
  await end('Still where it stood.')
  expect(seen.reviews.length).toBe(2)
  expect(seen.compactions.length).toBe(1)
  expect(seen.compactions[0]?.startsWith('A record review was asked for twice and no hand-over from either was found')).toBe(true)
  expect(seen.prompts.length).toBe(1)
  // Started again after a reset with no review, the session is told that none is asked now: the
  // /compact arguments above it say that no hand-over from either review was found.
  expect(seen.prompts[0]?.startsWith('auto-context: the reset is done, so go on')).toBe(true)
  expect(seen.prompts[0]).toEqual(expect.stringContaining('It ran without a record review, and none is asked of you now'))
  expect(seen.prompts[0]).toEqual(expect.stringContaining('what the user said last comes first'))
  expect(seen.prompts[0]).toEndWith(A_WAITING_SESSION_ENDS_ITS_TURN)
})

test('a review that dies on an error, as one that no longer fits the window does, is asked for once more at once', OPTIONS, async ($, on) => {
  const { seen, end, beginReview } = await session($, on, { tokens: 512_000 })
  await end('ok')
  await beginReview()
  await end('', 'error')
  expect(seen.reviews.length).toBe(2)
  expect(seen.compactions).toEqual([])
})

test('a /fwd:auto-context that cannot run says so, and is asked for again only after the context grows', OPTIONS, async ($, on) => {
  const engine: EngineBehavior = { tokens: 512_000, refuseReview: true }
  const { seen, toasts, end, stored } = await session($, on, engine)
  await end('ok')
  expect(toasts.some(t => t.includes('/fwd:auto-context did not run'))).toBe(true)
  expect(stored()).toEqual({ phase: 'watching', steppedBackAt: 512_000 })
  engine.refuseReview = false
  engine.tokens = 560_000
  await end('ok')
  expect(seen.reviews).toEqual([])
  engine.tokens = 613_000
  await end('ok')
  expect(seen.reviews.length).toBe(1)
})

test('a /fwd:auto-context of the mod’s that is refused only after the person has run one of their own changes nothing of where the mod then stands', OPTIONS, async ($, on) => {
  const engine: EngineBehavior = { tokens: 512_000, refuseReview: true, reviewWaits: 1_000 }
  const { toasts, turnEnds, typeReview, stored, clock } = await session($, on, engine)
  await turnEnds('ok')
  await typeReview()
  engine.tokens = 530_000
  await turnEnds(HAND_OVER)
  await clock.advance(1_000)
  expect(toasts.some(t => t.includes('/fwd:auto-context did not run'))).toBe(true)
  expect(stored()).toEqual({ phase: 'watching', steppedBackAt: 530_000 })
})

test('a /fwd:auto-context of the mod’s that is refused only after the review has been asked for once more leaves the second to come', OPTIONS, async ($, on) => {
  const engine: EngineBehavior = { tokens: 512_000, refuseReview: true, reviewWaits: 1_000 }
  const { seen, toasts, turnEnds, stored, clock } = await session($, on, engine)
  await turnEnds('ok')
  engine.tokens = 613_000
  await clock.advance(500)
  await turnEnds('a turn that ran ahead of the review')
  await clock.advance(500)
  expect(toasts.filter(t => t.includes('/fwd:auto-context did not run')).length).toBe(1)
  engine.refuseReview = false
  await clock.advance(500)
  expect(seen.reviews.length).toBe(1)
  expect(stored()).toEqual({ phase: 'reviewing', askedAt: 613_000, attempt: 2, request: expect.any(String), askedAfter: 'the-newest-row' })
})

/** What the state holds while the review the mod asked for runs: all a reload in the middle of it leaves, the module's variables being gone. */
const REVIEW_OF_THE_MODS_RUNNING: AutoContextState = { phase: 'reviewing', askedAt: 512_000, attempt: 1, askedAfter: 'the-newest-row', review: 'mod' }

test('after a reload in the middle of the review the mod asked for, its hand-over is followed by the reset and the new start', OPTIONS, async ($, on) => {
  const { seen, end } = await session($, on, { tokens: 512_000, stored: REVIEW_OF_THE_MODS_RUNNING })
  await end(HAND_OVER)
  expect(seen).toEqual({ reviews: [], compactions: [expect.any(String)], prompts: [expect.any(String)] })
})

test('after a reload in the middle of the review, a hand-over it wrote before its turn went on is found', OPTIONS, async ($, on) => {
  const since = [
    { role: 'assistant' as const, text: HAND_OVER, toolUses: [] },
    { role: 'assistant' as const, text: 'The report is read and answered.', toolUses: [] },
  ]
  const { seen, end } = await session($, on, { tokens: 512_000, stored: REVIEW_OF_THE_MODS_RUNNING, since })
  await end('The report is read and answered.')
  expect(seen).toEqual({ reviews: [], compactions: [expect.any(String)], prompts: [expect.any(String)] })
})

test('after a reload in the middle of the review, one that ends with no hand-over is asked for once more at once', OPTIONS, async ($, on) => {
  const { seen, toasts, end } = await session($, on, { tokens: 512_000, stored: REVIEW_OF_THE_MODS_RUNNING })
  await end('Where the work stands: fourteen of twenty.')
  expect(seen.reviews.length).toBe(1)
  expect(seen.reviews[0]).toEqual(expect.stringContaining('ended without its hand-over: do the review now'))
  expect(toasts.some(t => t.includes('no hand-over came of the review asked for'))).toBe(true)
})

test('after a reload in the middle of the review, one that dies on an error is asked for once more at once', OPTIONS, async ($, on) => {
  const { seen, end } = await session($, on, { tokens: 512_000, stored: REVIEW_OF_THE_MODS_RUNNING })
  await end('', 'error')
  expect(seen.reviews.length).toBe(1)
})

test('after a reload in the middle of the review, one that is cut off is asked for again at the end of the next turn', OPTIONS, async ($, on) => {
  const { seen, end } = await session($, on, { tokens: 512_000, stored: REVIEW_OF_THE_MODS_RUNNING })
  await end('', 'aborted')
  expect(seen).toEqual({ reviews: [], compactions: [], prompts: [] })
  await end('ok')
  expect(seen).toEqual({ reviews: [expect.any(String)], compactions: [], prompts: [] })
})

test('a /fwd:auto-context of the mod’s that is refused only after the turn ahead of it was cut off is asked for again at the next turn’s end, not after a wait for growth', OPTIONS, async ($, on) => {
  const engine: EngineBehavior = { tokens: 512_000, refuseReview: true, reviewWaits: 1_000 }
  const { seen, toasts, turnEnds, clock } = await session($, on, engine)
  await turnEnds('ok')
  await turnEnds('', 'aborted')
  await clock.advance(1_000)
  expect(toasts.some(t => t.includes('/fwd:auto-context did not run'))).toBe(true)
  engine.refuseReview = false
  await turnEnds('ok')
  await clock.advance(1_000)
  expect(seen.reviews.length).toBe(1)
})

test('a /fwd:auto-context of the mod’s that is refused only after the review was asked for again at the same size leaves the second to come, and its hand-over is followed by the reset', OPTIONS, async ($, on) => {
  const engine: EngineBehavior = { tokens: 512_000, refuseReview: true, reviewWaits: 1_000 }
  const { seen, turnEnds, beginReview, stored, clock } = await session($, on, engine)
  await turnEnds('ok')
  await turnEnds('', 'aborted')
  await clock.advance(500)
  await turnEnds('An answer to the person.')
  await clock.advance(500)
  expect(stored()).toEqual(expect.objectContaining({ phase: 'reviewing', askedAt: 512_000 }))
  engine.refuseReview = false
  await clock.advance(500)
  expect(seen.reviews.length).toBe(1)
  await beginReview()
  await turnEnds(HAND_OVER)
  expect(seen.compactions.length).toBe(1)
})

test('a /fwd:auto-context of the mod’s that is refused while an earlier one of the same size runs the review in its place changes nothing of that review: its hand-over is followed by the reset', OPTIONS, async ($, on) => {
  const engine: EngineBehavior = { tokens: 512_000, reviewWaits: 1_000 }
  const { seen, turnEnds, beginReview, clock } = await session($, on, engine)
  await turnEnds('ok')
  await turnEnds('', 'aborted')
  await clock.advance(500)
  await turnEnds('An answer to the person.')
  await clock.advance(500)
  expect(seen.reviews.length).toBe(1)
  await beginReview()
  engine.refuseReview = true
  await clock.advance(500)
  await turnEnds(HAND_OVER)
  expect(seen.compactions.length).toBe(1)
})

for (const [ends, answer] of [
  ['with the hand-over is followed by the reset', HAND_OVER],
  ['without one is followed by the mod’s review again', 'Where the work stands.'],
] as const) {
  test(`a review the agent runs as the /fwd:auto-context of the mod’s is refused goes on as the agent’s, and one that ends ${ends}`, OPTIONS, async ($, on) => {
    const engine: EngineBehavior = { tokens: 512_000, refuseReview: true, reviewWaits: 1_000 }
    const { seen, turnEnds, agentBeginsReview, batch, clock } = await session($, on, engine)
    await turnEnds('ok')
    await agentBeginsReview(513_000)
    await clock.advance(1_000)
    engine.refuseReview = false
    expect(await batch(700_000)).toEqual({})
    await turnEnds(answer)
    await clock.advance(1_000)
    expect(seen.compactions.length).toBe(answer === HAND_OVER ? 1 : 0)
    expect(seen.reviews.length).toBe(answer === HAND_OVER ? 0 : 1)
  })
}

test('a review the agent ran that ends with no hand-over while the mod’s is still to come is not taken for the mod’s: none is asked for once more', OPTIONS, async ($, on) => {
  const { seen, end, agentBeginsReview } = await session($, on, { tokens: 512_000 })
  await end('ok')
  await agentBeginsReview(513_000)
  await end('Where the work stands.')
  expect(seen.reviews.length).toBe(1)
})
