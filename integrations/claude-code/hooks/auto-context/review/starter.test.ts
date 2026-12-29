import { expect, test } from 'claude-code/testing'

import { BASH, HAND_OVER, OPTIONS, session, SKILL_TOOL_FOR_REVIEW } from '../testing/session'
import type { EngineBehavior } from '../testing/engine'

test('a /fwd:auto-context typed by hand is not compacted, and the mod waits before asking', OPTIONS, async ($, on) => {
  const engine: EngineBehavior = { tokens: 520_000 }
  const { seen, end, typeReview } = await session($, on, engine)
  await typeReview()
  await end(HAND_OVER)
  engine.tokens = 560_000
  await end('ok')
  expect(seen).toEqual({ reviews: [], compactions: [], prompts: [] })
  engine.tokens = 625_000
  await end('ok')
  expect(seen.reviews.length).toBe(1)
})

test('a review the person typed is theirs where the engine raises its command by the bare name', OPTIONS, async ($, on) => {
  const { seen, end, batch, typeReview, stored } = await session($, on, { tokens: 490_000 })
  await typeReview('auto-context')
  expect(stored()).toEqual({ phase: 'watching', review: 'person' })
  expect(await batch(560_000)).toEqual({})
  await end(HAND_OVER)
  expect(seen).toEqual({ reviews: [], compactions: [], prompts: [] })
  expect((await batch(661_000)).additionalContext?.length).toBe(1)
})

test('a /fwd:auto-context the person types as the first turn after a compaction is theirs, and the reset is done by the size that turn shows', OPTIONS, async ($, on) => {
  const engine: EngineBehavior = { tokens: 512_000 }
  const { seen, end, typeReview, stored } = await session($, on, engine)
  await end('ok')
  await end(HAND_OVER)
  await typeReview()
  expect(stored()).toEqual({ phase: 'measuring', reviewed: true, attempt: 1, review: 'person' })
  engine.tokens = 45_000
  await end(HAND_OVER)
  expect(stored()).toEqual({ phase: 'watching', steppedBackAt: 45_000 })
  expect(seen.compactions.length).toBe(1)
})

test('a /fwd:auto-context the person types as the first turn after a compaction that left the context as large as before drops the reset, with the notice, and no second /compact follows', OPTIONS, async ($, on) => {
  const engine: EngineBehavior = { tokens: 512_000 }
  const { seen, toasts, end, typeReview, stored } = await session($, on, engine)
  await end('ok')
  await end(HAND_OVER)
  await typeReview()
  engine.tokens = 512_000
  await end(HAND_OVER)
  expect(seen.compactions.length).toBe(1)
  expect(toasts.at(-1)).toEqual(expect.stringContaining('a record review was run by hand, so the reset this mod had under way is dropped'))
  expect(stored()).toEqual({ phase: 'watching', steppedBackAt: 512_000 })
})

test('a /fwd:auto-context by hand whose skill never loads is no review: the turn that follows is told to end and ended as any other, and the mod asks for no review of its own on top of it', OPTIONS, async ($, on) => {
  const { seen, end, batch, reviewCommand, stored } = await session($, on, { tokens: 490_000 })
  await reviewCommand({ kind: 'sdk' })
  expect(stored()).toEqual({ phase: 'watching', review: 'raised' })
  expect((await batch(503_000)).additionalContext?.length).toBe(1)
  expect((await batch(550_000)).preventContinuation).toBe(true)
  await end('')
  expect(seen).toEqual({ reviews: [], compactions: [], prompts: [] })
  expect(stored()).toEqual({ phase: 'watching', steppedBackAt: 550_000 })
})

test('a /fwd:auto-context that another plugin runs is a review of its own too: neither told to end nor ended, and its hand-over left to whoever ran it', OPTIONS, async ($, on) => {
  const { seen, end, batch, reviewCommand, loadSkill, stored } = await session($, on, { tokens: 490_000 })
  await reviewCommand({ kind: 'plugin', name: 'another-mod' })
  await loadSkill()
  expect(stored()).toEqual({ phase: 'watching', review: 'person' })
  expect(await batch(560_000)).toEqual({})
  await end(HAND_OVER)
  expect(seen).toEqual({ reviews: [], compactions: [], prompts: [] })
})

test("the mod's own /fwd:auto-context, where the engine hands the run to the mod's own hook, is not taken for one the person typed", OPTIONS, async ($, on) => {
  const { seen, end, reviewCommand } = await session($, on, { tokens: 512_000 })
  await end('ok')
  await reviewCommand({ kind: 'plugin', name: 'fwd' })
  await end(HAND_OVER)
  expect(seen.compactions.length).toBe(1)
})

