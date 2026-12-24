import { expect, test } from 'claude-code/testing'

import type { AutoContextState } from '../../../types'
import { compactByHand, summarizer } from '../testing/conversation'
import { A_MOMENT, HAND_OVER, HAND_OVER_WITH_WORKING_KNOWLEDGE, OPTIONS, session } from '../testing/session'
import type { Engine } from '../testing/session'

test('the last line of the requested review runs /compact, with the hand-over as the opening of the summary, and then the session is started again, once', OPTIONS, async ($, on) => {
  const engine: Engine = { tokens: 512_000 }
  const { seen, end } = await session($, on, engine)
  await end('ok')
  await end(HAND_OVER)
  expect(seen.compactions.length).toBe(1)
  expect(seen.compactions[0]?.startsWith('Open the summary with what the work is for')).toBe(true)
  expect(seen.compactions[0]).toEqual(expect.stringContaining('copy that hand-over whole as the opening, character for character'))
  expect(seen.prompts.length).toBe(1)
  expect(seen.prompts[0]?.startsWith('auto-context: the reset is done, so go on')).toBe(true)
  expect(seen.prompts[0]).toEqual(expect.stringContaining('what the user has said since the review comes first'))
  expect(seen.prompts[0]).not.toEqual(expect.stringContaining('without a record review'))
  engine.tokens = 30_000
  await end('Everything waits on you: the login code.')
  expect(seen.prompts.length).toBe(1)
})

test('a /compact that leaves the context as it was is tried once more at the next turn, then given up on', OPTIONS, async ($, on) => {
  const engine: Engine = { tokens: 512_000, compactLeavesContext: true }
  const { seen, toasts, end } = await session($, on, engine)
  await end('ok')
  await end(HAND_OVER)
  expect(seen.compactions.length).toBe(1)
  expect(toasts.at(-1)).toEqual(expect.stringContaining("no reset came of this mod's /compact (the context is still at 512k tokens (Compacted)), so the session is not started again"))
  await end('ok')
  expect(seen.compactions.length).toBe(2)
  expect(toasts.at(-1)).toEqual(expect.stringContaining('did not compact after 2 attempts'))
  expect(seen.prompts).toEqual([])
  engine.tokens = 560_000
  await end('ok')
  expect(seen.compactions.length).toBe(2)
  expect(seen.reviews.length).toBe(1)
  engine.tokens = 613_000
  await end('ok')
  expect(seen.reviews.length).toBe(2)
})

test('a turn that a queued notification starts before the /compact runs queues no second /compact', OPTIONS, async ($, on) => {
  const engine: Engine = { tokens: 512_000, compactWaits: 1_000 }
  const { seen, end, turnEnds, clock } = await session($, on, engine)
  await end('ok')
  await turnEnds(HAND_OVER_WITH_WORKING_KNOWLEDGE)
  await turnEnds('The background check printed its token.')
  await clock.advance(1_000)
  expect(seen.compactions.length).toBe(1)
  engine.tokens = 40_000
  await end('carried on')
  expect(seen.compactions.length).toBe(1)
})

