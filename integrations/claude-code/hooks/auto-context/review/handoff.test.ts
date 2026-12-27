import { expect, test } from 'claude-code/testing'

import { A_MOMENT, HAND_OVER, OPTIONS, session, skillToolForHandoff } from '../testing/session'
import type { EngineBehavior } from '../testing/engine'
import type { HandoffName } from '../testing/session'

// A handoff passes the work to another agent or a fresh session: the mod leaves all that follows it
// to the person. The same cases with a review for a reset, which the mod does act on, are in
// starter.test.ts, turn.end.test.ts and turn.size.test.ts.

const DROPPED_BY_HAND = 'a record review was run by hand, so the reset this mod had under way is dropped'
const DROPPED_BY_THE_AGENT = 'the session ran the handoff skill to pass its work on, so the reset this mod had under way is dropped'

/** The names an engine may raise a typed /handoff by. */
const RAISED_AS: readonly HandoffName[] = ['fwd:handoff', 'handoff']

for (const name of RAISED_AS) {
  test(`a /handoff the person runs is neither told to end nor ended, and no compaction and no new start follow it: raised as ${name}`, OPTIONS, async ($, on) => {
    const { seen, toasts, end, batch, typeHandoff, stored } = await session($, on, { tokens: 490_000 })
    await typeHandoff(name)
    expect(await batch(505_000)).toEqual({})
    expect(await batch(560_000)).toEqual({})
    await end(HAND_OVER)
    expect(seen).toEqual({ reviews: [], compactions: [], prompts: [] })
    expect(toasts).toEqual([])
    expect(stored()).toEqual({ phase: 'watching', steppedBackAt: 560_000 })
    // The turn after it is told to end again, once the context has grown.
    expect((await batch(661_000)).additionalContext?.length).toBe(1)
  })

  test(`a /handoff the person runs while the mod waits for its own review drops the reset, and the mod says so: raised as ${name}`, OPTIONS, async ($, on) => {
    const engine: EngineBehavior = { tokens: 512_000 }
    const { seen, toasts, end, typeHandoff } = await session($, on, engine)
    await end('ok')
    await typeHandoff(name)
    await end(HAND_OVER)
    expect(seen).toEqual({ reviews: [expect.any(String)], compactions: [], prompts: [] })
    expect(toasts.some(t => t.includes(DROPPED_BY_HAND))).toBe(true)
    engine.tokens = 613_000
    await end('ok')
    expect(seen.reviews.length).toBe(2)
  })
}

test('a /handoff that is cut off while the mod waits for its own review drops the reset with the notice too, and the mod asks again once the context has grown', OPTIONS, async ($, on) => {
  const engine: EngineBehavior = { tokens: 512_000 }
  const { seen, toasts, end, typeHandoff } = await session($, on, engine)
  await end('ok')
  await typeHandoff()
  await end('', 'aborted')
  expect(toasts.at(-1)).toEqual(expect.stringContaining(DROPPED_BY_HAND))
  engine.tokens = 611_000
  await end('ok')
  expect(seen.reviews.length).toBe(1)
  engine.tokens = 612_000
  await end('ok')
  expect(seen.reviews.length).toBe(2)
})

test('a /handoff whose turn dies before any response has given the size a compaction left drops the reset, and the mod says so once: a context then found as large as before is followed by no second /compact and no new start, and the mod waits for it to grow', OPTIONS, async ($, on) => {
  const engine: EngineBehavior = { tokens: 512_000 }
  const { seen, toasts, end, turnEnds, typeHandoff, stored, clock } = await session($, on, engine)
  await end('ok')
  await turnEnds(HAND_OVER)
  await typeHandoff()
  await turnEnds('', 'error')
  await typeHandoff()
  await turnEnds('', 'error')
  expect(toasts.filter(t => t.includes(DROPPED_BY_HAND)).length).toBe(1)
  expect(stored()).toEqual({ phase: 'measuring', reviewed: true, attempt: 1, dropped: 'byHand' })
  // A turn cut off after it changes nothing of whose the session is.
  await turnEnds('', 'aborted')
  const said = toasts.length
  engine.tokens = 512_000
  await turnEnds('ok')
  await clock.advance(2 * A_MOMENT)
  expect(seen).toEqual({ reviews: [expect.any(String)], compactions: [expect.any(String)], prompts: [] })
  expect(toasts.length).toBe(said)
  expect(stored()).toEqual({ phase: 'watching', steppedBackAt: 512_000 })
})

test('a handoff in the turn that first shows a compaction useless leaves all to the person, though a turn was cut off before it: the one notice is that of the handoff', OPTIONS, async ($, on) => {
  const engine: EngineBehavior = { tokens: 512_000 }
  const { seen, toasts, end, typeHandoff, stored } = await session($, on, engine)
  await end('ok')
  await end(HAND_OVER)
  await end('', 'aborted')
  const said = toasts.length
  await typeHandoff()
  engine.tokens = 512_000
  await end(HAND_OVER)
  expect(toasts.slice(said)).toEqual([expect.stringContaining(DROPPED_BY_HAND)])
  expect(seen.reviews.length).toBe(1)
  expect(stored()).toEqual({ phase: 'watching', steppedBackAt: 512_000 })
})

test('a hand-over that the agent wrote with the handoff skill in a turn that was told to end is followed by no compaction', OPTIONS, async ($, on) => {
  const { seen, toasts, end, batch, agentHandsOff, stored } = await session($, on, { tokens: 400_000 })
  expect((await batch(503_000)).additionalContext?.length).toBe(1)
  expect(await agentHandsOff(520_000)).toEqual({})
  expect(stored()).toEqual({ phase: 'watching', told: true, review: 'agent-handoff' })
  expect(await batch(552_000)).toEqual({})
  await end(HAND_OVER)
  expect(seen).toEqual({ reviews: [], compactions: [], prompts: [] })
  expect(toasts).toEqual([])
  expect(stored()).toEqual({ phase: 'watching', steppedBackAt: 552_000 })
})