test('a review the agent starts by itself with the Skill tool is neither told to end nor ended, and when no turn was told to end its hand-over is left alone', OPTIONS, async ($, on) => {
  const { seen, end, batch, agentBeginsReview } = await session($, on, { tokens: 490_000 })
  expect(await agentBeginsReview(505_000)).toEqual({})
  expect(await batch(560_000)).toEqual({})
  await end(HAND_OVER)
  expect(seen).toEqual({ reviews: [], compactions: [], prompts: [] })
  expect(await batch(659_000)).toEqual({})
  expect((await batch(661_000)).additionalContext?.length).toBe(1)
})

test("a review the agent starts with the skill's bare name is known as the agent's", OPTIONS, async ($, on) => {
  const { batch, loadSkill, stored } = await session($, on, { tokens: 490_000 })
  await loadSkill()
  expect(await batch(505_000, undefined, { tool_name: 'Skill', tool_input: { skill: 'auto-context' } })).toEqual({})
  expect(stored()).toEqual({ phase: 'watching', review: 'agent', reviewAfter: 'the-newest-row' })
  expect(await batch(560_000)).toEqual({})
})

test('a review the agent starts in a batch that holds another call before it is known as the agent’s', OPTIONS, async ($, on) => {
  const { batch, stored } = await session($, on, { tokens: 490_000 })
  expect(await batch(505_000, undefined, BASH, SKILL_TOOL_FOR_REVIEW)).toEqual({})
  expect(stored()).toEqual(expect.objectContaining({ review: 'agent' }))
})

test('a second review command raised while the person’s review runs leaves that review neither told to end nor ended', OPTIONS, async ($, on) => {
  const { batch, typeReview, reviewCommand } = await session($, on, { tokens: 490_000 })
  await typeReview()
  await reviewCommand({ kind: 'sdk' })
  expect(await batch(560_000)).toEqual({})
})

test('loading another skill with the Skill tool starts no review: the turn is told to end as any other', OPTIONS, async ($, on) => {
  const { batch } = await session($, on, { tokens: 400_000 })
  expect((await batch(503_000, undefined, { tool_name: 'Skill', tool_input: { skill: 'commit' } })).additionalContext?.length).toBe(1)
})

test("a subagent that loads the review's skill while the main turn runs leaves the main turn's size controls on", OPTIONS, async ($, on) => {
  const { batch, loadSkill } = await session($, on, { tokens: 400_000 })
  await loadSkill()
  expect(await batch(450_000, 'a1', SKILL_TOOL_FOR_REVIEW)).toEqual({})
  expect((await batch(503_000)).additionalContext?.length).toBe(1)
  expect((await batch(550_000)).preventContinuation).toBe(true)
})

test("a subagent's load of the review's skill while the review the mod asked for is still to come is not taken for that review", OPTIONS, async ($, on) => {
  const { seen, end, loadSkill } = await session($, on, { tokens: 512_000 })
  await end('ok')
  await loadSkill()
  await end('A turn that ran ahead of the review.')
  expect(seen.reviews.length).toBe(1)
  expect(seen.compactions).toEqual([])
})

test("a review's start is kept in the session's state with who started it, the person, the agent or the mod, and its turn's end forgets it", OPTIONS, async ($, on) => {
  const engine: EngineBehavior = { tokens: 300_000 }
  const { end, typeReview, agentBeginsReview, beginReview, stored } = await session($, on, engine)
  await typeReview()
  expect(stored()).toEqual({ phase: 'watching', review: 'person' })
  await end('The review typed by hand is done.')
  expect(stored()).toEqual({ phase: 'watching', steppedBackAt: 300_000 })
  await agentBeginsReview(310_000)
  expect(stored()).toEqual({ phase: 'watching', steppedBackAt: 300_000, review: 'agent', reviewAfter: 'the-newest-row' })
  await end('The review the agent ran is done.')
  expect(stored()).toEqual({ phase: 'watching', steppedBackAt: 300_000 })
  engine.tokens = 512_000
  await end('ok')
  await beginReview()
  expect(stored()).toEqual({ phase: 'reviewing', askedAt: 512_000, attempt: 1, askedAfter: 'the-newest-row', review: 'mod' })
  await end('Where the work stands: fourteen of twenty.')
  expect(stored()).toEqual({ phase: 'reviewing', askedAt: 512_000, attempt: 2, request: expect.any(String), askedAfter: 'the-newest-row' })
})

test('after a reload in the middle of a review the person typed, the review is not ended where a turn would be, and the compaction is left to the person', OPTIONS, async ($, on) => {
  const { seen, end, batch } = await session($, on, { tokens: 520_000, stored: { phase: 'watching', review: 'person' } })
  expect(await batch(560_000)).toEqual({})
  await end(HAND_OVER)
  expect(seen).toEqual({ reviews: [], compactions: [], prompts: [] })
  expect(await batch(659_000)).toEqual({})
  expect((await batch(661_000)).additionalContext?.length).toBe(1)
})