test('a /compact that rejects is said, with the reason and when it is tried again, is tried once more at the next turn, works when the session is idle, and is followed by the new start', OPTIONS, async ($, on) => {
  const engine: Engine = { tokens: 512_000, compactFails: true }
  const { seen, toasts, end } = await session($, on, engine)
  await end('ok')
  await end(HAND_OVER)
  expect(seen).toEqual(expect.objectContaining({ compactions: [], prompts: [] }))
  const said = toasts.length
  // The kit answers a hook that throws with an error of its own.
  expect(toasts.at(-1)).toEqual(expect.stringMatching(/no reset came of this mod's \/compact \(HooksError: .+\), so the session is not started again\. The \/compact is tried once more at the end of the next turn, unless the context is below 500k tokens by then/))
  engine.compactFails = false
  await end('ok')
  expect(seen.compactions.length).toBe(1)
  expect(seen.prompts.length).toBe(1)
  expect(toasts.length).toBe(said)
})

test('a compaction whose size cannot be read yet is followed by the new start, and the first size read below the threshold ends the reset', OPTIONS, async ($, on) => {
  const { seen, end, batch, stored } = await session($, on, { tokens: 512_000 })
  await end('ok')
  await end(HAND_OVER)
  expect(seen.prompts.length).toBe(1)
  expect(stored()).toEqual({ phase: 'measuring', reviewed: true, attempt: 1 })
  expect(await batch(undefined)).toEqual({})
  expect(stored()).toEqual({ phase: 'measuring', reviewed: true, attempt: 1 })
  expect(await batch(45_000)).toEqual({})
  expect(stored()).toEqual({ phase: 'watching' })
  expect((await batch(503_000)).additionalContext?.length).toBe(1)
})

test('a compaction that left the context as large as before, which only the next response shows, is tried once more with no new review, and after the second the mod gives up: no further review, /compact or new start follows until the context has grown', OPTIONS, async ($, on) => {
  const engine: Engine = { tokens: 512_000 }
  const { seen, toasts, end } = await session($, on, engine)
  await end('ok')
  await end(HAND_OVER)
  expect(seen).toEqual(expect.objectContaining({ compactions: [expect.any(String)], prompts: [expect.any(String)] }))
  engine.tokens = 512_000
  await end('went on from the hand-over')
  expect(seen.reviews.length).toBe(1)
  expect(seen.compactions.length).toBe(2)
  expect(seen.prompts.length).toBe(2)
  engine.tokens = 512_000
  await end('went on from the hand-over')
  expect(toasts.some(t => t.includes('/compact did not compact after 2 attempts: the context is still at 512k tokens'))).toBe(true)
  await end('and went on')
  await end('and went on')
  expect(seen.reviews.length).toBe(1)
  expect(seen.compactions.length).toBe(2)
  expect(seen.prompts.length).toBe(2)
  engine.tokens = 613_000
  await end('ok')
  expect(seen.reviews.length).toBe(2)
})

for (const [readAt, reads] of [
  ['a batch of tool calls', 'batch'],
  ['a turn’s end', 'end'],
] as const) {
  test(`where ${readAt} in a background task’s turn shows that the second /compact left the context as large as before, the mod says that it gives up, and the new start still owed does not come`, OPTIONS, async ($, on) => {
    const engine: Engine = { tokens: 512_000 }
    const { seen, toasts, end, turnStarts, turnEnds, batch, clock } = await session($, on, engine)
    await end('ok')
    await end(HAND_OVER)
    engine.tokens = 512_000
    await turnEnds('went on from the hand-over')
    expect(seen).toEqual(expect.objectContaining({ compactions: [expect.any(String), expect.any(String)], prompts: [expect.any(String)] }))
    await turnStarts()
    if (reads === 'batch') {
      expect(await batch(512_000)).toEqual({})
    } else {
      engine.tokens = 512_000
    }
    await turnEnds('The background check passed.')
    expect(toasts.filter(t => t.includes('/compact did not compact after 2 attempts: the context is still at 512k tokens')).length).toBe(1)
    await clock.advance(2 * A_MOMENT)
    expect(seen.prompts.length).toBe(1)
  })
}

test('a turn cut off before the queued /compact has run is followed by no compaction and no new start: the /compact is left out when its turn comes', OPTIONS, async ($, on) => {
  const { seen, summarized, end, turnEnds, stored, clock } = await session($, on, { tokens: 512_000, compactWaits: 1_000 })
  await end('ok')
  await turnEnds(HAND_OVER)
  await turnEnds('', 'aborted')
  await clock.advance(1_000 + 2 * A_MOMENT)
  expect(seen).toEqual({ reviews: [expect.any(String)], compactions: [], prompts: [] })
  expect(summarized).toEqual([])
  expect(stored()).toEqual({ phase: 'watching', roomFrom: 512_000 })
})

test('a /fwd:auto-context the person typed that runs ahead of the queued /compact drops the reset: the /compact is left out, and the session is not started', OPTIONS, async ($, on) => {
  const { seen, toasts, end, turnEnds, typeReview, stored, clock } = await session($, on, { tokens: 512_000, compactWaits: 1_000 })
  await end('ok')
  await turnEnds(HAND_OVER)
  await typeReview()
  await turnEnds(HAND_OVER)
  await clock.advance(1_000 + 2 * A_MOMENT)
  expect(seen).toEqual({ reviews: [expect.any(String)], compactions: [], prompts: [] })
  expect(toasts.some(t => t.includes('a record review was run by hand, so the reset this mod had under way is dropped'))).toBe(true)
  expect(stored()).toEqual({ phase: 'watching', steppedBackAt: 512_000 })
})

for (const [shown, compactLeavesContext] of [
  ['by a size it could read at once', true],
  ['by the next response', false],
] as const) {
  test(`the second /compact of a reset with no review tells the summarizer that there was none, as the first did: the first shown useless ${shown}`, OPTIONS, async ($, on) => {
    const engine: Engine = { tokens: 512_000, compactLeavesContext }
    const { seen, end, beginReview } = await session($, on, engine)
    await end('ok')
    await beginReview()
    await end('Where the work stands: fourteen of twenty.')
    await beginReview()
    await end('Still where it stood.')
    engine.tokens = 512_000
    await end('ok')
    expect(seen.compactions.length).toBe(2)
    expect(seen.compactions[0]?.startsWith('A record review was asked for twice')).toBe(true)
    expect(seen.compactions[1]).toBe(seen.compactions[0])
  })
}

test('a reset the person made by hand settles the /compact the mod had to come: none is run, and the session is not started', OPTIONS, async ($, on) => {
  const engine: Engine = { tokens: 512_000, compactLeavesContext: true }
  const { seen, end } = await session($, on, engine)
  await end('ok')
  await end(HAND_OVER)
  expect(seen.compactions.length).toBe(1)
  engine.tokens = 38_000
  await end('ok')
  expect(seen).toEqual({ reviews: [expect.any(String)], compactions: [expect.any(String)], prompts: [] })
  engine.tokens = 505_000
  await end('ok')
  expect(seen.reviews.length).toBe(2)
})

/** What the state holds while a /compact of the mod's is queued: all a reload leaves of it, the /compact itself having run or not. */
const COMPACTION_OF_THE_MODS_QUEUED: AutoContextState = { phase: 'compacting', reviewed: true, attempt: 1 }

test('after a reload that lost the queued /compact once it had run, the next turn settles the reset with no second /compact and no new start', OPTIONS, async ($, on) => {
  const { seen, end, stored } = await session($, on, { tokens: 38_000, stored: COMPACTION_OF_THE_MODS_QUEUED })
  await end('ok')
  expect(seen).toEqual({ reviews: [], compactions: [], prompts: [] })
  expect(stored()).toEqual({ phase: 'watching' })
})

test('after a reload that lost the queued /compact before it ran, the next turn runs it, and one new start follows', OPTIONS, async ($, on) => {
  const { seen, end } = await session($, on, { tokens: 512_000, stored: COMPACTION_OF_THE_MODS_QUEUED })
  await end('ok')
  expect(seen).toEqual({ reviews: [], compactions: [expect.any(String)], prompts: [expect.any(String)] })
})

test('with no size to read, a /compact that is to come waits for one', OPTIONS, async ($, on) => {
  const engine: Engine = { tokens: undefined, stored: COMPACTION_OF_THE_MODS_QUEUED }
  const { seen, end } = await session($, on, engine)
  await end('', 'error')
  expect(seen).toEqual({ reviews: [], compactions: [], prompts: [] })
  engine.tokens = 512_000
  await end('ok')
  expect(seen.compactions.length).toBe(1)
})

test('a compaction the person starts is told what the summary opens with, after the words typed with it', OPTIONS, async ($, on) => {
  const told = summarizer(on)
  await compactByHand($, 'stress the parser work')
  expect(told[0]?.slice(0, 66)).toBe('stress the parser work\n\nOpen the summary with what the work is for')
})

test('a compaction started with no words of its own is told what the summary opens with', OPTIONS, async ($, on) => {
  const told = summarizer(on)
  await compactByHand($)
  expect(told[0]?.slice(0, 42)).toBe('Open the summary with what the work is for')
})

test("the mod's own compaction is not told twice", OPTIONS, async ($, on) => {
  const { seen, summarized, end } = await session($, on, { tokens: 512_000 })
  await end('ok')
  await end(HAND_OVER)
  expect(summarized).toEqual([seen.compactions[0]])
})