test("a handoff the agent starts with the skill's bare name is known as a handoff", OPTIONS, async ($, on) => {
  const { seen, end, batch, stored } = await session($, on, { tokens: 400_000 })
  await batch(503_000)
  expect(await batch(520_000, undefined, skillToolForHandoff('handoff'))).toEqual({})
  expect(stored()).toEqual(expect.objectContaining({ review: 'agent-handoff' }))
  await end(HAND_OVER)
  expect(seen.compactions).toEqual([])
})

test('a handoff the agent starts in the turn of the review the mod asked for takes it over: no compaction follows, and the mod says that its reset is dropped', OPTIONS, async ($, on) => {
  const { seen, toasts, end, beginReview, agentHandsOff } = await session($, on, { tokens: 512_000 })
  await end('ok')
  await beginReview()
  await agentHandsOff(520_000)
  await end(HAND_OVER)
  expect(seen).toEqual({ reviews: [expect.any(String)], compactions: [], prompts: [] })
  expect(toasts.some(t => t.includes(DROPPED_BY_THE_AGENT))).toBe(true)
})

test('the review the mod asked for that begins in a turn the agent has made a handoff leaves it a handoff', OPTIONS, async ($, on) => {
  const { seen, end, beginReview, agentHandsOff, stored } = await session($, on, { tokens: 512_000 })
  await end('ok')
  await agentHandsOff(520_000)
  await beginReview()
  expect(stored()).toEqual(expect.objectContaining({ phase: 'reviewing', review: 'agent-handoff' }))
  await end(HAND_OVER)
  expect(seen.compactions).toEqual([])
})

test('a /handoff that runs as the review the mod asked for is refused stays the person’s: it is neither told to end nor ended, and its end drops the reset with the notice', OPTIONS, async ($, on) => {
  const { toasts, end, turnEnds, typeHandoff, batch, clock } = await session($, on, { tokens: 512_000, refuseReview: true, reviewWaits: 1_000 })
  await turnEnds('ok')
  await typeHandoff()
  await clock.advance(1_000)
  expect(toasts.at(-1)).toEqual(expect.stringContaining('/fwd:auto-context did not run'))
  expect(await batch(700_000)).toEqual({})
  await end(HAND_OVER)
  expect(toasts.at(-1)).toEqual(expect.stringContaining(DROPPED_BY_HAND))
})

test('a /handoff that begins before the mod has read what its /compact left stays the person’s as the reset is settled: no new start follows it', OPTIONS, async ($, on) => {
  const engine: EngineBehavior = { tokens: 512_000, compactWaits: 1_000 }
  const { seen, end, turnStarts, turnEnds, typeHandoff, stored, clock } = await session($, on, engine)
  await end('ok')
  await turnEnds(HAND_OVER)
  engine.sizeWaits = 500
  await clock.advance(1_000)
  expect(seen.compactions.length).toBe(1)
  await turnStarts()
  await typeHandoff()
  await clock.advance(500)
  engine.sizeWaits = undefined
  expect(stored()).toEqual({ phase: 'measuring', reviewed: true, attempt: 1, review: 'person' })
  engine.tokens = 45_000
  await turnEnds(HAND_OVER)
  await clock.advance(2 * A_MOMENT)
  expect(seen.prompts).toEqual([])
})

test('a review for a reset that the agent starts after a handoff in the same turn leaves the turn a handoff', OPTIONS, async ($, on) => {
  const { seen, end, batch, agentBeginsReview, agentHandsOff, stored } = await session($, on, { tokens: 400_000 })
  await batch(503_000)
  await agentHandsOff(510_000)
  await agentBeginsReview(520_000)
  expect(stored()).toEqual(expect.objectContaining({ review: 'agent-handoff' }))
  await end(HAND_OVER)
  expect(seen.compactions).toEqual([])
})

test('a handoff the agent starts once the person’s own review runs leaves that review the person’s', OPTIONS, async ($, on) => {
  const { agentHandsOff, typeReview, stored } = await session($, on, { tokens: 490_000 })
  await typeReview()
  await agentHandsOff(505_000)
  expect(stored()).toEqual({ phase: 'watching', review: 'person' })
})

test("a subagent's load of the handoff skill leaves the main turn's size controls on", OPTIONS, async ($, on) => {
  const { batch } = await session($, on, { tokens: 400_000 })
  expect(await batch(450_000, 'a1', skillToolForHandoff())).toEqual({})
  expect((await batch(503_000)).additionalContext?.length).toBe(1)
  expect((await batch(550_000)).preventContinuation).toBe(true)
})

test('a new start that a reset still owes does not come after a handoff, and does after any other turn', OPTIONS, async ($, on) => {
  const engine: EngineBehavior = { tokens: 512_000 }
  const { seen, end, turnStarts, turnEnds, agentHandsOff, clock } = await session($, on, engine)
  await end('ok')
  await turnEnds(HAND_OVER)
  await turnStarts()
  await agentHandsOff(45_000)
  await turnEnds(HAND_OVER)
  await clock.advance(2 * A_MOMENT)
  expect(seen.compactions.length).toBe(1)
  expect(seen.prompts).toEqual([])
  engine.tokens = 512_000
  await end('ok')
  await turnEnds(HAND_OVER)
  await turnStarts()
  engine.tokens = 45_000
  await turnEnds('A background agent reported.')
  await clock.advance(2 * A_MOMENT)
  expect(seen.compactions.length).toBe(2)
  expect(seen.prompts.length).toBe(1)
})