test('after a reload in the middle of a review the agent started when told to end, the review is not ended and its hand-over is followed by the reset', OPTIONS, async ($, on) => {
  const { seen, end, batch } = await session($, on, { tokens: 520_000, stored: { phase: 'watching', told: true, review: 'agent' } })
  expect(await batch(552_000)).toEqual({})
  await end(HAND_OVER)
  expect(seen).toEqual({ reviews: [], compactions: [expect.any(String)], prompts: [expect.any(String)] })
})

test('a review the person typed is left to the person even in a turn that was told to end', OPTIONS, async ($, on) => {
  const { seen, end, stored } = await session($, on, { tokens: 520_000, stored: { phase: 'watching', told: true, review: 'person' } })
  await end(HAND_OVER)
  expect(seen).toEqual({ reviews: [], compactions: [], prompts: [] })
  expect(stored()).toEqual({ phase: 'watching', steppedBackAt: 520_000 })
})

test('a /fwd:auto-context the person typed that runs before the review the mod asked for leaves the compaction to the person, and the mod says that its own reset is dropped', OPTIONS, async ($, on) => {
  const engine: EngineBehavior = { tokens: 512_000 }
  const { seen, toasts, end, typeReview } = await session($, on, engine)
  await end('ok')
  await typeReview()
  await end(HAND_OVER)
  expect(seen).toEqual({ reviews: [expect.any(String)], compactions: [], prompts: [] })
  expect(toasts.some(t => t.includes('a record review was run by hand, so the reset this mod had under way is dropped'))).toBe(true)
  engine.tokens = 560_000
  await end('ok')
  expect(seen).toEqual({ reviews: [expect.any(String)], compactions: [], prompts: [] })
})

test('a /fwd:auto-context the person types into the turn of the review the mod asked for takes the review over: its hand-over is left to them, and the mod says that its own reset is dropped', OPTIONS, async ($, on) => {
  const { seen, toasts, end, beginReview, typeReview, stored } = await session($, on, { tokens: 512_000 })
  await end('ok')
  await beginReview()
  expect(stored()).toEqual(expect.objectContaining({ review: 'mod' }))
  await typeReview()
  expect(stored()).toEqual(expect.objectContaining({ review: 'person' }))
  await end(HAND_OVER)
  expect(seen).toEqual({ reviews: [expect.any(String)], compactions: [], prompts: [] })
  expect(toasts.some(t => t.includes('a record review was run by hand, so the reset this mod had under way is dropped'))).toBe(true)
})

test('a /fwd:auto-context the person types into a turn in which the agent started a review when told to end takes the review over: no compaction follows', OPTIONS, async ($, on) => {
  const { seen, end, batch, agentBeginsReview, typeReview, stored } = await session($, on, { tokens: 490_000 })
  expect((await batch(503_000)).additionalContext?.length).toBe(1)
  await agentBeginsReview(505_000)
  expect(stored()).toEqual(expect.objectContaining({ review: 'agent' }))
  await typeReview()
  expect(stored()).toEqual(expect.objectContaining({ review: 'person' }))
  await end(HAND_OVER)
  expect(seen).toEqual({ reviews: [], compactions: [], prompts: [] })
})

test('once a review of the person’s runs, the expansion of the review the mod asked for does not make it the mod’s', OPTIONS, async ($, on) => {
  const { seen, end, beginReview, typeReview, stored } = await session($, on, { tokens: 512_000 })
  await end('ok')
  await typeReview()
  expect(stored()).toEqual(expect.objectContaining({ review: 'person' }))
  await beginReview()
  expect(stored()).toEqual(expect.objectContaining({ review: 'person' }))
  await end(HAND_OVER)
  expect(seen.compactions).toEqual([])
})

for (const by of ['the person', 'a handoff of the agent’s'] as const) {
  test(`a review of the agent’s that ${by} takes over leaves no row behind it`, OPTIONS, async ($, on) => {
    const { agentBeginsReview, reviewCommand, agentHandsOff, stored } = await session($, on, { tokens: 490_000 })
    await agentBeginsReview(495_000)
    if (by === 'the person') {
      await reviewCommand({ kind: 'sdk' })
    } else {
      await agentHandsOff(496_000)
    }
    expect(stored()).toEqual({ phase: 'watching', review: by === 'the person' ? 'raised' : 'agent-handoff' })
  })
}

test('a review the person raises while a batch in the agent’s own takes in a smaller size than the cut-off’s leaves no row of the agent’s behind it', OPTIONS, async ($, on) => {
  const engine: EngineBehavior = { tokens: 560_000 }
  const { end, batch, beginReview, agentBeginsReview, reviewCommand, stored } = await session($, on, engine)
  await end('ok')
  await beginReview()
  await end('', 'aborted')
  await agentBeginsReview(565_000)
  engine.beforeNextReadIsAnswered = () => reviewCommand({ kind: 'sdk' })
  await batch(555_000)
  expect(stored()).toEqual({ phase: 'reviewing', askedAt: 560_000, attempt: 1, askedAfter: 'the-newest-row', cutOffAt: 555_000, review: 'raised' })
})
