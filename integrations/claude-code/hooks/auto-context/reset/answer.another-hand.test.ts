import { expect, test } from 'claude-code/testing'

import { compact, say } from '../testing/raised-compaction'
import { A_MOMENT, HAND_OVER, OPTIONS, session } from '../testing/session'
import type { EngineBehavior } from '../testing/engine'
import { summaryInstructions } from '../words'

// A compaction that is not the mod's own, the person's /compact or the engine's, ends the reset the
// mod had under way. The mod's own /compact is in compaction.test.ts.

test('a /compact of the person’s that has its turn before the review the mod asked for ends the reset: the hand-over of that review is followed by no compaction and no new start', OPTIONS, async ($, on) => {
  const engine: EngineBehavior = { tokens: 512_000 }
  const { seen, end, typeCompact, beginReview, stored } = await session($, on, engine)
  await end('ok')
  await typeCompact()
  expect(stored()).toEqual({ phase: 'watching' })
  await beginReview()
  engine.tokens = 48_000
  await end(HAND_OVER)
  expect(seen).toEqual({ reviews: [expect.any(String)], compactions: [], prompts: [] })
})

test('a /compact of the person’s that has its turn before the mod’s ends the reset: the mod’s is left out, and the session is not started', OPTIONS, async ($, on) => {
  const { seen, summarized, end, turnEnds, typeCompact, stored, clock } = await session($, on, { tokens: 512_000, compactWaits: 1_000 })
  await end('ok')
  await turnEnds(HAND_OVER)
  await typeCompact('stress the parser work')
  await clock.advance(1_000 + 2 * A_MOMENT)
  expect(summarized).toEqual([expect.stringContaining('stress the parser work')])
  expect(seen).toEqual({ reviews: [expect.any(String)], compactions: [], prompts: [] })
  expect(stored()).toEqual({ phase: 'watching' })
})

test('where the review the mod asked for never comes and the person has compacted meanwhile, the next turn that passes the threshold is told to end, and is ended', OPTIONS, async ($, on) => {
  const { end, typeCompact, batch } = await session($, on, { tokens: 512_000 })
  await end('ok')
  await typeCompact()
  expect((await batch(520_000)).additionalContext?.length).toBe(1)
  expect((await batch(550_000)).preventContinuation).toBe(true)
})

test('a turn that ends below the threshold while the mod waits for its review ends the reset, though no compaction was heard: its hand-over is followed by nothing, and the next turn that passes the threshold is told to end', OPTIONS, async ($, on) => {
  const engine: EngineBehavior = { tokens: 512_000 }
  const { seen, end, batch } = await session($, on, engine)
  await end('ok')
  engine.tokens = 38_000
  await end(HAND_OVER)
  expect(seen).toEqual({ reviews: [expect.any(String)], compactions: [], prompts: [] })
  expect((await batch(520_000)).additionalContext?.length).toBe(1)
})

test('a new start that a reset still owes does not come after a /compact the person typed', OPTIONS, async ($, on) => {
  const { seen, end, turnEnds, typeCompact, clock } = await session($, on, { tokens: 512_000 })
  await end('ok')
  await turnEnds(HAND_OVER)
  expect(seen.compactions.length).toBe(1)
  await typeCompact()
  await clock.advance(2 * A_MOMENT)
  expect(seen.prompts).toEqual([])
})

test('a compaction the engine starts in the middle of a review the person typed ends the reset the mod had under way, and the review is still neither told to end nor ended', OPTIONS, async ($, on) => {
  const { end, typeReview, compactAs, batch, stored } = await session($, on, { tokens: 512_000 })
  await end('ok')
  await typeReview()
  await compactAs('auto')
  expect(stored()).toEqual({ phase: 'watching', review: 'person' })
  expect(await batch(560_000)).toEqual({})
})

test('a compaction of a subagent’s own, one computed ahead of time and one that a settings hook leaves out change nothing: the review the mod asked for is followed by its reset', OPTIONS, async ($, on) => {
  const engine: EngineBehavior = { tokens: 512_000 }
  const { seen, end, compactAs } = await session($, on, engine)
  await end('ok')
  await compact($, [say('user', 'its task')], { agentId: 'a1' })
  await compactAs('precompute')
  engine.compactionBlocked = 'not now'
  expect(await compactAs('manual')).toBe('not now')
  engine.compactionBlocked = undefined
  await end(HAND_OVER)
  expect(seen).toEqual({ reviews: [expect.any(String)], compactions: [expect.any(String)], prompts: [expect.any(String)] })
})

test('a /compact of the mod’s own whose reload lost what it was queued for is not taken for the person’s: the summarizer is told its words once, and the next turn’s end settles its reset', OPTIONS, async ($, on) => {
  const { summarized, stored } = await session($, on, { tokens: 512_000, stored: { phase: 'compacting', reviewed: true, attempt: 1 } })
  await compact($, [say('user', 'earlier talk')], { instructions: summaryInstructions(true) })
  expect(summarized).toEqual([summaryInstructions(true)])
  expect(stored()).toEqual({ phase: 'compacting', reviewed: true, attempt: 1 })
})
